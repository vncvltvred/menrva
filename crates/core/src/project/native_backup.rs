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
const MAX_ARCHIVE: u64 = MAX_TOTAL + MAX_MANIFEST + (4 << 20);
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
fn admit_source_metadata(meta: &fs::Metadata, limit: u64) -> Result<()> {
    if !meta.file_type().is_file() {
        return Err(invalid("not a regular file"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(invalid("not a regular file"));
        }
    }
    if meta.len() > limit {
        return Err(NativeBackupError::Limit);
    }
    Ok(())
}

fn same_source_stamp(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    if !a.file_type().is_file()
        || !b.file_type().is_file()
        || a.len() != b.len()
        || a.modified().ok() != b.modified().ok()
    {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (a.dev(), a.ino(), a.ctime(), a.ctime_nsec()) == (b.dev(), b.ino(), b.ctime(), b.ctime_nsec())
    }
    #[cfg(not(unix))]
    {
        // The initial Windows path stat alone isn't an exact file identity.
        // The actual opened handle and a newly admitted named handle are
        // compared as well below; do not infer identity from times alone.
        a.created().ok() == b.created().ok()
    }
}

fn open_source_leaf(path: &Path) -> Result<fs::File> {
    // A metadata preflight doesn't make a subsequent blocking open safe.
    // Backup's saved-file owner has always refused symlinks. Inspect the
    // actual descriptor before reading, including a substituted FIFO.
    #[cfg(unix)]
    {
        use rustix::fs::{Mode, OFlags, open};
        Ok(fs::File::from(
            open(path, OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty())
                .map_err(std::io::Error::from)?,
        ))
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT: never follow the terminal link.
        Ok(fs::OpenOptions::new().read(true).custom_flags(0x0020_0000).open(path)?)
    }
    #[cfg(not(any(unix, windows)))]
    {
        Ok(fs::File::open(path)?)
    }
}

/// One exact named-file read under the saved project's existing lease.
/// Keep independent byte/hash checks in their original owners. The
/// current-name witness detects substitutions made across the read; this
/// is not an atomic lock against unrestricted external ancestor renames.
struct OpenedSavedFile<'a> {
    path: &'a Path,
    file: fs::File,
    opened: fs::Metadata,
    #[cfg(windows)]
    identity: same_file::Handle,
}
impl<'a> OpenedSavedFile<'a> {
    fn open(path: &'a Path, before: &fs::Metadata, limit: u64) -> Result<Self> {
        admit_source_metadata(before, limit)?;
        let file = open_source_leaf(path)?;
        let opened = file.metadata()?;
        admit_source_metadata(&opened, limit)?;
        if !same_source_stamp(before, &opened) {
            return Err(NativeBackupError::Changed);
        }
        #[cfg(windows)]
        let identity = same_file::Handle::from_file(file.try_clone()?)?;
        Ok(Self {
            path,
            file,
            opened,
            #[cfg(windows)]
            identity,
        })
    }
    fn finish_exact(&mut self, limit: u64) -> Result<()> {
        // The admitted length is a read budget, not an instruction to
        // silently ignore an appended suffix. Ask for one actual byte.
        let mut extra = [0u8; 1];
        loop {
            match self.file.read(&mut extra) {
                Ok(0) => break,
                Ok(_) => return Err(NativeBackupError::Changed),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.into()),
            }
        }
        let after = self.file.metadata()?;
        admit_source_metadata(&after, limit)?;
        if !same_source_stamp(&self.opened, &after) {
            return Err(NativeBackupError::Changed);
        }
        let named = fs::symlink_metadata(self.path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound { NativeBackupError::Changed } else { e.into() }
        })?;
        admit_source_metadata(&named, limit)?;
        if !same_source_stamp(&after, &named) {
            return Err(NativeBackupError::Changed);
        }
        #[cfg(windows)]
        {
            let check = open_source_leaf(self.path)?;
            let actual = check.metadata()?;
            admit_source_metadata(&actual, limit)?;
            if !same_source_stamp(&named, &actual) || same_file::Handle::from_file(check)? != self.identity {
                return Err(NativeBackupError::Changed);
            }
        }
        Ok(())
    }
}

fn read_opened_exact_file(mut source: OpenedSavedFile<'_>, limit: u64) -> Result<Vec<u8>> {
    let expected = source.opened.len();
    let mut bytes = Vec::with_capacity(usize::try_from(expected).map_err(|_| NativeBackupError::Limit)?);
    // Reserve only the admitted length, not the maximum entry limit.
    // A growing source cannot expand this full-file allocation by reading
    // until the larger cap; the separate EOF sentinel catches growth.
    std::io::Read::by_ref(&mut source.file).take(expected).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != expected {
        return Err(NativeBackupError::Changed);
    }
    source.finish_exact(limit)?;
    Ok(bytes)
}

fn read_admitted_exact_file(path: &Path, before: &fs::Metadata, limit: u64) -> Result<Vec<u8>> {
    read_opened_exact_file(OpenedSavedFile::open(path, before, limit)?, limit)
}

pub(super) fn read_exact_file(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let before = fs::symlink_metadata(path)?;
    read_admitted_exact_file(path, &before, limit)
}

/// Recovery's admitted document is also a named member. Its parsed
/// receipt and the later marker publication must refer to this exact file.
pub(super) fn read_first_save_document(path: &Path) -> Result<(Vec<u8>, crate::storage::OwnedPath)> {
    let before = fs::symlink_metadata(path)?;
    let source = OpenedSavedFile::open(path, &before, before.len())?;
    let owner = crate::storage::OwnedPath::from_open_file(path, &source.file)?;
    owner.verify()?;
    let bytes = read_opened_exact_file(source, before.len())?;
    owner.verify()?;
    Ok((bytes, owner))
}

/// An explicit first-save optional Reference member has a stored exact
/// length and SHA-256. Reuse the actual no-follow file admission and EOF
/// checks, with one bounded streaming window and a retained named owner.
pub(super) fn verify_first_save_reference(
    path: &Path,
    size: u64,
    expected: [u8; 32],
) -> Result<crate::storage::OwnedPath> {
    #[cfg(test)]
    super::recovery_read_hook::reading(path)?;
    let before = fs::symlink_metadata(path)?;
    let mut source = OpenedSavedFile::open(path, &before, size)?;
    if source.opened.len() != size {
        return Err(NativeBackupError::Changed);
    }
    let owner = crate::storage::OwnedPath::from_open_file(path, &source.file)?;
    owner.verify()?;
    let mut remaining = size;
    let mut hash = Sha256::new();
    let mut output = vec![0; remaining.min(VERIFY_FILE_WINDOW as u64) as usize];
    while remaining != 0 {
        let n = remaining.min(output.len() as u64) as usize;
        let part = output.get_mut(..n).ok_or(NativeBackupError::Limit)?;
        source.file.read_exact(part)?;
        hash.update(part);
        remaining -= n as u64;
    }
    source.finish_exact(size)?;
    owner.verify()?;
    let actual: [u8; 32] = hash.finalize().into();
    if actual != expected {
        return Err(NativeBackupError::Changed);
    }
    Ok(owner)
}
/// Match the actual byte authority of a retained board picture against
/// an existing named companion, with a single bounded streaming window.
/// The whole-file identity must remain unchanged through this read.
pub(super) fn verify_named_board_bytes(path: &Path, expected: &[u8]) -> Result<crate::storage::OwnedPath> {
    #[cfg(test)]
    super::recovery_read_hook::reading(path)?;
    let before = fs::symlink_metadata(path)?;
    let size = expected.len() as u64;
    let mut source = OpenedSavedFile::open(path, &before, size)?;
    if source.opened.len() != size {
        return Err(NativeBackupError::Changed);
    }
    let owner = crate::storage::OwnedPath::from_open_file(path, &source.file)?;
    owner.verify()?;
    let mut output = vec![0; expected.len().min(VERIFY_FILE_WINDOW)];
    for chunk in expected.chunks(VERIFY_FILE_WINDOW) {
        let part = output.get_mut(..chunk.len()).ok_or(NativeBackupError::Limit)?;
        source.file.read_exact(part)?;
        if part != chunk {
            return Err(NativeBackupError::Changed);
        }
    }
    source.finish_exact(size)?;
    owner.verify()?;
    Ok(owner)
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
    exact_png_zlib_with_window(bytes, w, h, channels, max_side, PNG_PROOF_WINDOW, |_, _, _, _| {})
}

// miniz_oxide 0.8.9's InflateState owns its LZ dictionary and the zlib
// checksum; none of its output bytes are needed by this separate proof.
// Keep only one reusable 64 KiB heap drain, not a second full image.
// The actual caller still independently decodes every pixel and checks
// physical chunks, format, CRC and exact output using its native decoder.
const PNG_PROOF_WINDOW: usize = 64 * 1024;

// The full-size window is a test-only baseline of the original policy:
// the extra capacity-refill branch below cannot accept a full-size
// sentinel write, because that already exceeds the exact row bound.
// The observer is a zero-sized no-op in the production instance.
fn exact_png_zlib_with_window(
    bytes: &[u8],
    w: u32,
    h: u32,
    channels: usize,
    max_side: u32,
    window: usize,
    mut observed: impl FnMut(usize, usize, usize, bool),
) -> Result<()> {
    use miniz_oxide::{
        DataFormat, MZError, MZFlush, MZStatus,
        inflate::{
            TINFLStatus,
            stream::{InflateState, inflate},
        },
    };
    if max_side == 0
        || max_side > 2048
        || !matches!(channels, 3 | 4)
        || w == 0
        || h == 0
        || w > max_side
        || h > max_side
        || window == 0
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
    {
        return Err(invalid("saved layer zlib bounds or signature"));
    }
    let expected = (w as usize * channels + 1) * h as usize;
    // Keep the exact original excess-output sentinel across every refill:
    // even after all expected rows drain, offer one byte to prove whether
    // there is more output, or only the terminal Adler/trailer to consume.
    let mut output = vec![0; window.min(expected + 1)];
    let mut state = InflateState::new_boxed(DataFormat::Zlib);
    let (mut at, mut written, mut ended, mut seen) = (8usize, 0usize, false, false);
    let bad = || invalid("saved layer zlib stream length or checksum");
    for _ in 0..65_536 {
        let head = bytes.get(at..at.checked_add(8).ok_or_else(bad)?).ok_or_else(bad)?;
        let (length, kind) = head.split_first_chunk::<4>().ok_or_else(bad)?;
        let len = u32::from_be_bytes(*length) as usize;
        let start = at + 8;
        let end = start.checked_add(len).ok_or_else(bad)?;
        let next = end.checked_add(4).ok_or_else(bad)?;
        let mut input = bytes.get(start..end).ok_or_else(bad)?;
        if next > bytes.len() {
            return Err(bad());
        }
        at = next;
        if kind == b"IDAT" {
            seen = true;
            while !input.is_empty() {
                if ended {
                    return Err(bad());
                }
                let room = output.len().min(expected + 1 - written);
                let result = inflate(&mut state, input, output.get_mut(..room).ok_or_else(bad)?, MZFlush::None);
                observed(output.len(), result.bytes_consumed, result.bytes_written, false);
                written = written.checked_add(result.bytes_written).ok_or_else(bad)?;
                if written > expected || result.bytes_consumed > input.len() || result.bytes_written > room {
                    return Err(bad());
                }
                input = input.get(result.bytes_consumed..).ok_or_else(bad)?;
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
        } else if kind == b"IEND" {
            if !seen || len != 0 || at != bytes.len() {
                return Err(bad());
            }
            // If the last IDAT was consumed with dictionary output pending,
            // finish must actually reach the complete Adler-checked end.
            while !ended {
                let room = output.len().min(expected + 1 - written);
                let result = inflate(&mut state, &[], output.get_mut(..room).ok_or_else(bad)?, MZFlush::Finish);
                observed(output.len(), result.bytes_consumed, result.bytes_written, true);
                written = written.checked_add(result.bytes_written).ok_or_else(bad)?;
                if written > expected || result.bytes_consumed != 0 || result.bytes_written > room {
                    return Err(bad());
                }
                match result.status {
                    Ok(MZStatus::StreamEnd) => ended = true,
                    Ok(MZStatus::Ok) if result.bytes_written != 0 => {}
                    // In the pinned stream API, Finish may report Buf
                    // for exhausted caller output while its internal
                    // decoder still has output/known end to drain. Only
                    // that precise positive, capacity-limited case may
                    // retry Finish; no malformed input, checksum failure,
                    // NeedsMoreInput or progress-free Buf is accepted.
                    // Final success still requires StreamEnd below.
                    Err(MZError::Buf)
                        if result.bytes_written == room
                            && matches!(state.last_status(), TINFLStatus::HasMoreOutput | TINFLStatus::Done) => {}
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

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    struct ProofCounts {
        scratch: usize,
        consumed: usize,
        written: usize,
        calls: usize,
        finish_calls: usize,
    }
    fn proof_counts(bytes: &[u8], w: u32, h: u32, c: usize, window: usize) -> (Result<()>, ProofCounts) {
        let mut stats = ProofCounts::default();
        let result = exact_png_zlib_with_window(bytes, w, h, c, 2048, window, |scratch, used, made, finish| {
            stats.scratch = stats.scratch.max(scratch);
            stats.consumed += used;
            stats.written += made;
            stats.calls += 1;
            stats.finish_calls += usize::from(finish);
        });
        (result, stats)
    }
    fn proof_png(w: u32, h: u32, c: usize, parts: &[&[u8]]) -> Vec<u8> {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
            png.extend_from_slice(&(body.len() as u32).to_be_bytes());
            let at = png.len();
            png.extend_from_slice(kind);
            png.extend_from_slice(body);
            let crc = menrva_engine::zip::crc32(&png[at..]);
            png.extend_from_slice(&crc.to_be_bytes());
        }
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[8, if c == 4 { 6 } else { 2 }, 0, 0, 0]);
        chunk(&mut png, b"IHDR", &ihdr);
        for p in parts {
            chunk(&mut png, b"IDAT", p);
        }
        chunk(&mut png, b"IEND", &[]);
        png
    }
    /// One real zlib stream of non-interlaced filter-zero scanlines, with
    /// both compressible and irregular pixels and arbitrary alpha. The
    /// expected native decoded pixels are specified independently of the
    /// proof validator and are compared byte-for-byte.
    fn proof_rows(w: u32, h: u32, c: usize, repetitive: bool) -> (Vec<u8>, Vec<u8>) {
        let row = w as usize * c;
        let mut raw = Vec::with_capacity((row + 1) * h as usize);
        let mut pixels = Vec::with_capacity(row * h as usize);
        let mut rng = 1u32;
        for y in 0..h {
            raw.push(0);
            for x in 0..w {
                rng ^= rng << 13;
                rng ^= rng >> 17;
                rng ^= rng << 5;
                let p = if repetitive {
                    [x as u8, (x % 5) as u8, (y % 7) as u8, ((x + y) % 7 * 31) as u8]
                } else {
                    rng.to_le_bytes()
                };
                raw.extend_from_slice(&p[..c]);
                pixels.extend_from_slice(&p[..c]);
            }
        }
        (raw, pixels)
    }

    #[test]
    fn native_png_proof_window_matches_full_baseline_and_exact_pixel_decode() {
        // Actual maximum backup surface, a large less-compressible
        // smaller RGBA layer, and original-depth 8-bit RGB ORA input.
        for (w, h, c, repetitive) in [(1024, 1024, 4, true), (257, 269, 4, false), (511, 97, 3, false)] {
            let (raw, pixels) = proof_rows(w, h, c, repetitive);
            let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
            let n = compressed.len();
            assert!(n > 6);
            // Split the zlib header and the final Adler bytes across
            // physical IDAT boundaries, with legal empty IDATs too.
            let parts = [
                &compressed[..1],
                &[][..],
                &compressed[1..n - 3],
                &compressed[n - 3..n - 1],
                &[][..],
                &compressed[n - 1..],
            ];
            for bytes in [proof_png(w, h, c, &[&compressed]), proof_png(w, h, c, &parts)] {
                let (old, baseline) = proof_counts(&bytes, w, h, c, usize::MAX);
                let (new, bounded) = proof_counts(&bytes, w, h, c, PNG_PROOF_WINDOW);
                old.unwrap();
                new.unwrap();
                exact_png_zlib(&bytes, w, h, c, 2048).unwrap();
                assert_eq!(baseline.scratch, raw.len() + 1);
                assert_eq!(bounded.scratch, (raw.len() + 1).min(PNG_PROOF_WINDOW));
                assert_eq!((baseline.consumed, baseline.written), (compressed.len(), raw.len()));
                assert_eq!((bounded.consumed, bounded.written), (compressed.len(), raw.len()));
                assert!(bounded.calls > 1);
                if c == 4 {
                    assert_eq!(strict_layer_png(&bytes, w, h).unwrap(), pixels);
                } else {
                    let mut reader = png::Decoder::new(std::io::Cursor::new(&bytes)).read_info().unwrap();
                    let mut actual = vec![0; reader.output_buffer_size().unwrap()];
                    let frame = reader.next_frame(&mut actual).unwrap();
                    assert_eq!(frame.buffer_size(), pixels.len());
                    reader.finish().unwrap();
                    assert_eq!(actual, pixels);
                }
                eprintln!("{w}x{h} c{c} proof baseline {baseline:?}; bounded {bounded:?}");
            }
        }
    }

    #[test]
    fn native_png_proof_window_refuses_corrupt_member_and_extent_like_original() {
        let (w, h, c) = (389, 87, 4);
        let (raw, pixels) = proof_rows(w, h, c, true);
        let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
        let n = compressed.len();
        assert!(n > 8);
        // Rebuild real chunks/CRCs. No fixture is admitted merely because
        // a PNG's physical IEND or outer CRC remains good.
        let mut tail = compressed.clone();
        tail.push(0);
        let mut concat = compressed.clone();
        concat.extend_from_slice(&compressed);
        let mut bad_adler = compressed.clone();
        *bad_adler.last_mut().unwrap() ^= 1;
        let shorter = miniz_oxide::deflate::compress_to_vec_zlib(&raw[..raw.len() - 1], 6);
        let mut raw_long = raw.clone();
        raw_long.push(0);
        let longer = miniz_oxide::deflate::compress_to_vec_zlib(&raw_long, 6);
        let valid = proof_png(w, h, c, &[&compressed[..n - 1], &compressed[n - 1..]]);
        // Smaller experimental windows force both dictionary-pending and
        // caller-buffer refill states, without allowing any one incorrect
        // extra row, truncated trailer or second member to count as EOF.
        for window in [257, 32 * 1024, PNG_PROOF_WINDOW, usize::MAX] {
            let (good, counts) = proof_counts(&valid, w, h, c, window);
            good.unwrap();
            assert_eq!((counts.consumed, counts.written), (n, raw.len()));
            for wrong in [
                proof_png(w, h, c, &[&tail]),
                proof_png(w, h, c, &[&compressed, &[0]]),
                proof_png(w, h, c, &[&concat]),
                proof_png(w, h, c, &[&compressed, &compressed]),
                proof_png(w, h, c, &[&bad_adler]),
                proof_png(w, h, c, &[&compressed[..n - 1]]),
                proof_png(w, h, c, &[&compressed[..n - 4]]),
                proof_png(w, h, c, &[&shorter]),
                proof_png(w, h, c, &[&longer]),
            ] {
                assert!(proof_counts(&wrong, w, h, c, window).0.is_err(), "window {window} admitted corrupt stream");
                assert!(exact_png_zlib(&wrong, w, h, c, 1024).is_err());
            }
        }
        assert_eq!(strict_layer_png(&valid, w, h).unwrap(), pixels);
        // Native trimming semantics are not changed by the proof: the
        // exact decoded rows are still placed in an ordinary zero canvas.
        let trimmed = strict_layer_png(&valid, w + 1, h + 1).unwrap();
        let stride = (w + 1) as usize * 4;
        let row = w as usize * 4;
        for (actual, expected) in trimmed.chunks_exact(stride).take(h as usize).zip(pixels.chunks_exact(row)) {
            assert_eq!(&actual[..row], expected);
            assert_eq!(&actual[row..], &[0u8; 4]);
        }
        assert!(trimmed[stride * h as usize..].iter().all(|&v| v == 0));
    }

    /// Run separately in optimized, isolated processes with
    /// MENRVA_PNG_PROOF_WINDOW=full or bounded. Tests actual proof calls
    /// and requested heap slice; external /usr/bin/time -v can also
    /// compare peak process RSS on the same fixed corpus (fixture setup
    /// is common, so proof slice counters are the isolated memory result).
    /// Do not treat the deterministic scratch reduction as a measured wall speedup.
    #[test]
    #[ignore = "explicit native bounded PNG proof performance comparison"]
    fn native_png_proof_window_benchmark() {
        let window = if std::env::var("MENRVA_PNG_PROOF_WINDOW").is_ok_and(|v| v == "full") {
            usize::MAX
        } else {
            PNG_PROOF_WINDOW
        };
        for (w, h, c, repetitive) in [(1024, 1024, 4, true), (2048, 2048, 4, true), (1024, 1024, 3, false)] {
            let (raw, _) = proof_rows(w, h, c, repetitive);
            let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
            let bytes = proof_png(w, h, c, &[&compressed]);
            let encoded = compressed.len();
            drop(raw);
            drop(compressed);
            let (warm, expected) = proof_counts(&bytes, w, h, c, window);
            warm.unwrap();
            let mut elapsed = Vec::new();
            for _ in 0..9 {
                let started = std::time::Instant::now();
                let (result, stats) = proof_counts(std::hint::black_box(&bytes), w, h, c, window);
                result.unwrap();
                assert_eq!(expected, stats);
                elapsed.push(started.elapsed());
            }
            elapsed.sort_unstable();
            eprintln!(
                "window {window} {w}x{h} c{c} compressed={} median {:?} counts {expected:?}",
                encoded, elapsed[4]
            );
        }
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
// A second, independent verification read is required after copying:
// the source may have changed since the manifest was made. Here only its
// exact byte count and SHA are needed, so never allocate a complete layer,
// store or retained history entry merely to discard the buffer.
const VERIFY_FILE_WINDOW: usize = 64 * 1024;
fn verify_source_entry(
    path: &Path,
    entry: &Entry,
    cancelled: &dyn Fn() -> bool,
    observed: impl FnMut(usize, usize),
) -> Result<()> {
    check_cancel(cancelled)?;
    let before = fs::symlink_metadata(path)?;
    admit_source_metadata(&before, MAX_ENTRY)?;
    if entry.size > MAX_ENTRY {
        return Err(NativeBackupError::Limit);
    }
    if before.len() != entry.size {
        return Err(NativeBackupError::Changed);
    }
    let mut source = OpenedSavedFile::open(path, &before, MAX_ENTRY)?;
    verify_opened_source_entry(&mut source, entry, cancelled, observed)
}
/// Fingerprint an already admitted saved file without retaining its bytes.
/// The same length/EOF/current-name checks serve both the initial manifest
/// capture and its later independent verification. A caller walking many
/// members may keep just one scratch allocation, never a complete entry.
fn fingerprint_opened_source(
    source: &mut OpenedSavedFile<'_>,
    cancelled: &dyn Fn() -> bool,
    output: &mut Vec<u8>,
    mut observed: impl FnMut(usize, usize),
) -> Result<(u64, [u8; 32])> {
    check_cancel(cancelled)?;
    let size = source.opened.len();
    if size > MAX_ENTRY {
        return Err(NativeBackupError::Limit);
    }
    let count = usize::try_from(size).map_err(|_| NativeBackupError::Limit)?;
    let window = count.min(VERIFY_FILE_WINDOW);
    // Avoid geometric capacity growth above our chosen window. Earlier
    // small files don't force the whole 64 KiB allocation; later files
    // can reuse an existing allocation even after a smaller logical span.
    if output.capacity() < window {
        *output = vec![0; window];
    } else {
        output.resize(window, 0);
    }
    let mut remaining = count;
    let mut hash = Sha256::new();
    while remaining > 0 {
        check_cancel(cancelled)?;
        let n = output.len().min(remaining);
        let chunk = output.get_mut(..n).ok_or(NativeBackupError::Limit)?;
        if let Err(e) = source.file.read_exact(chunk) {
            return Err(if e.kind() == std::io::ErrorKind::UnexpectedEof {
                NativeBackupError::Changed
            } else {
                e.into()
            });
        }
        hash.update(chunk);
        remaining -= n;
        observed(output.len(), n);
    }
    check_cancel(cancelled)?;
    source.finish_exact(MAX_ENTRY)?;
    Ok((size, hash.finalize().into()))
}

fn verify_opened_source_entry(
    source: &mut OpenedSavedFile<'_>,
    entry: &Entry,
    cancelled: &dyn Fn() -> bool,
    observed: impl FnMut(usize, usize),
) -> Result<()> {
    if source.opened.len() != entry.size {
        return Err(NativeBackupError::Changed);
    }
    let mut output = Vec::new();
    let (size, actual) = fingerprint_opened_source(source, cancelled, &mut output, observed)?;
    if size != entry.size || actual != entry.sha256 {
        return Err(NativeBackupError::Changed);
    }
    Ok(())
}

fn capture_entry_fingerprint(
    path: &Path,
    name: &str,
    cancelled: &dyn Fn() -> bool,
    output: &mut Vec<u8>,
    observed: impl FnMut(usize, usize),
) -> Result<Entry> {
    check_cancel(cancelled)?;
    let before = fs::symlink_metadata(path)?;
    let mut source = OpenedSavedFile::open(path, &before, MAX_ENTRY)?;
    let (size, sha256) = fingerprint_opened_source(&mut source, cancelled, output, observed)?;
    Ok(Entry { name: name.to_owned(), size, sha256 })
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
        verify_source_entry(
            &required(version_file_root(root, history_root, &entry.name), &entry.name)?,
            entry,
            cancelled,
            |_, _| {},
        )?;
    }
    Ok(())
}
// These files are never identified by their .part suffix alone. Keep the
// exclusive opened handle, pin its directory where the platform permits,
// and refuse publication/cleanup of a different named inode/handle.
struct PartParent {
    path: PathBuf,
    #[cfg(unix)]
    directory: fs::File,
    #[cfg(windows)]
    identity: same_file::Handle,
}

#[cfg(windows)]
fn open_part_windows_directory(path: &Path) -> Result<same_file::Handle> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    // FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT.
    // Access mode 0 obtains directory identity without asking to list it.
    let file = fs::OpenOptions::new().access_mode(0).custom_flags(0x0200_0000 | 0x0020_0000).open(path)?;
    let m = file.metadata()?;
    if !m.file_type().is_dir() || m.file_attributes() & 0x400 != 0 {
        return Err(invalid("native backup staging parent is not a regular directory"));
    }
    Ok(same_file::Handle::from_file(file)?)
}

impl PartParent {
    fn open(path: &Path) -> Result<Self> {
        if !fs::symlink_metadata(path)?.file_type().is_dir() {
            return Err(invalid("native backup staging parent is not a regular directory"));
        }
        #[cfg(unix)]
        let directory = {
            use rustix::fs::{Mode, OFlags, open};
            // Linux O_PATH pins a directory even without listing permission.
            #[cfg(any(target_os = "linux", target_os = "android"))]
            let access = OFlags::PATH;
            #[cfg(not(any(target_os = "linux", target_os = "android")))]
            let access = OFlags::RDONLY;
            fs::File::from(
                open(path, access | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty())
                    .map_err(std::io::Error::from)?,
            )
        };
        #[cfg(windows)]
        let identity = open_part_windows_directory(path)?;
        #[cfg(not(any(unix, windows)))]
        return Err(NativeBackupError::Unsupported(
            "Native backup staging file identity is unavailable on this platform.",
        ));
        #[cfg(any(unix, windows))]
        {
            let parent = Self {
                path: path.to_owned(),
                #[cfg(unix)]
                directory,
                #[cfg(windows)]
                identity,
            };
            parent.verify()?;
            Ok(parent)
        }
    }
    fn verify(&self) -> Result<()> {
        let named = fs::symlink_metadata(&self.path)?;
        if !named.file_type().is_dir() {
            return Err(NativeBackupError::Changed);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let actual = self.directory.metadata()?;
            if !actual.file_type().is_dir() || (actual.dev(), actual.ino()) != (named.dev(), named.ino()) {
                return Err(NativeBackupError::Changed);
            }
        }
        #[cfg(windows)]
        if open_part_windows_directory(&self.path)? != self.identity {
            return Err(NativeBackupError::Changed);
        }
        #[cfg(not(any(unix, windows)))]
        return Err(NativeBackupError::Unsupported(
            "Native backup staging file identity is unavailable on this platform.",
        ));
        #[cfg(any(unix, windows))]
        Ok(())
    }
    fn create_exclusive(&self, leaf: &std::ffi::OsStr) -> Result<fs::File> {
        self.verify()?;
        #[cfg(unix)]
        {
            use rustix::fs::{Mode, OFlags, openat};
            // Same ordinary file mode/umask as the previous writer; actual
            // creation is relative to the admitted directory, not a second
            // interpretation of an absolute ancestor path.
            let mode = Mode::RUSR | Mode::WUSR | Mode::RGRP | Mode::WGRP | Mode::ROTH | Mode::WOTH;
            Ok(fs::File::from(
                openat(
                    &self.directory,
                    leaf,
                    OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    mode,
                )
                .map_err(std::io::Error::from)?,
            ))
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            Ok(fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .custom_flags(0x0020_0000)
                .open(self.path.join(leaf))?)
        }
        #[cfg(not(any(unix, windows)))]
        Err(NativeBackupError::Unsupported("Native backup staging file identity is unavailable on this platform."))
    }
    fn open_leaf(&self, leaf: &std::ffi::OsStr) -> Result<fs::File> {
        #[cfg(unix)]
        let file = {
            use rustix::fs::{Mode, OFlags, openat};
            fs::File::from(
                openat(
                    &self.directory,
                    leaf,
                    OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .map_err(std::io::Error::from)?,
            )
        };
        #[cfg(not(unix))]
        let file = {
            self.verify()?;
            open_source_leaf(&self.path.join(leaf))?
        };
        admit_source_metadata(&file.metadata()?, MAX_ARCHIVE)?;
        Ok(file)
    }
    fn verify_stamped_leaf(&self, leaf: &std::ffi::OsStr, file: &fs::File, stamp: &fs::Metadata) -> Result<()> {
        self.verify()?;
        let opened = file.metadata()?;
        admit_source_metadata(&opened, MAX_ARCHIVE)?;
        if !same_source_stamp(stamp, &opened) {
            return Err(NativeBackupError::Changed);
        }
        let named = self.open_leaf(leaf)?;
        if !same_regular_handle(file, &named)? || !same_source_stamp(&opened, &named.metadata()?) {
            return Err(NativeBackupError::Changed);
        }
        Ok(())
    }
    fn remove_owned(&self, leaf: &std::ffi::OsStr, file: &fs::File) -> Result<()> {
        // On Unix this can reclaim our exact link in the pinned directory
        // even after its pathname moves. Never traverse a replacement
        // parent, and never reclaim a different/nonregular leaf.
        let named = self.open_leaf(leaf)?;
        if !same_regular_handle(file, &named)? {
            return Err(NativeBackupError::Changed);
        }
        #[cfg(unix)]
        rustix::fs::unlinkat(&self.directory, leaf, rustix::fs::AtFlags::empty()).map_err(std::io::Error::from)?;
        #[cfg(not(unix))]
        {
            self.verify()?;
            fs::remove_file(self.path.join(leaf))?;
        }
        Ok(())
    }
}

fn same_regular_handle(a: &fs::File, b: &fs::File) -> Result<bool> {
    let a_meta = a.metadata()?;
    let b_meta = b.metadata()?;
    admit_source_metadata(&a_meta, MAX_ARCHIVE)?;
    admit_source_metadata(&b_meta, MAX_ARCHIVE)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok((a_meta.dev(), a_meta.ino()) == (b_meta.dev(), b_meta.ino()))
    }
    #[cfg(windows)]
    {
        Ok(same_file::Handle::from_file(a.try_clone()?)? == same_file::Handle::from_file(b.try_clone()?)?)
    }
    #[cfg(not(any(unix, windows)))]
    Err(NativeBackupError::Unsupported("Native backup staging file identity is unavailable on this platform."))
}

struct Part {
    parent: PartParent,
    leaf: std::ffi::OsString,
    // The exact exclusive file stays open throughout writing, verification,
    // and publication. A clone never resolves the mutable stage path.
    file: fs::File,
}
impl Part {
    fn path(&self) -> PathBuf {
        self.parent.path.join(&self.leaf)
    }
    fn seal(&self) -> Result<fs::Metadata> {
        let stamp = self.file.metadata()?;
        self.parent.verify_stamped_leaf(&self.leaf, &self.file, &stamp)?;
        Ok(stamp)
    }
    fn verified_file(&self, stamp: &fs::Metadata) -> Result<fs::File> {
        self.parent.verify_stamped_leaf(&self.leaf, &self.file, stamp)?;
        Ok(self.file.try_clone()?)
    }
    fn check_published(&self, leaf: &std::ffi::OsStr, before: &fs::Metadata) -> Result<()> {
        let after = self.file.metadata()?;
        // Our own hardlink/rename can legitimately change ctime. Across
        // that syscall keep size/mtime and actual inode/handle, then use
        // the refreshed state as the named identity witness.
        if after.len() != before.len() || after.modified().ok() != before.modified().ok() {
            return Err(NativeBackupError::Changed);
        }
        self.parent.verify_stamped_leaf(leaf, &self.file, &after)
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn link_opened(&self, leaf: &std::ffi::OsStr) -> std::io::Result<()> {
        use rustix::fs::{AtFlags, linkat};
        use rustix::io::Errno;
        // Either operation links the actual open handle, not the mutable
        // .part pathname. AT_EMPTY_PATH may need CAP_DAC_READ_SEARCH.
        match linkat(&self.file, "", &self.parent.directory, leaf, AtFlags::EMPTY_PATH) {
            Ok(()) => Ok(()),
            Err(e)
                if e == Errno::PERM
                    || e == Errno::ACCESS
                    || e == Errno::NOENT
                    || e == Errno::INVAL
                    || e == Errno::NOSYS
                    || e == Errno::NOTSUP
                    || e == Errno::OPNOTSUPP =>
            {
                self.link_opened_proc(leaf)
            }
            Err(e) => Err(e.into()),
        }
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn link_opened_proc(&self, leaf: &std::ffi::OsStr) -> std::io::Result<()> {
        use rustix::fs::{AtFlags, CWD, linkat};
        use std::os::fd::AsRawFd;
        let proc_fd = format!("/proc/self/fd/{}", self.file.as_raw_fd());
        linkat(CWD, proc_fd.as_str(), &self.parent.directory, leaf, AtFlags::SYMLINK_FOLLOW)
            .map_err(std::io::Error::from)
    }
    fn publish_new(&self, leaf: &std::ffi::OsStr, seal: &fs::Metadata) -> Result<()> {
        self.parent.verify_stamped_leaf(&self.leaf, &self.file, seal)?;
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let linked = self.link_opened(leaf);
        #[cfg(all(unix, not(any(target_os = "linux", target_os = "android"))))]
        let linked = rustix::fs::linkat(
            &self.parent.directory,
            &self.leaf,
            &self.parent.directory,
            leaf,
            rustix::fs::AtFlags::empty(),
        )
        .map_err(std::io::Error::from);
        #[cfg(not(unix))]
        let linked = fs::hard_link(self.path(), self.parent.path.join(leaf));
        linked.map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists { NativeBackupError::Exists } else { e.into() }
        })?;
        // A filesystem without the exact supported publication operation
        // cannot silently copy/overwrite. On path-link platforms there is
        // no compare-and-link syscall; uncertain names never report a
        // verified success, and aren't blindly deleted on failure.
        self.check_published(leaf, seal).map_err(|e| {
            invalid(format!(
                "published backup ownership could not be verified; destination left intact for inspection ({e})"
            ))
        })
    }
    fn replace_cover(&self, old: &mut OpenedSavedFile<'_>, seal: &fs::Metadata) -> Result<()> {
        let leaf = std::ffi::OsStr::new("thumbnail.png");
        old.finish_exact(MAX_ENTRY)?;
        self.parent.verify_stamped_leaf(leaf, &old.file, &old.opened)?;
        self.parent.verify_stamped_leaf(&self.leaf, &self.file, seal)?;
        // This replacement is only the previously verified derived cover
        // inside the still-unpublished restore/copy directory.
        #[cfg(unix)]
        rustix::fs::renameat(&self.parent.directory, &self.leaf, &self.parent.directory, leaf)
            .map_err(std::io::Error::from)?;
        #[cfg(not(unix))]
        fs::rename(self.path(), self.parent.path.join(leaf))?;
        self.check_published(leaf, seal)
    }
}
impl Drop for Part {
    fn drop(&mut self) {
        match self.parent.remove_owned(&self.leaf, &self.file) {
            Ok(()) => (),
            Err(NativeBackupError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => log::warn!("leaving native backup temporary alone ({}): {e}", self.path().display()),
        }
    }
}

fn create_part(parent: &Path) -> Result<(Part, fs::File)> {
    let parent = PartParent::open(parent)?;
    for _ in 0..128 {
        let leaf = std::ffi::OsString::from(format!(
            ".procraft-native-backup-{}-{}.part",
            std::process::id(),
            NEXT_PART.fetch_add(1, Ordering::Relaxed)
        ));
        match parent.create_exclusive(&leaf) {
            Ok(file) => {
                let part = Part { parent, leaf, file };
                let writer = part.file.try_clone()?;
                return Ok((part, writer));
            }
            Err(NativeBackupError::Io(e)) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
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
    export_reviewed_saved_native_backup(source, target, cancelled, progress, &|| true)
}

/// Native host variant for an earlier reviewed saved source. The caller
/// keeps its actual closed-artwork lease and supplies the original source
/// observation, not a newly captured one. The archive's independent exact
/// byte/manifest checks and exclusive publication remain unchanged.
pub fn export_reviewed_saved_native_backup(
    source: &Path,
    target: &Path,
    cancelled: &dyn Fn() -> bool,
    progress: &dyn Fn(f32),
    reviewed: &dyn Fn() -> bool,
) -> Result<NativeBackupReceipt> {
    // A vanished or replaced reviewed row is a stale selection, not an
    // invitation to resolve the current filesystem name as another source.
    if !reviewed() {
        return Err(NativeBackupError::Changed);
    }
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
    // The picker or warning may have waited while the saved project changed.
    // Refuse before reading/planning or allocating a private archive stage.
    if !reviewed() {
        return Err(NativeBackupError::Changed);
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
    let seal = part.seal()?;
    // Validate again that the source and copied raw data still belong to
    // the same actual saved document and carrier. Verify the written ZIP
    // before publishing it, not merely the writer's success return.
    let second = plan(&root, cancelled)?;
    if source.names != second.names || source.missing != second.missing {
        return Err(NativeBackupError::Changed);
    }
    verify_files(&root, &second, &manifest, cancelled)?;
    {
        // Independently read the completed archive from a clone of the
        // exact reserved descriptor, never a mutable temporary pathname.
        let (zip, back, back_bytes) = read_archive_file(part.verified_file(&seal)?)?;
        if back != manifest || back_bytes != bytes {
            return Err(invalid("archive manifest changed on disk"));
        }
        for e in &manifest.files {
            verify_archive_entry(&zip, e, cancelled)?;
        }
    }
    progress(0.95);
    check_cancel(cancelled)?;
    // The archive itself is exact, but that is not permission to back up
    // a different saved Gallery owner. Check the original review again
    // after the actual source and archive reads, before final publication.
    if !reviewed() {
        return Err(NativeBackupError::Changed);
    }
    // Atomic no-overwrite, with completed staging identity revalidated
    // after the last progress callback and cancellation/review gates.
    part.publish_new(name, &seal)?;
    progress(1.0);
    Ok(receipt(&manifest, &bytes))
}

// Only the separate, versioned portable .pcbak owner uses this admission:
// its original v1 writer and today's writer both emit exact stored records.
// Repacked valid ZIP64/descriptor archives can still prove the same manifest.
// Ordinary artwork/package and legacy history recovery remain independent.
fn read_archive(path: &Path) -> Result<(StrictZipReader<'static>, Manifest, Vec<u8>)> {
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
    read_archive_file(file)
}
fn read_archive_file(file: fs::File) -> Result<(StrictZipReader<'static>, Manifest, Vec<u8>)> {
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
/// The new ZIP is verified independently from its source and manifest.
/// Its own v1 STORED members can be streamed through both the exact ZIP
/// CRC and manifest SHA without retaining complete payloads. Repacked
/// DEFLATE members keep their existing strict inflater/admission path.
fn verify_archive_entry(zip: &StrictZipReader<'_>, e: &Entry, cancelled: &dyn Fn() -> bool) -> Result<()> {
    use menrva_engine::zip::VerifiedChunksError;
    check_cancel(cancelled)?;
    let mut count = 0u64;
    let mut hash = Sha256::new();
    match zip.visit_verified(&e.name, |chunk| {
        check_cancel(cancelled)?;
        count = count.checked_add(chunk.len() as u64).ok_or(NativeBackupError::Limit)?;
        if count > e.size {
            return Err(invalid(format!("digest mismatch {}", e.name)));
        }
        hash.update(chunk);
        Ok(())
    }) {
        Ok(()) => (),
        Err(VerifiedChunksError::Unreadable) => return Err(invalid(format!("unreadable {}", e.name))),
        Err(VerifiedChunksError::Visitor(error)) => return Err(error),
    }
    check_cancel(cancelled)?;
    let actual: [u8; 32] = hash.finalize().into();
    if count != e.size || actual != e.sha256 {
        return Err(invalid(format!("digest mismatch {}", e.name)));
    }
    Ok(())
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
                    && fs::symlink_metadata(parent).is_ok_and(|m| m.file_type().is_dir()) => {}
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
fn publish_restored_thumbnail(root: &Path, thumbnail: RestoredThumbnail, expected: Option<&Entry>) -> Result<()> {
    let RestoredThumbnail::Private(bytes) = thumbnail else { return Ok(()) };
    let leaf = std::ffi::OsStr::new("thumbnail.png");
    let entry = expected
        .filter(|e| e.name == "thumbnail.png")
        .ok_or_else(|| invalid("missing verified private cover receipt"))?;
    let path = required(root, "thumbnail.png")?;
    let before = fs::symlink_metadata(&path)?;
    let mut old = OpenedSavedFile::open(&path, &before, MAX_ENTRY)?;
    // Revalidate the actual archived derivative before removing or
    // replacing it. The source manifest, not merely the current pathname,
    // authorizes this non-destructive cover repair in the hidden stage.
    verify_opened_source_entry(&mut old, entry, &|| false, |_, _| {})?;
    match bytes {
        Some(bytes) => {
            let (part, mut out) = create_part(root)?;
            out.write_all(&bytes)?;
            out.sync_all()?;
            drop(out);
            let seal = part.seal()?;
            if seal.len() != bytes.len() as u64 {
                return Err(NativeBackupError::Changed);
            }
            // Verify the newly generated cover from its opened reservation.
            use std::io::Seek;
            let mut file = part.verified_file(&seal)?;
            file.rewind()?;
            let mut actual = Vec::with_capacity(bytes.len());
            file.take(bytes.len() as u64).read_to_end(&mut actual)?;
            if actual != bytes {
                return Err(NativeBackupError::Changed);
            }
            part.replace_cover(&mut old, &seal)?;
        }
        None => {
            let parent = PartParent::open(root)?;
            old.finish_exact(MAX_ENTRY)?;
            parent.verify_stamped_leaf(leaf, &old.file, &old.opened)?;
            parent.remove_owned(leaf, &old.file)?;
            parent.verify()?;
        }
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

/// Native Gallery presentation of the exact note already bound into an admitted earlier-copy
/// offer. The existing public/UniFFI EarlierCopyOffer record and its identity remain unchanged.
pub struct EarlierCopyReview {
    pub offer: EarlierCopyOffer,
    pub info: crate::PreviousVersionInfo,
}

pub(crate) struct EarlierCopy {
    pub(crate) offer: EarlierCopyOffer,
    pub(crate) info: crate::PreviousVersionInfo,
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
        .filter(|n| *n > 0 && *n <= crate::previous::MAX_KEPT_MS)
        .ok_or_else(|| invalid("earlier-version date is not recorded"))?;
    Ok((previous, note, when))
}

/// Called under the original's closed-owner lease. With a fresh staging
/// path, creates only a copy of the exact files offered; never modifies
/// the previous version, current document or their shared history.
pub(crate) fn capture_earlier_copy(
    dir: &Path,
    stage: Option<&crate::gallery::EarlierCopyStage>,
    expected: Option<&EarlierCopyOffer>,
) -> Result<EarlierCopy> {
    let (previous, note, kept_ms) = earlier_note(dir)?;
    let source = plan_from(&previous, dir, &|| false)?;
    // Names already sorted and bounded by the original strict backup owner.
    let mut entries = Vec::with_capacity(source.names.len());
    let mut digest_window = Vec::new();
    for name in &source.names {
        let root = version_file_root(&previous, dir, name);
        // The offer's initial manifest needs SHA/size only, including
        // potentially very large retained history pieces. No need to
        // allocate each file merely to discard it after hashing.
        entries.push(capture_entry_fingerprint(
            &required(root, name)?,
            name,
            &|| false,
            &mut digest_window,
            |_, _| {},
        )?);
    }
    drop(digest_window);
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
        // Revalidate the actual reserved directory, not just an empty name.
        // The initial source receipt and exact per-entry content checks stay
        // unchanged. Before (and after) each staging write reject a changed
        // stage; do not admit a newly empty directory as a replacement.
        stage.verify()?;
        let mut initial = fs::read_dir(stage.path())
            .inspect_err(|_| stage.retain_uncertain("initial stage inventory is unavailable"))?;
        if initial.next().is_some() {
            stage.retain_uncertain("fresh earlier copy stage contains an unadmitted entry");
            return Err(invalid("earlier copy stage is not empty"));
        }
        drop(initial);
        for entry in manifest
            .files
            .iter()
            .filter(|e| e.name != "artwork.json")
            .chain(manifest.files.iter().filter(|e| e.name == "artwork.json"))
        {
            stage.verify()?;
            let root = version_file_root(&previous, dir, &entry.name);
            let bytes = read_exact_file(&required(root, &entry.name)?, MAX_ENTRY)?;
            if bytes.len() as u64 != entry.size || digest(&bytes) != entry.sha256 {
                return Err(NativeBackupError::Changed);
            }
            stage.verify()?;
            if let Err(e) = create_verified_file(stage.path(), &entry.name, &bytes) {
                if matches!(&e,NativeBackupError::Io(io) if io.kind()==std::io::ErrorKind::AlreadyExists) {
                    stage.retain_uncertain("an unrelated entry occupies an earlier-copy destination");
                }
                return Err(e);
            }
            stage.verify()?;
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
    if let Some(stage) = stage {
        stage.verify()?;
    }
    let info = crate::previous::kept_note_info(&note);
    Ok(EarlierCopy { offer, info, manifest })
}

// Exact names in the staged directory, before and after the native renderer.
fn verify_earlier_inventory(path: &Path, actual: &Plan) -> Result<()> {
    let mut after = BTreeSet::new();
    for e in fs::read_dir(path)? {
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
    Ok(())
}

// A native/cover failure can be ordinary (e.g. renderer unavailable or
// storage refused) and the exact owned stage can still be cleaned. Recheck
// the data only on that failure path; preserve it on any custody uncertainty.
fn retain_changed_earlier_stage(
    stage: &crate::gallery::EarlierCopyStage,
    actual: &Plan,
    capture: &EarlierCopy,
    reason: &str,
) {
    if stage.verify().is_err() {
        stage.retain_uncertain(reason);
        return;
    }
    if verify_files(stage.path(), actual, &capture.manifest, &|| false)
        .and_then(|_| verify_earlier_inventory(stage.path(), actual))
        .is_err()
        || stage.verify().is_err()
    {
        stage.retain_uncertain(reason);
    }
}

/// Run after releasing the original's closed-owner lease: native opening
/// of the isolated staging project must not recursively take that lease.
pub(crate) fn verify_earlier_copy(stage: &crate::gallery::EarlierCopyStage, capture: &EarlierCopy) -> Result<()> {
    stage.verify()?;
    let path = stage.path();
    let actual = plan(path, &|| false)
        .inspect_err(|_| stage.retain_uncertain("copied project could not be admitted for verification"))?;
    stage.verify()?;
    verify_files(path, &actual, &capture.manifest, &|| false)
        .inspect_err(|_| stage.retain_uncertain("copied entries differ from the admitted manifest"))?;
    // Before calling the renderer, check for unknown files as well as the
    // exact named manifest. Otherwise an unadmitted entry could be deleted
    // by ordinary stage cleanup after native refusal.
    verify_earlier_inventory(path, &actual)
        .inspect_err(|_| stage.retain_uncertain("staged inventory contains unknown, missing or unreadable entries"))?;
    stage.verify()?;
    let thumbnail = match verify_native_restore(path, &actual) {
        Ok(thumbnail) => thumbnail,
        Err(e) => {
            retain_changed_earlier_stage(
                stage,
                &actual,
                capture,
                "native refusal left an uncertain earlier-copy stage",
            );
            return Err(e);
        }
    };
    stage.verify()?;
    verify_files(path, &actual, &capture.manifest, &|| false)
        .inspect_err(|_| stage.retain_uncertain("native verification changed the admitted entries"))?;
    verify_earlier_inventory(path, &actual)
        .inspect_err(|_| stage.retain_uncertain("native verification changed the exact staged inventory"))?;
    // The private/public derivative policy may replace or remove a cover.
    // It has authority only within our independently verified stage.
    stage.verify()?;
    if let Err(e) =
        publish_restored_thumbnail(path, thumbnail, capture.manifest.files.iter().find(|e| e.name == "thumbnail.png"))
    {
        retain_changed_earlier_stage(
            stage,
            &actual,
            capture,
            "cover publication refusal left an uncertain earlier-copy stage",
        );
        return Err(e);
    }
    stage.verify()?;
    Ok(())
}

/// The actual exclusive restore members. A failed extraction can clean
/// its own partial writes without relying on the manifest's destination
/// names as deletion authority. No per-file whole-directory rescan.
struct RestoreInventory {
    root: PartParent,
    directories: std::collections::BTreeMap<String, PartParent>,
    files: std::collections::BTreeMap<String, crate::storage::OwnedPath>,
}

impl RestoreInventory {
    fn new(stage: &crate::gallery::NativeRestoreStage) -> Result<Self> {
        stage.verify()?;
        let root = PartParent::open(stage.path())?;
        stage.verify()?;
        Ok(Self { root, directories: Default::default(), files: Default::default() })
    }

    fn create(&mut self, stage: &crate::gallery::NativeRestoreStage, name: &str, data: &[u8]) -> Result<()> {
        if !safe_name(name) || self.files.contains_key(name) {
            return Err(invalid("unsafe or repeated restore name")); // i18n: literal — archive validation diagnostic
        }
        stage.verify()?;
        self.root.verify()?;
        let (folder, leaf) = name.rsplit_once('/').map_or((None, name), |(folder, leaf)| (Some(folder), leaf));
        let parent = if let Some(folder) = folder {
            if !self.directories.contains_key(folder) {
                let path = stage.path().join(folder);
                // Never adopt an existing unknown directory even if empty.
                fs::create_dir(&path)?;
                let pin = PartParent::open(&path)?;
                stage.verify()?;
                self.directories.insert(folder.to_owned(), pin);
            }
            self.directories.get(folder).ok_or(NativeBackupError::Changed)?
        } else {
            &self.root
        };
        let leaf = std::ffi::OsStr::new(leaf);
        let path = stage.path().join(name);
        let mut file = parent.create_exclusive(leaf)?;
        let written = file.write_all(data).and_then(|()| file.sync_all());
        // Even a partial failed write has an actual file owner. If no
        // receipt could be acquired, the exact-inventory gate will not
        // authorize deleting this unknown path.
        let owner = crate::storage::OwnedPath::from_open_file(&path, &file)?;
        self.files.insert(name.to_owned(), owner);
        written?;
        self.files.get(name).ok_or(NativeBackupError::Changed)?.verify()?;
        parent.verify()?;
        stage.verify()?;
        Ok(())
    }

    fn verify(&self, stage: &crate::gallery::NativeRestoreStage, journal: &str) -> Result<()> {
        stage.verify()?;
        self.root.verify()?;
        let mut seen = BTreeSet::new();
        let mut folders = BTreeSet::new();
        let mut held_journal = false;
        let file = |name: String, seen: &mut BTreeSet<String>| -> Result<()> {
            if !seen.insert(name.clone()) {
                return Err(NativeBackupError::Changed);
            }
            self.files.get(&name).ok_or(NativeBackupError::Changed)?.verify()?;
            Ok(())
        };
        for e in fs::read_dir(stage.path())? {
            let e = e?;
            let name = e.file_name().into_string().map_err(|_| invalid("unexpected restore file"))?;
            let kind = e.file_type()?;
            if name == journal && kind.is_file() {
                if held_journal {
                    return Err(NativeBackupError::Changed);
                }
                held_journal = true;
            } else if kind.is_dir() {
                if !folders.insert(name.clone()) {
                    return Err(NativeBackupError::Changed);
                }
                let pin = self.directories.get(&name).ok_or(NativeBackupError::Changed)?;
                pin.verify()?;
                for part in fs::read_dir(e.path())? {
                    let part = part?;
                    if !part.file_type()?.is_file() {
                        return Err(NativeBackupError::Changed);
                    }
                    let leaf = part.file_name().into_string().map_err(|_| invalid("unexpected restore file"))?;
                    file(format!("{name}/{leaf}"), &mut seen)?;
                }
                pin.verify()?;
            } else if kind.is_file() {
                file(name, &mut seen)?;
            } else {
                return Err(NativeBackupError::Changed);
            }
        }
        if !held_journal || folders.len() != self.directories.len() || seen.len() != self.files.len() {
            return Err(NativeBackupError::Changed);
        }
        self.root.verify()?;
        stage.verify()?;
        Ok(())
    }

    fn discard(self, stage: &crate::gallery::NativeRestoreStage, journal: &str) -> Result<()> {
        // Do not even begin cleanup if an unadmitted entry or different
        // owner is present. Reclaim only exact files, then empty pinned
        // directories. Never recursively walk an unknown subtree.
        self.verify(stage, journal)?;
        for (name, owner) in self.files {
            stage.verify()?;
            self.root.verify()?;
            if let Some((folder, _)) = name.rsplit_once('/') {
                self.directories.get(folder).ok_or(NativeBackupError::Changed)?.verify()?;
            }
            owner.remove()?;
        }
        for (_, directory) in self.directories {
            stage.verify()?;
            self.root.verify()?;
            directory.verify()?;
            fs::remove_dir(&directory.path)?;
        }
        stage.verify()?;
        Ok(())
    }
}

/// The Gallery alone reserves the exact fresh directory and its dedicated
/// held journal. The bool reports that exact failed extraction cleanup has
/// left only that journal to remove; unknown contents remain retained.
pub(crate) fn restore_into_new_gallery_folder(
    archive: &Path,
    stage: &crate::gallery::NativeRestoreStage,
    journal: &str,
    cancelled: &dyn Fn() -> bool,
    progress: &dyn Fn(f32),
) -> (Result<NativeBackupReceipt>, bool) {
    let mut inventory = match RestoreInventory::new(stage) {
        Ok(inventory) => inventory,
        Err(e) => return (Err(e), false),
    };
    let result = restore_gallery_files(archive, stage, &mut inventory, journal, cancelled, progress);
    let empty = if result.is_err() {
        match inventory.discard(stage, journal) {
            Ok(()) => true,
            Err(e) => {
                log::warn!("native backup stage cleanup withheld or incomplete: {e}");
                false
            }
        }
    } else {
        false
    };
    (result, empty)
}

fn restore_gallery_files(
    archive: &Path,
    stage: &crate::gallery::NativeRestoreStage,
    inventory: &mut RestoreInventory,
    journal: &str,
    cancelled: &dyn Fn() -> bool,
    progress: &dyn Fn(f32),
) -> Result<NativeBackupReceipt> {
    let root = stage.path();
    // The initial empty set plus actual owned held journal is admitted.
    inventory.verify(stage, journal)?;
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
        stage.verify()?;
        let data = entry_bytes(&zip, e)?;
        inventory.create(stage, &e.name, &data)?;
        wrote += 1;
        progress(wrote as f32 / manifest.files.len() as f32 * 0.75);
        stage.verify()?;
    }
    drop(zip);
    inventory.verify(stage, journal)?;
    let actual = plan(root, cancelled)?;
    verify_files(root, &actual, &manifest, cancelled)?;
    check_cancel(cancelled)?;
    inventory.verify(stage, journal)?;
    let thumbnail = verify_native_restore(root, &actual)?;
    // Staging the native reader must not modify the retained artwork files.
    verify_files(root, &actual, &manifest, cancelled)?;
    check_cancel(cancelled)?;
    inventory.verify(stage, journal)?;
    publish_restored_thumbnail(root, thumbnail, manifest.files.iter().find(|e| e.name == "thumbnail.png"))?;
    // The independently verified derived cover may have changed. The
    // original saved marker and stage must still be the same; no external
    // observer callback occurs before the actual Gallery publication.
    inventory.files.get("artwork.json").ok_or(NativeBackupError::Changed)?.verify()?;
    stage.verify()?;
    Ok(receipt(&manifest, &bytes))
}

// Explicit portable native backup v1 only. The ordinary package reader and
// legacy history salvage are not tightened by this archive-admission owner.
#[cfg(test)]
mod strict_archive_tests {
    use super::*;
    use crate::history_size_tests::{folder, text};
    use menrva_engine::zip::{ZipReader as LegacyZipReader, crc32};

    #[test]
    fn native_earlier_copy_initial_fingerprint_reuses_bounded_window_and_exact_manifest() {
        let root = folder("earlier-initial-fingerprint");
        fs::create_dir_all(&root).unwrap();
        let large =
            (0..(4 * 1024 * 1024 + 37usize)).map(|i| (i.rotate_left(3) ^ i.wrapping_mul(29)) as u8).collect::<Vec<_>>();
        let small = vec![79; 129];
        let cases = [
            ("history/a.bin", large.as_slice()),
            ("history/b.bin", small.as_slice()),
            ("history/c.bin", &[][..]),
            ("history/d.bin", large.as_slice()),
        ];
        let mut window = Vec::new();
        let mut allocation = None;
        let mut original = Vec::new();
        let mut streamed = Vec::new();
        for (i, (name, bytes)) in cases.into_iter().enumerate() {
            let path = root.join(format!("fixture-{i}"));
            fs::write(&path, bytes).unwrap();
            let baseline = read_exact_file(&path, MAX_ENTRY).unwrap();
            original.push(Entry { name: name.into(), size: baseline.len() as u64, sha256: digest(&baseline) });
            let mut visits = 0usize;
            let mut total = 0usize;
            let mut largest = 0usize;
            let got = capture_entry_fingerprint(&path, name, &|| false, &mut window, |w, n| {
                visits += 1;
                total += n;
                largest = largest.max(w);
            })
            .unwrap();
            assert_eq!(got, *original.last().unwrap());
            assert_eq!(
                (visits, total, largest),
                (bytes.len().div_ceil(VERIFY_FILE_WINDOW), bytes.len(), bytes.len().min(VERIFY_FILE_WINDOW))
            );
            assert_eq!(window.len(), bytes.len().min(VERIFY_FILE_WINDOW));
            assert!(window.capacity() >= VERIFY_FILE_WINDOW);
            let current = (window.as_ptr(), window.capacity());
            if let Some(prior) = allocation {
                assert_eq!(prior, current, "every member reuses the same bounded allocation");
            } else {
                allocation = Some(current);
            }
            assert_eq!(fs::read(&path).unwrap(), bytes);
            streamed.push(got);
        }
        let canonical = |files| {
            serde_json::to_vec(&Manifest {
                format: FORMAT_TAG.into(),
                version: BACKUP_VERSION,
                time_lapse_included: false,
                previous_versions_included: false,
                files,
            })
            .unwrap()
        };
        assert_eq!(canonical(streamed), canonical(original));

        let source = root.join("fixture-0");
        let reads = std::cell::Cell::new(0);
        let stopped = capture_entry_fingerprint(&source, "history/a.bin", &|| reads.get() >= 2, &mut window, |_, _| {
            reads.set(reads.get() + 1)
        });
        assert!(matches!(stopped, Err(NativeBackupError::Cancelled)));
        assert_eq!(reads.get(), 2);
        let mut appended = false;
        let grown = capture_entry_fingerprint(&source, "history/a.bin", &|| false, &mut window, |_, _| {
            if !appended {
                fs::OpenOptions::new().append(true).open(&source).unwrap().write_all(&[19]).unwrap();
                appended = true;
            }
        });
        assert!(matches!(grown, Err(NativeBackupError::Changed)));
        let mut extra = large.clone();
        extra.push(19);
        assert_eq!(fs::read(&source).unwrap(), extra);
        fs::write(&source, &large).unwrap();
        assert_eq!(
            capture_entry_fingerprint(&source, "history/a.bin", &|| false, &mut window, |_, _| {}).unwrap().sha256,
            digest(&large)
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn native_earlier_copy_initial_fingerprint_refuses_same_bytes_at_replaced_name() {
        let root = folder("earlier-initial-owner");
        fs::create_dir_all(&root).unwrap();
        let source = root.join("named");
        let held = root.join("held");
        let bytes = vec![115; VERIFY_FILE_WINDOW * 2 + 19];
        fs::write(&source, &bytes).unwrap();
        let stamp = fs::metadata(&source).unwrap().modified().unwrap();
        let mut window = Vec::new();
        let mut changed = false;
        let mut read = 0;
        let got = capture_entry_fingerprint(&source, "history/owner", &|| false, &mut window, |_, n| {
            read += n;
            if !changed {
                fs::rename(&source, &held).unwrap();
                fs::write(&source, &bytes).unwrap();
                fs::File::options().write(true).open(&source).unwrap().set_modified(stamp).unwrap();
                changed = true;
            }
        });
        assert!(changed);
        assert_eq!(read, bytes.len());
        assert!(matches!(got, Err(NativeBackupError::Changed)));
        assert_eq!(fs::read(&held).unwrap(), bytes);
        assert_eq!(fs::read(&source).unwrap(), bytes);
        assert_eq!(
            capture_entry_fingerprint(&source, "history/owner", &|| false, &mut window, |_, _| {}).unwrap().sha256,
            digest(&bytes)
        );
        fs::remove_dir_all(root).unwrap();
    }

    // Exact predecessor of the first digest-only manifest capture, used
    // solely by the comparator and explicitly requested benchmark below.
    fn full_buffer_initial_entries(previous: &Path, dir: &Path, names: &[String]) -> (Vec<Entry>, usize) {
        let mut entries = Vec::with_capacity(names.len());
        let mut peak = 0;
        for name in names {
            let root = version_file_root(previous, dir, name);
            let bytes = read_exact_file(&required(root, name).unwrap(), MAX_ENTRY).unwrap();
            peak = peak.max(bytes.capacity());
            entries.push(Entry { name: name.clone(), size: bytes.len() as u64, sha256: digest(&bytes) });
        }
        (entries, peak)
    }

    fn full_buffer_earlier_offer(dir: &Path) -> EarlierCopyOffer {
        let (previous, note, kept_ms) = earlier_note(dir).unwrap();
        let source = plan_from(&previous, dir, &|| false).unwrap();
        let (files, _) = full_buffer_initial_entries(&previous, dir, &source.names);
        let manifest = Manifest {
            format: FORMAT_TAG.into(),
            version: BACKUP_VERSION,
            time_lapse_included: false,
            previous_versions_included: false,
            files,
        };
        let canonical = serde_json::to_vec(&manifest).unwrap();
        let path = dir.to_str().unwrap();
        let mut hash = Sha256::new();
        hash.update(b"procraft earlier copy/1\0");
        hash.update((path.len() as u64).to_le_bytes());
        hash.update(path.as_bytes());
        hash.update((note.len() as u64).to_le_bytes());
        hash.update(&note);
        hash.update(&canonical);
        EarlierCopyOffer {
            kept_ms,
            identity: hash.finalize().iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().concat(),
            files: manifest.files.len() as u32,
            bytes: manifest.files.iter().map(|e| e.size).sum(),
        }
    }

    #[test]
    fn described_earlier_copy_preserves_strict_note_admission_and_legacy_date_boundary() {
        let dir = std::env::temp_dir().join(format!("menrva-earlier-note-{}", crate::gallery::fresh_name()));
        let previous = dir.join(crate::previous::FOLDER);
        fs::create_dir_all(&previous).unwrap();
        let note = previous.join("kept.txt");
        // A malformed or missing date leaves in-place Restore's optional explanation, but
        // must not change the existing strictly admitted earlier-copy offer contract.
        for invalid in [
            b"".as_slice(),
            b"0\nas it was opened\n",
            b"bad\nbefore Flatten\n",
            b"-1\nbefore Flatten\n",
            b"253402300800000\nas it was opened\n",
            b"1\n\xff\n",
        ] {
            fs::write(&note, invalid).unwrap();
            assert!(earlier_note(&dir).is_err(), "strict earlier copy didn't admit an invalid note");
        }
        fs::remove_file(&note).unwrap();
        assert!(earlier_note(&dir).is_err());

        // A structurally valid recorded time can be in the future on the present clock.
        // Preserve the old exact offer admission/range and bytes, withhold a false age.
        let text = format!("{}\nbefore Flatten\n", crate::previous::MAX_KEPT_MS);
        fs::write(&note, text.as_bytes()).unwrap();
        let (_, raw, at) = earlier_note(&dir).unwrap();
        assert_eq!(raw, text.as_bytes());
        assert_eq!(at, crate::previous::MAX_KEPT_MS);
        let info = crate::previous::kept_note_info(&raw);
        assert_eq!(info.kept_ms, Some(at));
        assert_eq!(info.cause, crate::PreviousVersionCause::BeforeFlatten);
        assert_eq!(info.age_at(Some(at - 1)), None);
        assert_eq!(info.age_at(Some(at)), Some(0));
        fs::remove_dir_all(dir).unwrap();
    }

    // Isolated, ignored actual-data comparison. Use an explicit unchanged
    // closed local copy of an earlier-version directory, no writes/copy/
    // publication. Times are measured only when this binary runs.
    #[test]
    #[ignore = "set MENRVA_EARLIER_COPY_SOURCE to a closed saved project copy; optimized test binary"]
    fn native_earlier_copy_initial_fingerprint_benchmark() {
        use std::{hint::black_box, time::Instant};
        let dir =
            PathBuf::from(std::env::var("MENRVA_EARLIER_COPY_SOURCE").expect("closed local earlier-copy source path"));
        let (previous, _, _) = earlier_note(&dir).unwrap();
        let plan = plan_from(&previous, &dir, &|| false).unwrap();
        let (want, _) = full_buffer_initial_entries(&previous, &dir, &plan.names);
        let old = || {
            let start = Instant::now();
            let (actual, peak) = full_buffer_initial_entries(&previous, &dir, &plan.names);
            let time = start.elapsed();
            assert_eq!(black_box(actual), want);
            (time, peak)
        };
        let new = || {
            let start = Instant::now();
            let mut window = Vec::new();
            let actual = plan
                .names
                .iter()
                .map(|name| {
                    let root = version_file_root(&previous, &dir, name);
                    capture_entry_fingerprint(&required(root, name).unwrap(), name, &|| false, &mut window, |_, _| {})
                        .unwrap()
                })
                .collect::<Vec<_>>();
            let time = start.elapsed();
            let peak = window.capacity();
            assert_eq!(black_box(actual), want);
            (time, peak)
        };
        let (mut former, mut current) = (Vec::new(), Vec::new());
        let (mut old_peak, mut new_peak) = (0, 0);
        for i in 0..7 {
            let (a, b) = if i % 2 == 0 {
                (old(), new())
            } else {
                let b = new();
                (old(), b)
            };
            former.push(a.0);
            current.push(b.0);
            old_peak = old_peak.max(a.1);
            new_peak = new_peak.max(b.1);
        }
        former.sort();
        current.sort();
        let total = want.iter().map(|e| e.size).sum::<u64>();
        eprintln!(
            "{} exact initial entries / {total} B; full-buffer median {:?}, bounded median {:?}; largest source scratch capacity {old_peak} -> {new_peak} bytes",
            want.len(),
            former[3],
            current[3]
        );
    }

    #[test]
    fn native_backup_part_exact_cleanup_and_no_clobber_preserve_unowned_names() {
        use std::ffi::OsStr;
        let root = folder("native-backup-part-custody");
        fs::create_dir_all(&root).unwrap();
        let data = b"the completed, exact native backup bytes";
        let foreign_part = root.join("foreign.part");
        fs::write(&foreign_part, b"prior .part sentinel").unwrap();
        let parent = PartParent::open(&root).unwrap();
        assert!(matches!(parent.create_exclusive(OsStr::new("foreign.part")),
            Err(NativeBackupError::Io(e)) if e.kind()==std::io::ErrorKind::AlreadyExists));
        assert_eq!(fs::read(&foreign_part).unwrap(), b"prior .part sentinel");
        drop(parent);
        let (part, mut writer) = create_part(&root).unwrap();
        let partial = part.path();
        writer.write_all(b"unfinished").unwrap();
        drop(writer);
        drop(part);
        assert!(!partial.exists(), "only the partial file that was created by this operation is reclaimed");
        assert_eq!(fs::read(&foreign_part).unwrap(), b"prior .part sentinel");
        let (part, mut writer) = create_part(&root).unwrap();
        writer.write_all(data).unwrap();
        writer.sync_all().unwrap();
        drop(writer);
        let stage = part.path();
        let seal = part.seal().unwrap();
        let taken = root.join("taken.pcbak");
        fs::write(&taken, b"foreign final sentinel").unwrap();
        assert!(matches!(part.publish_new(OsStr::new("taken.pcbak"), &seal), Err(NativeBackupError::Exists)));
        assert_eq!(fs::read(&taken).unwrap(), b"foreign final sentinel");
        part.publish_new(OsStr::new("new.pcbak"), &seal).unwrap();
        assert_eq!(fs::read(root.join("new.pcbak")).unwrap(), data);
        drop(part);
        assert!(!stage.exists());
        assert_eq!(fs::read(root.join("new.pcbak")).unwrap(), data);

        let (part, mut writer) = create_part(&root).unwrap();
        writer.write_all(data).unwrap();
        writer.sync_all().unwrap();
        drop(writer);
        let stage = part.path();
        let seal = part.seal().unwrap();
        let held = root.join("held-original.part");
        fs::rename(&stage, &held).unwrap();
        fs::write(&stage, b"foreign stage sentinel").unwrap();
        assert!(part.verified_file(&seal).is_err());
        assert!(part.publish_new(OsStr::new("must-not-publish.pcbak"), &seal).is_err());
        drop(part);
        assert!(!root.join("must-not-publish.pcbak").exists());
        assert_eq!(fs::read(&stage).unwrap(), b"foreign stage sentinel");
        assert_eq!(fs::read(&held).unwrap(), data);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn native_backup_part_linux_exact_fd_link_survives_source_name_race_and_proc_fallback() {
        use std::ffi::OsStr;
        let root = folder("native-backup-part-fd-link");
        fs::create_dir_all(&root).unwrap();
        let (part, mut writer) = create_part(&root).unwrap();
        let data = b"exact verified file description";
        writer.write_all(data).unwrap();
        writer.sync_all().unwrap();
        drop(writer);
        let seal = part.seal().unwrap();
        let stage = part.path();
        assert!(part.verified_file(&seal).is_ok());
        // Deliberate mutation precisely after the production preflight.
        // Exercise the private Linux publication primitive directly to
        // show it cannot resolve the now-foreign staging pathname.
        let held = root.join("prior.part");
        fs::rename(&stage, &held).unwrap();
        fs::write(&stage, b"foreign stage").unwrap();
        part.link_opened(OsStr::new("fd.pcbak")).unwrap();
        part.link_opened_proc(OsStr::new("proc.pcbak")).unwrap();
        for name in ["fd.pcbak", "proc.pcbak"] {
            let path = root.join(name);
            assert_eq!(fs::read(&path).unwrap(), data);
            assert!(same_regular_handle(&part.file, &fs::File::open(path).unwrap()).unwrap());
        }
        assert!(part.publish_new(OsStr::new("operation-refuses.pcbak"), &seal).is_err());
        drop(part);
        assert!(!root.join("operation-refuses.pcbak").exists());
        assert_eq!(fs::read(&held).unwrap(), data);
        assert_eq!(fs::read(&stage).unwrap(), b"foreign stage");
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn native_backup_part_pinned_parent_replacement_leaves_foreign_directory_and_cleans_own_link() {
        use std::ffi::OsStr;
        let root = folder("native-backup-part-parent");
        fs::create_dir_all(&root).unwrap();
        let parent = root.join("selected-parent");
        fs::create_dir(&parent).unwrap();
        let (part, mut writer) = create_part(&parent).unwrap();
        writer.write_all(b"ours").unwrap();
        writer.sync_all().unwrap();
        drop(writer);
        let seal = part.seal().unwrap();
        let leaf = part.leaf.clone();
        let moved = root.join("moved-parent");
        fs::rename(&parent, &moved).unwrap();
        fs::create_dir(&parent).unwrap();
        fs::write(parent.join(&leaf), b"foreign directory sentinel").unwrap();
        assert!(part.publish_new(OsStr::new("backup.pcbak"), &seal).is_err());
        drop(part);
        assert!(!moved.join(&leaf).exists(), "our exact opened-relative link should be reclaimed");
        assert_eq!(fs::read(parent.join(&leaf)).unwrap(), b"foreign directory sentinel");
        assert!(!moved.join("backup.pcbak").exists() && !parent.join("backup.pcbak").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_backup_private_cover_repair_requires_the_admitted_manifest_entry() {
        let root = folder("native-backup-private-cover-custody");
        fs::create_dir_all(&root).unwrap();
        let cover = root.join("thumbnail.png");
        let old = super::super::png_of(2, 2, &[255, 0, 0, 255].repeat(4)).unwrap();
        let foreign = super::super::png_of(2, 2, &[0, 0, 255, 255].repeat(4)).unwrap();
        let filtered = super::super::png_of(2, 2, &[59, 153, 73, 255].repeat(4)).unwrap();
        let entry = Entry { name: "thumbnail.png".into(), size: old.len() as u64, sha256: digest(&old) };
        fs::write(&cover, &foreign).unwrap();
        assert!(publish_restored_thumbnail(&root, RestoredThumbnail::Private(None), Some(&entry)).is_err());
        assert!(
            publish_restored_thumbnail(&root, RestoredThumbnail::Private(Some(filtered.clone())), Some(&entry))
                .is_err()
        );
        assert_eq!(fs::read(&cover).unwrap(), foreign);
        fs::write(&cover, &old).unwrap();
        publish_restored_thumbnail(&root, RestoredThumbnail::Private(Some(filtered.clone())), Some(&entry)).unwrap();
        assert_eq!(fs::read(&cover).unwrap(), filtered);
        let accepted = Entry { name: "thumbnail.png".into(), size: filtered.len() as u64, sha256: digest(&filtered) };
        publish_restored_thumbnail(&root, RestoredThumbnail::Private(None), Some(&accepted)).unwrap();
        assert!(!cover.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_backup_publication_after_last_progress_refuses_foreign_stage_and_final_name() {
        use crate::history_size_tests::{gpu, new_canvas};
        let gpu = gpu().expect("actual native GPU required for backup part custody");
        let root = folder("native-backup-part-final-progress");
        fs::create_dir_all(&root).unwrap();
        let source = root.join("original");
        let target = root.join("backup.pcbak");
        let s = new_canvas(&gpu, 12, 10);
        let id = s
            .insert_image(crate::ThumbnailImage { width: 12, height: 10, rgba: [39, 77, 155, 255].repeat(120) }, false)
            .unwrap();
        assert!(s.save_if_idle(text(&source)).unwrap());
        drop(s);
        let layer = source.join(format!("layers/{id}.png"));
        let original = fs::read(&layer).unwrap();
        let document = fs::read(source.join("artwork.json")).unwrap();
        let held = root.join("held-verified.pcbak");
        let replaced = std::cell::RefCell::new(None);
        let result = export_saved_native_backup(&source, &target, &|| false, &|p| {
            if (0.94..1.0).contains(&p) && replaced.borrow().is_none() {
                // Each earlier progress callback is before the independent
                // ZIP read. This is the last one, after actual file checks.
                let stage = fs::read_dir(&root)
                    .unwrap()
                    .map(|e| e.unwrap().path())
                    .find(|p| {
                        p.file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with(".procraft-native-backup-") && n.ends_with(".part"))
                    })
                    .unwrap();
                fs::rename(&stage, &held).unwrap();
                fs::write(&stage, b"foreign stage sentinel").unwrap();
                *replaced.borrow_mut() = Some(stage);
            }
        });
        let stage = replaced.into_inner().expect("actual final progress reached");
        assert!(result.is_err());
        assert!(!target.exists());
        assert_eq!(fs::read(&stage).unwrap(), b"foreign stage sentinel");
        assert!(all_entries(&held).is_ok(), "the actual separately held verified archive survives");
        assert_eq!(fs::read(&layer).unwrap(), original);
        assert_eq!(fs::read(source.join("artwork.json")).unwrap(), document);
        let receipt = export_saved_native_backup(&source, &target, &|| false, &|_| {}).unwrap();
        assert_eq!(all_entries(&target).unwrap(), receipt);
        assert_eq!(fs::read(&stage).unwrap(), b"foreign stage sentinel");
        let final_taken = root.join("newly-taken.pcbak");
        let result = export_saved_native_backup(&source, &final_taken, &|| false, &|p| {
            if (0.94..1.0).contains(&p) {
                fs::write(&final_taken, b"foreign final sentinel").unwrap();
            }
        });
        assert!(matches!(result, Err(NativeBackupError::Exists)));
        assert_eq!(fs::read(&final_taken).unwrap(), b"foreign final sentinel");
        assert_eq!(fs::read(&layer).unwrap(), original);
        assert_eq!(fs::read(source.join("artwork.json")).unwrap(), document);
        assert_eq!(gpu.errors(), 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_backup_named_read_exact_bounds_readonly_and_changed_opened_bytes() {
        let root = folder("native-backup-named-bytes");
        fs::create_dir_all(&root).unwrap();
        let selected = root.join("source.bin");
        for bytes in [vec![], vec![1], (0..8193).map(|i| (i * 17) as u8).collect::<Vec<_>>()] {
            fs::write(&selected, &bytes).unwrap();
            let size = bytes.len() as u64;
            assert_eq!(read_exact_file(&selected, size).unwrap(), bytes);
            if size > 0 {
                assert!(matches!(read_exact_file(&selected, size - 1), Err(NativeBackupError::Limit)));
            }
            let permissions = fs::metadata(&selected).unwrap().permissions();
            let mut readonly = permissions.clone();
            readonly.set_readonly(true);
            fs::set_permissions(&selected, readonly).unwrap();
            let read = read_exact_file(&selected, size);
            fs::set_permissions(&selected, permissions).unwrap();
            assert_eq!(read.unwrap(), bytes);
        }
        let original = vec![37; 8193];
        fs::write(&selected, &original).unwrap();
        let initial = fs::symlink_metadata(&selected).unwrap();
        let admitted = OpenedSavedFile::open(&selected, &initial, MAX_ENTRY).unwrap();
        fs::OpenOptions::new().write(true).open(&selected).unwrap().set_len(7).unwrap();
        assert!(matches!(read_opened_exact_file(admitted, MAX_ENTRY), Err(NativeBackupError::Changed)));
        assert_eq!(fs::read(&selected).unwrap(), original[..7]);
        fs::write(&selected, &original).unwrap();
        let initial = fs::symlink_metadata(&selected).unwrap();
        let admitted = OpenedSavedFile::open(&selected, &initial, MAX_ENTRY).unwrap();
        fs::OpenOptions::new().append(true).open(&selected).unwrap().write_all(&[99]).unwrap();
        assert!(matches!(read_opened_exact_file(admitted, MAX_ENTRY), Err(NativeBackupError::Changed)));
        let mut grown = original.clone();
        grown.push(99);
        assert_eq!(fs::read(&selected).unwrap(), grown);
        fs::write(&selected, &original).unwrap();
        assert_eq!(read_exact_file(&selected, MAX_ENTRY).unwrap(), original);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn native_backup_named_read_stable_hardlink_but_not_substituted_regular_or_symlink() {
        use std::os::unix::fs::symlink;
        let root = folder("native-backup-named-identity");
        fs::create_dir_all(&root).unwrap();
        let selected = root.join("selected.bin");
        let retained = root.join("retained.bin");
        let original = vec![13; 4097];
        let foreign = vec![96; 4097];
        fs::write(&selected, &original).unwrap();
        let hard = root.join("hard.bin");
        fs::hard_link(&selected, &hard).unwrap();
        assert_eq!(read_exact_file(&selected, MAX_ENTRY).unwrap(), original);
        assert_eq!(read_exact_file(&hard, MAX_ENTRY).unwrap(), original);
        let initial = fs::symlink_metadata(&selected).unwrap();
        let stamp = initial.modified().unwrap();
        fs::rename(&selected, &retained).unwrap();
        fs::write(&selected, &foreign).unwrap();
        fs::File::options().write(true).open(&selected).unwrap().set_modified(stamp).unwrap();
        assert_eq!(fs::symlink_metadata(&selected).unwrap().modified().unwrap(), stamp);
        assert_eq!(fs::symlink_metadata(&selected).unwrap().len(), initial.len());
        assert!(matches!(read_admitted_exact_file(&selected, &initial, MAX_ENTRY), Err(NativeBackupError::Changed)));
        assert_eq!(fs::read(&retained).unwrap(), original);
        assert_eq!(fs::read(&selected).unwrap(), foreign);
        let initial = fs::symlink_metadata(&selected).unwrap();
        let admitted = OpenedSavedFile::open(&selected, &initial, MAX_ENTRY).unwrap();
        let foreign_saved = root.join("foreign.bin");
        fs::rename(&selected, &foreign_saved).unwrap();
        fs::write(&selected, &foreign).unwrap();
        fs::File::options().write(true).open(&selected).unwrap().set_modified(stamp).unwrap();
        // Same bytes, same length and mtime: the originally opened owner
        // is no longer at its selected name, even though its hash would match.
        assert!(matches!(read_opened_exact_file(admitted, MAX_ENTRY), Err(NativeBackupError::Changed)));
        assert_eq!(fs::read(&foreign_saved).unwrap(), foreign);
        assert_eq!(fs::read(&selected).unwrap(), foreign);
        let initial = fs::symlink_metadata(&selected).unwrap();
        fs::remove_file(&selected).unwrap();
        symlink(&foreign_saved, &selected).unwrap();
        assert!(read_exact_file(&selected, MAX_ENTRY).is_err());
        assert!(read_admitted_exact_file(&selected, &initial, MAX_ENTRY).is_err());
        fs::remove_file(&selected).unwrap();
        fs::rename(&retained, &selected).unwrap();
        assert_eq!(read_exact_file(&selected, MAX_ENTRY).unwrap(), original);
        assert_eq!(read_exact_file(&hard, MAX_ENTRY).unwrap(), original);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn native_backup_named_read_windows_rechecks_actual_open_handle() {
        let root = folder("native-backup-named-win-handle");
        fs::create_dir_all(&root).unwrap();
        let selected = root.join("selected.bin");
        let kept = root.join("kept.bin");
        let bytes = vec![42; 4097];
        fs::write(&selected, &bytes).unwrap();
        let initial = fs::symlink_metadata(&selected).unwrap();
        let admitted = OpenedSavedFile::open(&selected, &initial, MAX_ENTRY).unwrap();
        fs::rename(&selected, &kept).unwrap();
        fs::write(&selected, &bytes).unwrap();
        fs::File::options().write(true).open(&selected).unwrap().set_modified(initial.modified().unwrap()).unwrap();
        // Even an identical byte payload cannot authorize a different
        // opened-file receipt at the pathname.
        assert!(matches!(read_opened_exact_file(admitted, MAX_ENTRY), Err(NativeBackupError::Changed)));
        assert_eq!(fs::read(&kept).unwrap(), bytes);
        assert_eq!(read_exact_file(&selected, MAX_ENTRY).unwrap(), bytes);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn native_backup_named_read_substituted_writerless_fifo_refuses_without_blocking() {
        use rustix::fs::{CWD, Mode, OFlags, mkfifoat, open};
        use std::time::Duration;
        let root = folder("native-backup-named-fifo");
        fs::create_dir_all(&root).unwrap();
        let selected = root.join("selected.bin");
        let kept = root.join("kept.bin");
        let bytes = vec![55; 8193];
        fs::write(&selected, &bytes).unwrap();
        let initial = fs::symlink_metadata(&selected).unwrap();
        fs::rename(&selected, &kept).unwrap();
        mkfifoat(CWD, &selected, Mode::RUSR | Mode::WUSR).unwrap();
        assert!(read_exact_file(&selected, MAX_ENTRY).is_err());
        let worker_path = selected.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let _ = tx.send(read_admitted_exact_file(&worker_path, &initial, MAX_ENTRY));
        });
        let refused = rx.recv_timeout(Duration::from_secs(5));
        if refused.is_err() {
            // Release a broken legacy blocking open in this isolated test
            // rather than leave its worker waiting for a synthetic FIFO.
            let mut rescue = fs::File::from(
                open(&selected, OFlags::RDWR | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty()).unwrap(),
            );
            let _ = rescue.write_all(&[0]);
            std::thread::sleep(Duration::from_millis(50));
            drop(rescue);
            if rx.recv_timeout(Duration::from_secs(5)).is_ok() {
                worker.join().unwrap();
            }
            panic!("native backup named read blocked on substituted FIFO");
        }
        assert!(refused.unwrap().is_err());
        worker.join().unwrap();
        assert_eq!(fs::read(&kept).unwrap(), bytes);
        fs::remove_file(&selected).unwrap();
        fs::rename(&kept, &selected).unwrap();
        assert_eq!(read_exact_file(&selected, MAX_ENTRY).unwrap(), bytes);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn native_backup_streamed_source_refuses_same_byte_replacement_during_independent_verification() {
        let root = folder("native-backup-streamed-named-owner");
        fs::create_dir_all(&root).unwrap();
        let source = root.join("source.bin");
        let kept = root.join("prior.bin");
        let bytes = vec![81; VERIFY_FILE_WINDOW * 3 + 31];
        fs::write(&source, &bytes).unwrap();
        let stamp = fs::metadata(&source).unwrap().modified().unwrap();
        let entry = Entry { name: "artwork.json".into(), size: bytes.len() as u64, sha256: digest(&bytes) };
        let mut changed = false;
        let mut observed = 0;
        let result = verify_source_entry(&source, &entry, &|| false, |_, n| {
            observed += n;
            if !changed {
                fs::rename(&source, &kept).unwrap();
                fs::write(&source, &bytes).unwrap();
                fs::File::options().write(true).open(&source).unwrap().set_modified(stamp).unwrap();
                changed = true;
            }
        });
        assert!(changed);
        assert_eq!(observed, bytes.len());
        assert!(matches!(result, Err(NativeBackupError::Changed)));
        assert_eq!(fs::read(&source).unwrap(), bytes);
        assert_eq!(fs::read(&kept).unwrap(), bytes);
        // A new deliberate verification of the current stable name works.
        verify_source_entry(&source, &entry, &|| false, |_, _| {}).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn native_backup_export_refuses_substituted_saved_layer_without_publication_and_retries() {
        use crate::history_size_tests::{gpu, new_canvas};
        use rustix::fs::{CWD, Mode, mkfifoat};
        let gpu = gpu().expect("native GPU required for saved-layer source custody");
        let root = folder("native-backup-layer-refusal");
        fs::create_dir_all(&root).unwrap();
        let source = root.join("original");
        let target = root.join("backup.pcbak");
        let s = new_canvas(&gpu, 12, 10);
        let id = s
            .insert_image(crate::ThumbnailImage { width: 12, height: 10, rgba: [73, 117, 181, 255].repeat(120) }, false)
            .unwrap();
        assert!(s.save_if_idle(text(&source)).unwrap());
        drop(s);
        let layer = source.join(format!("layers/{id}.png"));
        let kept = root.join("kept.png");
        let original = fs::read(&layer).unwrap();
        let document = fs::read(source.join("artwork.json")).unwrap();
        let changed = std::cell::Cell::new(false);
        let result = export_saved_native_backup(&source, &target, &|| false, &|_| {
            if !changed.replace(true) {
                fs::rename(&layer, &kept).unwrap();
                mkfifoat(CWD, &layer, Mode::RUSR | Mode::WUSR).unwrap();
            }
        });
        assert!(changed.get());
        assert!(result.is_err());
        assert!(!target.exists());
        assert_eq!(fs::read(&kept).unwrap(), original);
        assert_eq!(fs::read(source.join("artwork.json")).unwrap(), document);
        fs::remove_file(&layer).unwrap();
        fs::rename(&kept, &layer).unwrap();
        let exported = export_saved_native_backup(&source, &target, &|| false, &|_| {}).unwrap();
        assert_eq!(all_entries(&target).unwrap(), exported);
        assert_eq!(fs::read(&layer).unwrap(), original);
        assert_eq!(fs::read(source.join("artwork.json")).unwrap(), document);
        assert_eq!(gpu.errors(), 0);
        fs::remove_dir_all(root).unwrap();
    }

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
            verify_archive_entry(&zip, e, &|| false)?;
        }
        Ok(receipt(&manifest, &bytes))
    }
    #[test]
    fn native_backup_streamed_source_and_archive_receipts_keep_exact_bytes_and_cancellation() {
        let root = folder("backup-streamed-digest");
        fs::create_dir_all(&root).unwrap();
        let original =
            (0..(4 * 1024 * 1024 + 37usize)).map(|i| (i.wrapping_mul(61) ^ i.rotate_left(3)) as u8).collect::<Vec<_>>();
        let source = root.join("source.bin");
        fs::write(&source, &original).unwrap();
        let entry = Entry { name: "artwork.json".into(), size: original.len() as u64, sha256: digest(&original) };
        // The old exact one-shot receipt and the new independent bounded
        // source pass must agree over the actual saved bytes.
        let baseline = read_exact_file(&source, MAX_ENTRY).unwrap();
        assert_eq!(digest(&baseline), entry.sha256);
        let baseline_len = baseline.len();
        drop(baseline);
        let mut max_window = 0usize;
        let mut read = 0usize;
        let mut reads = 0usize;
        verify_source_entry(&source, &entry, &|| false, |window, n| {
            max_window = max_window.max(window);
            read += n;
            reads += 1;
        })
        .unwrap();
        assert_eq!(
            (read, max_window, reads),
            (baseline_len, VERIFY_FILE_WINDOW, baseline_len.div_ceil(VERIFY_FILE_WINDOW))
        );
        let count = std::cell::Cell::new(0);
        let failed = verify_source_entry(&source, &entry, &|| count.get() >= 2, |_, _| count.set(count.get() + 1));
        assert!(matches!(failed, Err(NativeBackupError::Cancelled)));
        assert_eq!(count.get(), 2);
        // Add one byte during an admitted read. The independent SHA
        // still covers the expected prefix, but it is not the whole file.
        let mut appended = false;
        let grown = verify_source_entry(&source, &entry, &|| false, |_, _| {
            if !appended {
                let mut f = fs::OpenOptions::new().append(true).open(&source).unwrap();
                std::io::Write::write_all(&mut f, &[0]).unwrap();
                appended = true;
            }
        });
        assert!(matches!(grown, Err(NativeBackupError::Changed)));
        assert_eq!(fs::metadata(&source).unwrap().len(), entry.size + 1);
        fs::write(&source, &original).unwrap();
        let stamp = fs::metadata(&source).unwrap().modified().unwrap();
        let mut foreign = original.clone();
        foreign[VERIFY_FILE_WINDOW + 1] ^= 1;
        fs::write(&source, &foreign).unwrap();
        fs::File::options().write(true).open(&source).unwrap().set_modified(stamp).unwrap();
        assert_eq!(fs::metadata(&source).unwrap().modified().unwrap(), stamp);
        assert!(matches!(verify_source_entry(&source, &entry, &|| false, |_, _| {}), Err(NativeBackupError::Changed)));
        assert_eq!(fs::read(&source).unwrap(), foreign);
        fs::write(&source, &original).unwrap();
        #[cfg(unix)]
        {
            let link = root.join("link");
            std::os::unix::fs::symlink(&source, &link).unwrap();
            assert!(verify_source_entry(&link, &entry, &|| false, |_, _| {}).is_err());
            fs::remove_file(&link).unwrap();
        }
        assert_eq!(fs::read(&source).unwrap(), original);

        // Build an actual stored native-v1 archive. Structural admission
        // and its exact CRC/SHA source verification use the real file.
        let manifest = Manifest {
            format: FORMAT_TAG.into(),
            version: BACKUP_VERSION,
            time_lapse_included: false,
            previous_versions_included: false,
            files: vec![entry.clone()],
        };
        let metadata = serde_json::to_vec(&manifest).unwrap();
        let mut writer = ZipWriter::new();
        writer.add_aligned("artwork.json", &original, 1);
        writer.add_aligned(MANIFEST, &metadata, 1);
        let archive = writer.finish();
        let path = root.join("fixture.pcbak");
        fs::write(&path, &archive).unwrap();
        let (zip, m, bytes) = read_archive(&path).unwrap();
        assert_eq!(m, manifest);
        assert_eq!(entry_bytes(&zip, &entry).unwrap(), original);
        verify_archive_entry(&zip, &entry, &|| false).unwrap();
        let wrong = Entry { sha256: digest(&foreign), ..entry.clone() };
        assert!(verify_archive_entry(&zip, &wrong, &|| false).is_err(), "CRC alone is not the SHA receipt");
        let checks = std::cell::Cell::new(0);
        let stopped = verify_archive_entry(&zip, &entry, &|| {
            let n = checks.get();
            checks.set(n + 1);
            n >= 2
        });
        assert!(matches!(stopped, Err(NativeBackupError::Cancelled)));
        drop(zip);
        assert_eq!(all_entries(&path).unwrap(), receipt(&m, &bytes));
        assert_eq!(fs::read(&path).unwrap(), archive);
        eprintln!(
            "saved member {} B: baseline whole buffer, streamed source buffer {} B, {} chunks",
            baseline_len, max_window, reads
        );
        fs::remove_dir_all(root).unwrap();
    }

    /// Run on an explicit actual backup (and optionally its unchanged
    /// saved source) in separate release test processes. No fixture
    /// writes or artwork publication here. Same archive/source bytes,
    /// original vs bounded digest-only passes and comparable receipts.
    #[test]
    #[ignore = "explicit native backup verification performance comparison"]
    fn native_backup_streamed_verification_benchmark() {
        let path = PathBuf::from(std::env::var_os("MENRVA_BACKUP_BENCH_FIXTURE").expect("explicit backup fixture"));
        let baseline = std::env::var("MENRVA_BACKUP_BENCH_MODE").is_ok_and(|v| v == "full");
        let source = std::env::var_os("MENRVA_BACKUP_BENCH_SOURCE").map(PathBuf::from);
        let (zip, m, metadata) = read_archive(&path).unwrap();
        let want = receipt(&m, &metadata);
        let verify = || {
            for e in &m.files {
                if baseline {
                    let _ = entry_bytes(&zip, e).unwrap();
                } else {
                    verify_archive_entry(&zip, e, &|| false).unwrap();
                }
                if let Some(root) = &source {
                    let p = required(root, &e.name).unwrap();
                    if baseline {
                        let data = read_exact_file(&p, MAX_ENTRY).unwrap();
                        assert_eq!(data.len() as u64, e.size);
                        assert_eq!(digest(&data), e.sha256);
                    } else {
                        verify_source_entry(&p, e, &|| false, |_, _| {}).unwrap();
                    }
                }
            }
            receipt(&m, &metadata)
        };
        assert_eq!(verify(), want);
        let mut elapsed = Vec::new();
        for _ in 0..7 {
            let started = std::time::Instant::now();
            assert_eq!(verify(), want);
            elapsed.push(started.elapsed());
        }
        elapsed.sort_unstable();
        let largest = m.files.iter().map(|e| e.size).max().unwrap_or(0);
        eprintln!(
            "baseline={baseline} members={} verified_bytes={} source_pass={} largest_member={}             stored_read_window={} median={:?} archive_identity={:02x?}",
            want.files,
            want.bytes,
            source.is_some(),
            largest,
            VERIFY_FILE_WINDOW,
            elapsed[3],
            want.identity
        );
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
        assert_eq!(
            offer,
            full_buffer_earlier_offer(&source),
            "canonical real offer identity must match the full-buffer predecessor"
        );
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
        let prior = Entry { name: "thumbnail.png".into(), size: png.len() as u64, sha256: digest(&png) };
        publish_restored_thumbnail(&made, RestoredThumbnail::Private(None), Some(&prior)).unwrap();
        assert!(!made.join("thumbnail.png").exists());
        assert!(made.join("artwork.json").exists());
        assert_eq!(gpu.errors(), 0);
        drop(gallery);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn actual_native_backup_restore_refuses_changed_stage_keeps_unknown_contents_and_retries() {
        use crate::history_size_tests::{gpu, new_canvas, opened};
        use std::{
            cell::{Cell, RefCell},
            time::{Duration, SystemTime},
        };
        let gpu = gpu().expect("actual GPU for native backup restore");
        let root = folder("backup-restore-owned-stage");
        fs::create_dir_all(&root).unwrap();
        let source = root.join("source");
        let archive = root.join("source.pcbak");
        let s = new_canvas(&gpu, 12, 10);
        let id = s.shared.lock().doc.current().0;
        s.set_color(0.0, 0.0, 1.0);
        assert!(s.fill_layer(id));
        let blue = s.copy_layer_contents(id).unwrap().rgba;
        assert_eq!(blue, [0, 0, 255, 255].repeat(120));
        assert!(s.save_if_idle(text(&source)).unwrap());
        drop(s);
        let expected = export_saved_native_backup(&source, &archive, &|| false, &|_| {}).unwrap();
        let archive_bytes = fs::read(&archive).unwrap();
        let original = fs::read(source.join("artwork.json")).unwrap();
        let one_stage = |gallery: &Path| {
            let dirs: Vec<_> = fs::read_dir(gallery)
                .unwrap()
                .map(|entry| entry.unwrap())
                .filter(|entry| entry.file_type().unwrap().is_dir())
                .map(|entry| entry.path())
                .collect();
            assert_eq!(dirs.len(), 1, "one actual reserved Gallery child");
            dirs[0].clone()
        };

        // Ordinary cancellation after a real member was written removes
        // exactly our owned partial stage, including its held journal.
        let cancel_root = root.join("cancelled");
        let gallery = crate::ArtworkStore::open(text(&cancel_root));
        let cancel = Cell::new(false);
        let outcome = gallery.restore_native_backup(&archive, None, &|| cancel.get(), &|done| {
            assert!(done > 0.0 && done < 1.0);
            assert!(one_stage(&cancel_root).join("making.run").is_file());
            cancel.set(true);
        });
        assert!(matches!(outcome, Err(NativeBackupError::Cancelled)));
        assert!(cancel.get());
        assert_eq!(fs::read_dir(&cancel_root).unwrap().count(), 0);
        drop(gallery);

        // A stack ceases to be a valid Gallery container without moving
        // its directory. Do not silently publish a child into it or root.
        let stack_root = root.join("stack-target");
        let gallery = crate::ArtworkStore::open_keeping_empty_stacks(text(&stack_root));
        let stack = gallery.stack(Vec::new());
        let stack_dir = PathBuf::from(&stack);
        let marker = stack_dir.join("stack.json");
        let name = fs::read(&marker).unwrap();
        let failed = gallery.restore_native_backup(&archive, Some(stack.clone()), &|| false, &|done| {
            if done == 0.75 {
                fs::remove_file(&marker).unwrap();
            }
        });
        assert!(failed.is_err() && !marker.exists());
        let stage = one_stage(&stack_dir);
        assert_eq!(fs::read(stage.join("artwork.json")).unwrap(), original);
        assert_eq!(fs::read(stage.join("making.run")).unwrap(), b"menrva-native-backup-restore/1");
        fs::write(&marker, &name).unwrap();
        assert!(gallery.list(Some(stack)).is_empty());
        drop(gallery);

        #[cfg(unix)]
        {
            // An exact directory reservation has been moved after the actual
            // last extracted member; a same-name foreign artwork takes its
            // place. Refusal must not remove its files or admit it as success.
            let replaced_root = root.join("replaced");
            let retained = root.join("displaced-stage");
            let gallery = crate::ArtworkStore::open(text(&replaced_root));
            let changed = RefCell::new(None);
            let outcome = gallery.restore_native_backup(&archive, None, &|| false, &|done| {
                if done == 0.75 {
                    let path = one_stage(&replaced_root);
                    fs::rename(&path, &retained).unwrap();
                    fs::create_dir(&path).unwrap();
                    fs::write(path.join("artwork.json"), &original).unwrap();
                    fs::write(path.join("foreign"), b"unrelated replacement bytes").unwrap();
                    changed.replace(Some(path));
                }
            });
            assert!(outcome.is_err());
            let replaced = changed.into_inner().expect("actual completed extraction boundary");
            assert_eq!(fs::read(replaced.join("foreign")).unwrap(), b"unrelated replacement bytes");
            assert_eq!(fs::read(replaced.join("artwork.json")).unwrap(), original);
            assert_eq!(fs::read(retained.join("artwork.json")).unwrap(), original);
            assert!(retained.join("making.run").is_file());
            drop(gallery);
        }

        // The same held directory may contain an unadmitted member, or a
        // valid exact-byte/time replacement for our completed document.
        // Neither an existing name nor a matching manifest grants deletion
        // authority over that replacement; retain the original evidence.
        for &substitute in if cfg!(unix) { &[false, true][..] } else { &[false][..] } {
            let gallery_root = root.join(if substitute { "substitute" } else { "foreign-entry" });
            let gallery = crate::ArtworkStore::open(text(&gallery_root));
            let saved_marker = root.join("displaced-document");
            let changed = RefCell::new(None);
            let outcome = gallery.restore_native_backup(&archive, None, &|| false, &|done| {
                if done == 0.75 {
                    let path = one_stage(&gallery_root);
                    if substitute {
                        let marker = path.join("artwork.json");
                        let modified = fs::metadata(&marker).unwrap().modified().unwrap();
                        fs::rename(&marker, &saved_marker).unwrap();
                        fs::write(&marker, &original).unwrap();
                        fs::File::options().write(true).open(&marker).unwrap().set_modified(modified).unwrap();
                    } else {
                        fs::write(path.join("foreign"), b"unadmitted contents").unwrap();
                    }
                    changed.replace(Some(path));
                }
            });
            assert!(outcome.is_err());
            let stage = changed.into_inner().expect("actual complete extracted stage");
            assert_eq!(fs::read(stage.join("artwork.json")).unwrap(), original);
            assert_eq!(fs::read(stage.join("making.run")).unwrap(), b"menrva-native-backup-restore/1");
            if substitute {
                assert_eq!(fs::read(&saved_marker).unwrap(), original);
            } else {
                assert_eq!(fs::read(stage.join("foreign")).unwrap(), b"unadmitted contents");
            }
            assert!(gallery.list(None).is_empty());
            drop(gallery);

            // Unlike the dedicated restore marker, an ordinary abandoned
            // incomplete import still has its existing expiry behavior.
            let ordinary = gallery_root.join("ordinary-abandoned-import");
            fs::create_dir(&ordinary).unwrap();
            let ended = if std::process::id() == 1 { 2u32 } else { 1u32 };
            fs::write(ordinary.join("making.run"), ended.to_string()).unwrap();
            let later = crate::ArtworkStore::opened_at(
                gallery_root.clone(),
                SystemTime::now() + Duration::from_secs(7 * 24 * 3600),
            );
            assert!(!ordinary.exists());
            assert!(stage.join("making.run").is_file());
            assert!(later.list(None).is_empty());
            assert_eq!(fs::read(stage.join("artwork.json")).unwrap(), original);
            if !substitute {
                assert_eq!(fs::read(stage.join("foreign")).unwrap(), b"unadmitted contents");
                // Restore from the untouched original archive, rather than
                // authorizing a retained stage with unknown contents.
                let completed = Cell::new(false);
                let (path, receipt) = later
                    .restore_native_backup(&archive, None, &|| false, &|done| {
                        if done == 1.0 {
                            let shown = later.list(None);
                            assert_eq!(shown.len(), 1, "100% means the real verified copy is visible");
                            completed.set(true);
                        }
                    })
                    .unwrap();
                assert!(completed.get());
                assert_eq!(receipt, expected);
                let path = PathBuf::from(path);
                assert_ne!(path, stage);
                let revived = opened(&path, &gpu);
                assert_eq!(revived.copy_layer_contents(id).unwrap().rgba, blue);
                drop(revived);
                assert_eq!(fs::read(stage.join("foreign")).unwrap(), b"unadmitted contents");
            }
        }
        assert_eq!(fs::read(&archive).unwrap(), archive_bytes);
        assert_eq!(fs::read(source.join("artwork.json")).unwrap(), original);
        assert_eq!(gpu.errors(), 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn actual_native_backup_restore_completion_callback_cannot_adopt_a_replacement_artwork() {
        use crate::history_size_tests::{gpu, new_canvas, opened};
        use std::cell::RefCell;
        let gpu = gpu().expect("actual GPU for native backup publication");
        let root = folder("backup-restore-completed-owner");
        fs::create_dir_all(&root).unwrap();
        let source = root.join("source");
        let archive = root.join("source.pcbak");
        let s = new_canvas(&gpu, 12, 10);
        let id = s.shared.lock().doc.current().0;
        s.set_color(1.0, 0.0, 0.0);
        assert!(s.fill_layer(id));
        let red = s.copy_layer_contents(id).unwrap().rgba;
        assert!(s.save_if_idle(text(&source)).unwrap());
        drop(s);
        export_saved_native_backup(&source, &archive, &|| false, &|_| {}).unwrap();
        let archive_bytes = fs::read(&archive).unwrap();
        let original = fs::read(source.join("artwork.json")).unwrap();
        let gallery_root = root.join("gallery");
        let gallery = crate::ArtworkStore::open(text(&gallery_root));
        let retained = root.join("published-original");
        let replacement = RefCell::new(None);
        let result = gallery.restore_native_backup(&archive, None, &|| false, &|done| {
            if done == 1.0 {
                let rows = gallery.list(None);
                let [crate::GalleryEntry::Artwork { artwork }] = rows.as_slice() else {
                    panic!("actual published native restore at completion");
                };
                let path = PathBuf::from(&artwork.dir);
                assert!(!path.join("making.run").exists());
                fs::rename(&path, &retained).unwrap();
                fs::create_dir(&path).unwrap();
                fs::write(path.join("artwork.json"), &original).unwrap();
                fs::write(path.join("foreign"), b"replacement belongs to another owner").unwrap();
                replacement.replace(Some(path));
            }
        });
        assert!(result.is_err(), "completion receipt is not a later pathname lookup");
        let replacement = replacement.into_inner().expect("actual final native progress");
        assert_eq!(fs::read(replacement.join("foreign")).unwrap(), b"replacement belongs to another owner");
        assert_eq!(fs::read(replacement.join("artwork.json")).unwrap(), original);
        assert_eq!(fs::read(retained.join("artwork.json")).unwrap(), original);
        let revived = opened(&retained, &gpu);
        assert_eq!(revived.copy_layer_contents(id).unwrap().rgba, red);
        drop(revived);
        assert_eq!(fs::read(&archive).unwrap(), archive_bytes);
        assert_eq!(fs::read(source.join("artwork.json")).unwrap(), original);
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
