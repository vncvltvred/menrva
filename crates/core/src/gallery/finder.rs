//! Read-only, Linux-only Gallery Finder index. No Gallery recovery, ordering writes,
//! thumbnail decode, or artwork session open happens here.
//!
//! This component intentionally returns a manifest receipt, NOT an openable path.
//! Native artwork opening still needs a handle-aware loader for layer/auxiliary data.

use super::{ARTWORK_FILE, GONE, IMPORTING, MAKING, MAX_ORDER_BYTES, ORDER_FILE, STACK, STACK_FILE, UNTITLED};
use icu_normalizer::ComposingNormalizer;
use rustix::fs::{Dir, Mode, OFlags, open, openat};
use sha2::{Digest, Sha256};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::{File, Metadata};
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

mod raster_source;
pub(crate) use raster_source::{FinderRasterSource, FinderReadLease, FinderSourceError};

const MAX_ROWS: usize = 50_000;
const MAX_VISITS: usize = 100_000;
const MAX_RETAINED: usize = 64 * 1024 * 1024;
const MAX_READ: usize = 512 * 1024 * 1024;
const MAX_MANIFEST: usize = 16 * 1024 * 1024;
const MAX_STACK: usize = 64 * 1024;
const MAX_TITLE: usize = 4096;
const MAX_QUERY: usize = 1024;
const MAX_QUERY_TERMS: usize = 32;
const _: () = assert!(MAX_QUERY_TERMS <= u32::BITS as usize);
/// Check ownership before each fixed block of rows, never take the worker's
/// owner lock for every individual title comparison.
const QUERY_CANCEL_ROWS: usize = 64;

/// Canonical-equivalent searchable and visible-title ordering keys, never
/// written back to the authored title or the selected file identity. NFC
/// before case conversion handles equivalent source forms, and NFC after
/// case conversion handles new compositions (e.g. J + caron → ǰ).
fn finder_key(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let nfc = ComposingNormalizer::new_nfc();
    let lower = nfc.normalize(text).to_lowercase();
    let normalized = nfc.normalize(&lower);
    if matches!(&normalized, std::borrow::Cow::Borrowed(_)) {
        drop(normalized);
        lower
    } else {
        normalized.into_owned()
    }
}

#[cfg(test)]
std::thread_local! {
    static ENUMERATION_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // Rows examined, ownership checks, requested stable sorts.
    static QUERY_WORK: std::cell::Cell<(usize, usize, usize)> = const { std::cell::Cell::new((0, 0, 0)) };
    // Substring probes on explained alias rows: combined, displayed, parent, alias.
    static ALIAS_QUERY_WORD_WORK: std::cell::Cell<[usize; 4]> = const { std::cell::Cell::new([0; 4]) };
    // Additional display-title allocations and their exact logical bytes.
    static TITLE_DISPLAY_COPIES: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity(u64, u64);
impl Identity {
    fn from(meta: &Metadata) -> Self {
        Self(meta.dev(), meta.ino())
    }

    fn of(file: &File) -> io::Result<Self> {
        Ok(Self::from(&file.metadata()?))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    id: Identity,
    len: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl Stamp {
    fn from(meta: &Metadata) -> Self {
        Self {
            id: Identity::from(meta),
            len: meta.len(),
            modified: (meta.mtime(), meta.mtime_nsec()),
            changed: (meta.ctime(), meta.ctime_nsec()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Evidence {
    stamp: Stamp,
    digest: [u8; 32],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadFailure {
    Missing,
    Refused,
    Limit,
    Cancelled,
}

type ReadResult<T> = Result<T, ReadFailure>;

fn io_failure(err: rustix::io::Errno) -> ReadFailure {
    if err == rustix::io::Errno::NOENT { ReadFailure::Missing } else { ReadFailure::Refused }
}

fn open_directory(parent: &File, name: &OsStr) -> ReadResult<File> {
    openat(parent, name, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty())
        .map(File::from)
        .map_err(io_failure)
}

// The caller supplies the configured Gallery root, not arbitrary user input.
// Reject any linked ancestor rather than resolving/canonicalizing through it.
fn open_root(path: &Path) -> ReadResult<File> {
    if !path.is_absolute() || path.as_os_str().len() > 4096 {
        return Err(ReadFailure::Refused);
    }
    let mut dir = File::from(
        open("/", OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty())
            .map_err(io_failure)?,
    );
    let mut found = false;
    for part in path.components() {
        match part {
            Component::RootDir => {}
            Component::Normal(name) => {
                dir = open_directory(&dir, name)?;
                found = true;
            }
            _ => return Err(ReadFailure::Refused),
        }
    }
    if found { Ok(dir) } else { Err(ReadFailure::Refused) }
}

// O_PATH | O_NOFOLLOW pins the named entry without opening a device, pipe,
// or symlink target. Only a single-link regular inode can proceed.
fn pin(parent: &File, name: &str) -> ReadResult<File> {
    openat(parent, name, OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty())
        .map(File::from)
        .map_err(io_failure)
}

fn stamp(file: &File) -> ReadResult<Stamp> {
    let m = file.metadata().map_err(|_| ReadFailure::Refused)?;
    if !m.is_file() || m.nlink() != 1 {
        return Err(ReadFailure::Refused);
    }
    Ok(Stamp::from(&m))
}

fn check_cancel(cancelled: &impl Fn() -> bool) -> ReadResult<()> {
    if cancelled() { Err(ReadFailure::Cancelled) } else { Ok(()) }
}

// Read via the pinned Linux inode rather than reopening an attacker-swappable
// pathname. The procfs self-fd path is generated from our own live descriptor;
// if procfs or identity verification is unavailable the read refuses. Keep the
// original descriptor alive throughout. No symlink from a gallery is followed.
fn bounded_read(
    parent: &File,
    name: &str,
    cap: usize,
    remaining: &mut usize,
    cancelled: &impl Fn() -> bool,
) -> ReadResult<(Vec<u8>, Evidence)> {
    check_cancel(cancelled)?;
    let pinned = pin(parent, name)?;
    let before = stamp(&pinned)?;
    read_pinned(parent, name, &pinned, before, cap, remaining, cancelled)
}

// Read a previously pinned inode. All path opens here are identity checks;
// the byte stream is opened only through the pinned descriptor.
fn read_pinned(
    parent: &File,
    name: &str,
    pinned: &File,
    before: Stamp,
    cap: usize,
    remaining: &mut usize,
    cancelled: &impl Fn() -> bool,
) -> ReadResult<(Vec<u8>, Evidence)> {
    check_cancel(cancelled)?;
    if stamp(pinned)? != before || stamp(&pin(parent, name).map_err(|_| ReadFailure::Refused)?)? != before {
        return Err(ReadFailure::Refused);
    }
    let len = usize::try_from(before.len).map_err(|_| ReadFailure::Limit)?;
    if len > cap || len > *remaining {
        return Err(ReadFailure::Limit);
    }
    let proc = format!("/proc/self/fd/{}", pinned.as_raw_fd());
    let mut reader = File::from(
        open(proc.as_str(), OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty())
            .map_err(|_| ReadFailure::Refused)?,
    );
    if stamp(&reader)? != before {
        return Err(ReadFailure::Refused);
    }
    let mut bytes = Vec::with_capacity(len);
    let mut chunk = [0u8; 32 * 1024];
    let mut hash = Sha256::new();
    while bytes.len() < len {
        check_cancel(cancelled)?;
        let take = chunk.len().min(len - bytes.len());
        let buffer = chunk.get_mut(..take).ok_or(ReadFailure::Refused)?;
        let n = reader.read(buffer).map_err(|_| ReadFailure::Refused)?;
        if n == 0 {
            return Err(ReadFailure::Refused);
        }
        let read = buffer.get(..n).ok_or(ReadFailure::Refused)?;
        *remaining -= n;
        hash.update(read);
        bytes.extend_from_slice(read);
    }
    // Validate both the open inode and the entry currently at this name.
    // A non-cooperating concurrent writer can still change the file afterwards;
    // this is a byte receipt, not authorization for a later pathname open.
    if stamp(&reader)? != before || stamp(&pin(parent, name).map_err(|_| ReadFailure::Refused)?)? != before {
        return Err(ReadFailure::Refused);
    }
    check_cancel(cancelled)?;
    Ok((bytes, Evidence { stamp: before, digest: hash.finalize().into() }))
}

fn being_imported(dir: &File) -> bool {
    [MAKING, IMPORTING].iter().any(|name| !matches!(pin(dir, name), Err(ReadFailure::Missing)))
}

fn valid_component(name: &str) -> bool {
    name != "."
        && name != ".."
        && !name.is_empty()
        && !name.contains('/')
        && !name.contains('\0')
        && !super::is_deleted(Path::new(name))
        && !name.ends_with(GONE)
        && !matches!(name, "previous" | "previous.making" | "previous.replaced" | "previous.restoring")
}

// Read only the existing gallery metadata projection. Invalid non-string titles
// or non-integer turns refuse rather than allocate an arbitrary JSON value tree.
#[derive(serde::Deserialize)]
struct Header {
    document: Dimensions,
    #[serde(default)]
    name: Option<String>,
    #[serde(default, deserialize_with = "crate::artwork_title::deserialize_receipt")]
    generated_untitled_name: Option<String>,
    #[serde(default)]
    turns: Option<u64>,
}

#[derive(serde::Deserialize)]
struct Dimensions {
    #[serde(default)]
    width: Option<u64>,
    #[serde(default)]
    height: Option<u64>,
}

#[derive(serde::Deserialize)]
struct StackHeader {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Clone)]
struct StackReceipt {
    component: String,
    id: Identity,
    descriptor: Evidence,
    title: String,
    searchable: String,
}

#[derive(Debug)]
struct RowIdentity {
    directory: String,
    id: Identity,
    manifest: Evidence,
    stack: Option<Arc<StackReceipt>>,
}

/// Presentation-only row. No unvalidated filesystem path is exposed.
#[derive(Debug)]
pub struct FinderRow {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub modified_ms: i64,
    pub turns: u32,
    // The legacy stored-dimension search retains its raw projection, but a
    // print threshold must never admit dimensions truncated from malformed metadata.
    print_dimensions_known: bool,
    searchable: String,
    // Byte boundary of the already NFC/lowercase/NFC visible title, before any
    // appended raw-name alias. Both fields are owned by this immutable row.
    sort_title_end: usize,
    identity: RowIdentity,
}

impl FinderRow {
    pub fn stack_title(&self) -> Option<&str> {
        self.identity.stack.as_ref().map(|stack| stack.title.as_str())
    }

    /// Display axes after the saved quarter-turns (not an arbitrary rotate-to-fit).
    pub fn saved_dimensions(&self) -> (u32, u32) {
        if self.turns.is_multiple_of(2) { (self.width, self.height) } else { (self.height, self.width) }
    }

    fn sort_title(&self) -> &str {
        &self.searchable[..self.sort_title_end]
    }

    fn saved_name_alias(&self) -> Option<&str> {
        self.searchable.get(self.sort_title_end..)?.strip_prefix(' ')
    }
}

/// Match the same normalized whitespace-free query tokens. For the rich
/// saved-name explanation, retain which words matched the combined title
/// instead of searching parent-only matches a second time. The combined
/// key is exactly displayed title + ASCII space + alias: a token from
/// split_whitespace cannot cross that separator. If such a combined hit
/// is absent from displayed title and parent, it necessarily hit alias.
fn query_row_mask(row: &FinderRow, stack: &str, words: &[&str], explain: bool) -> Option<u32> {
    if !explain || row.saved_name_alias().is_none() {
        return words.iter().all(|word| row.searchable.contains(*word) || stack.contains(*word)).then_some(0);
    }
    let contains = |value: &str, word: &str, _part: usize| {
        #[cfg(test)]
        ALIAS_QUERY_WORD_WORK.with(|work| {
            let mut count = work.get();
            count[_part] += 1;
            work.set(count);
        });
        value.contains(word)
    };
    let mut combined = 0u32;
    for (i, &word) in words.iter().enumerate() {
        // Keep the original complete membership and short circuit, even
        // when a later word rejects this row. No second work on misses.
        if contains(&row.searchable, word, 0) {
            combined |= 1u32 << i;
        } else if !contains(stack, word, 2) {
            return None;
        }
    }
    let mut exclusive = 0u32;
    let display = row.sort_title();
    while combined != 0 {
        let i = combined.trailing_zeros() as usize;
        let bit = 1u32 << i;
        combined &= !bit;
        let &word = words.get(i)?;
        if !contains(display, word, 1) && !contains(stack, word, 2) {
            exclusive |= bit;
        }
    }
    Some(exclusive)
}

/// Minimum source-pixel dimensions for a requested physical size and image
/// pixel density. No resampling, cropping, or print-quality prediction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FinderPrintSize {
    pixels: (u32, u32),
}

impl FinderPrintSize {
    /// Physical dimensions in hundredths of a millimetre, whole pixels per
    /// inch. An inch is exactly 2540 hundredths of a mm. Round upwards so
    /// even one insufficient source pixel fails the threshold.
    pub fn from_hundredths_mm(width: u32, height: u32, ppi: u32) -> Option<Self> {
        let minimum = |length: u32| {
            if length == 0 || ppi == 0 {
                return None;
            }
            let numerator = u64::from(length).checked_mul(u64::from(ppi))?;
            u32::try_from(numerator.div_ceil(2540)).ok()
        };
        Some(Self { pixels: (minimum(width)?, minimum(height)?) })
    }

    pub fn minimum_pixels(self) -> (u32, u32) {
        self.pixels
    }

    fn matches(self, row: &FinderRow) -> bool {
        let (width, height) = row.saved_dimensions();
        row.print_dimensions_known && width >= self.pixels.0 && height >= self.pixels.1
    }
}

/// Explicit partial-result reporting. The index may omit malformed, linked,
/// transient, over-limit, or unrepresentable entries without changing storage.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FinderCoverage {
    pub visited: usize,
    pub omitted: usize,
    pub bytes_read: usize,
    pub budget_limited: bool,
    /// At least one existing saved order could not be read completely.
    /// Missing order files are ordinary unplaced entries, not an error.
    pub order_incomplete: bool,
}

impl FinderCoverage {
    pub fn incomplete(self) -> bool {
        self.budget_limited || self.omitted != 0 || self.order_incomplete
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinderError {
    RootUnavailable,
    Cancelled,
    ForeignSelection,
    StaleSelection,
    QueryTooLong,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinderSort {
    GalleryOrder,
    MostRecent,
    Title,
}

#[derive(Clone)]
pub struct FinderSelection {
    owner: Arc<()>,
    row: usize,
}

/// The ordinary ordered query result, with optional, row-exact explanations.
/// Only the richer native UI query requests saved-name witnesses.
pub struct FinderQueryResult {
    rows: Vec<usize>,
    saved_names: Option<FinderSavedNameMatches>,
}

impl FinderQueryResult {
    pub fn rows(&self) -> &[usize] {
        &self.rows
    }

    pub fn into_parts(self) -> (Vec<usize>, Option<FinderSavedNameMatches>) {
        (self.rows, self.saved_names)
    }
}

/// One accepted query's exclusive saved-name witnesses, keyed by the
/// original immutable row index and bound to its exact index owner.
/// Share normalized words across rows; at most 32 bits per matching row.
pub struct FinderSavedNameMatches {
    owner: Arc<()>,
    words: Vec<String>,
    masks: Vec<(usize, u32)>,
}

#[derive(Clone, Copy)]
pub struct FinderSavedNameTerms<'a> {
    words: &'a [String],
    mask: u32,
}

impl<'a> FinderSavedNameTerms<'a> {
    pub fn iter(self) -> impl Iterator<Item = &'a str> {
        self.words
            .iter()
            .enumerate()
            .filter_map(move |(i, word)| (self.mask & (1u32 << i) != 0).then_some(word.as_str()))
    }
}

impl FinderSavedNameMatches {
    /// Never explain a neighboring, foreign, or retired index row.
    pub fn terms(&self, index: &FinderIndex, row: usize) -> Option<FinderSavedNameTerms<'_>> {
        if !Arc::ptr_eq(&self.owner, &index.token) || !index.is_current() {
            return None;
        }
        let at = self.masks.binary_search_by_key(&row, |&(i, _)| i).ok()?;
        Some(FinderSavedNameTerms { words: &self.words, mask: self.masks.get(at)?.1 })
    }
}

/// Immutable snapshot with row-index based queries/selections.
pub struct FinderIndex {
    root: PathBuf,
    root_id: Identity,
    rows: Vec<FinderRow>,
    token: Arc<()>,
    epoch: Option<(Arc<AtomicU64>, u64)>,
    coverage: FinderCoverage,
}

/// Bytes that matched the selected manifest receipt. This cannot be
/// converted into a path or used to authorize a later normal project open.
/// In particular it proves nothing about layer/auxiliary files.
pub struct ValidatedFinderManifest {
    bytes: Vec<u8>,
}
impl ValidatedFinderManifest {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Project the display and searchable titles from the already-owned decoded
/// name. Ordinary titles and equal-locale generated titles need no second
/// display String; only a genuinely different localized title does.
fn project_title(
    raw: String,
    generated: bool,
    untitled: &str,
    cancelled: &impl Fn() -> bool,
) -> ReadResult<(String, String, usize)> {
    if raw.len() > MAX_TITLE {
        return Err(ReadFailure::Limit);
    }
    let display = crate::artwork_title::display_with_default(&raw, generated, untitled);
    if display.len() > MAX_TITLE {
        return Err(ReadFailure::Limit);
    }
    check_cancel(cancelled)?;
    // Keep the genuinely stored name searchable too (somebody may know an earlier export
    // name), without exposing it as a new file identity or rewriting any manifest. Sorting
    // is only by the displayed title, not that alias; reuse its normalized prefix so
    // comparisons need neither a second retained string nor allocations. Record the exact
    // final UTF-8 byte boundary, which can expand or contract under NFC and lowercase.
    let mut searchable = finder_key(display);
    let sort_title_end = searchable.len();
    let title = if display == raw.as_str() {
        raw
    } else {
        if generated {
            let alias = finder_key(&raw);
            searchable.reserve(1 + alias.len());
            searchable.push(' ');
            searchable.push_str(&alias);
        }
        #[cfg(test)]
        if !display.is_empty() {
            TITLE_DISPLAY_COPIES.with(|work| {
                let (copies, bytes) = work.get();
                work.set((copies + 1, bytes + display.len()));
            });
        }
        display.to_owned()
    };
    Ok((title, searchable, sort_title_end))
}

struct Entry {
    component: String,
    modified: i64,
    rows: Vec<FinderRow>,
}

struct Scan<'a, F> {
    cancelled: &'a F,
    // One catalog snapshot per bounded index; a later capture follows a new locale.
    untitled: &'a str,
    coverage: FinderCoverage,
    remaining: usize,
    used: usize,
    count: usize,
}

impl<F: Fn() -> bool> Scan<'_, F> {
    fn live(&mut self) -> bool {
        if self.coverage.visited >= MAX_VISITS || self.count >= MAX_ROWS || self.used >= MAX_RETAINED {
            self.coverage.budget_limited = true;
            return false;
        }
        !(self.cancelled)()
    }

    fn read(&mut self, parent: &File, name: &str, cap: usize) -> ReadResult<(Vec<u8>, Evidence)> {
        let result = bounded_read(parent, name, cap, &mut self.remaining, self.cancelled);
        self.coverage.bytes_read = MAX_READ - self.remaining;
        if matches!(result, Err(ReadFailure::Limit)) {
            self.coverage.budget_limited = true;
        }
        result
    }

    fn note(&mut self, failure: ReadFailure) {
        if matches!(failure, ReadFailure::Limit) {
            self.coverage.budget_limited = true;
        }
        if !matches!(failure, ReadFailure::Missing | ReadFailure::Cancelled) {
            self.coverage.omitted += 1;
        }
    }

    fn make_row(&mut self, dir: &File, component: &str, stack: Option<Arc<StackReceipt>>) -> ReadResult<FinderRow> {
        let (bytes, manifest) = self.read(dir, ARTWORK_FILE, MAX_MANIFEST)?;
        if being_imported(dir) {
            return Err(ReadFailure::Refused);
        }
        let header: Header = serde_json::from_slice(&bytes).map_err(|_| ReadFailure::Refused)?;
        let generated = header
            .name
            .as_deref()
            .is_some_and(|raw| crate::artwork_title::generated(raw, header.generated_untitled_name.as_deref()));
        let raw = header.name.unwrap_or_else(|| self.untitled.to_owned());
        let (title, searchable, sort_title_end) = project_title(raw, generated, self.untitled, self.cancelled)?;
        // Conservative retained-memory accounting: per row struct, Vec spare
        // capacity, strings, shared-stack payload (charged AGAIN for each row),
        // query index and sort scratch. A bounded cloned directory name is
        // also charged. No retained document bytes or pixel data.
        let stack_bytes = stack.as_ref().map_or(0, |s| s.component.len() + s.title.len() + s.searchable.len());
        let charged = 768 + 4 * (component.len() + title.len() + searchable.len() + stack_bytes);
        if self.count >= MAX_ROWS || charged > MAX_RETAINED - self.used {
            return Err(ReadFailure::Limit);
        }
        let id = Identity::of(dir).map_err(|_| ReadFailure::Refused)?;
        let (seconds, nanos) = manifest.stamp.modified;
        let modified_ms =
            if seconds < 0 { 0 } else { seconds.saturating_mul(1000).saturating_add(nanos.max(0) / 1_000_000) };
        self.count += 1;
        self.used += charged;
        Ok(FinderRow {
            title,
            width: header.document.width.unwrap_or(0) as u32,
            height: header.document.height.unwrap_or(0) as u32,
            modified_ms,
            turns: (header.turns.unwrap_or(0) % 4) as u32,
            print_dimensions_known: [header.document.width, header.document.height]
                .into_iter()
                .all(|n| n.is_some_and(|n| (1..=u64::from(u32::MAX)).contains(&n))),
            searchable,
            sort_title_end,
            identity: RowIdentity { directory: component.to_owned(), id, manifest, stack },
        })
    }

    fn stack(&mut self, dir: &File, component: &str) -> ReadResult<Entry> {
        let (bytes, descriptor) = self.read(dir, STACK_FILE, MAX_STACK)?;
        let meta: StackHeader = serde_json::from_slice(&bytes).map_err(|_| ReadFailure::Refused)?;
        let title = meta.name.unwrap_or_else(|| STACK.to_owned());
        if title.len() > MAX_TITLE {
            return Err(ReadFailure::Limit);
        }
        let receipt = Arc::new(StackReceipt {
            component: component.to_owned(),
            id: Identity::of(dir).map_err(|_| ReadFailure::Refused)?,
            descriptor,
            searchable: finder_key(&title),
            title,
        });
        let entries = self.enumerate(dir, Some(receipt));
        let rows: Vec<_> = entries.into_iter().flat_map(|entry| entry.rows).collect();
        // Empty stacks stay on disk but contribute no result.
        let modified = rows.iter().map(|row| row.modified_ms).max().unwrap_or(0);
        Ok(Entry { component: component.to_owned(), modified, rows })
    }

    fn enumerate(&mut self, parent: &File, stack: Option<Arc<StackReceipt>>) -> Vec<Entry> {
        #[cfg(test)]
        ENUMERATION_CALLS.with(|count| count.set(count.get() + 1));
        let mut results = Vec::new();
        let entries = match Dir::read_from(parent) {
            Ok(entries) => entries,
            Err(_) => {
                self.note(ReadFailure::Refused);
                return results;
            }
        };
        for entry in entries {
            if !self.live() {
                break;
            }
            self.coverage.visited += 1;
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    self.note(ReadFailure::Refused);
                    break;
                }
            };
            let Ok(component) = entry.file_name().to_str() else {
                self.note(ReadFailure::Refused);
                continue;
            };
            if !valid_component(component) {
                continue;
            }
            // Directory enumeration may report unknown type. Opening every
            // candidate through its actual parent still refuses symlinks.
            match entry.file_type() {
                rustix::fs::FileType::Directory | rustix::fs::FileType::Unknown => {}
                rustix::fs::FileType::Symlink => {
                    self.note(ReadFailure::Refused);
                    continue;
                }
                _ => continue,
            }
            let dir = match open_directory(parent, OsStr::new(component)) {
                Ok(dir) => dir,
                Err(failure) => {
                    self.note(failure);
                    continue;
                }
            };
            if being_imported(&dir) {
                self.coverage.omitted += 1;
                continue;
            }
            match self.make_row(&dir, component, stack.clone()) {
                Ok(row) => {
                    results.push(Entry { component: component.to_owned(), modified: row.modified_ms, rows: vec![row] })
                }
                // A missing artwork file may designate a valid direct stack.
                // A damaged/refused artwork is never treated as a stack.
                Err(ReadFailure::Missing) if stack.is_none() => match self.stack(&dir, component) {
                    Ok(entry) if !entry.rows.is_empty() => results.push(entry),
                    Ok(_) => {}
                    Err(failure) => self.note(failure),
                },
                Err(failure) => self.note(failure),
            }
        }
        // Same visible ordering as Gallery's arrange(): unplaced first,
        // newest first with directory iteration as stable equal-time tie,
        // then the first occurrence of each saved name. No on-disk writes.
        let mut saved = HashMap::new();
        if !results.is_empty() {
            match self.read(parent, ORDER_FILE, MAX_ORDER_BYTES) {
                Ok((bytes, _)) => match std::str::from_utf8(&bytes) {
                    Ok(order) => {
                        // Remove each first matching name from the in-memory set.
                        // Even a large file repeating one name cannot clone
                        // that name per occurrence. Once every retained entry
                        // is placed, later lines cannot change the ordering.
                        let mut present: std::collections::HashSet<_> =
                            results.iter().map(|e| e.component.as_str()).collect();
                        for (index, line) in order.lines().enumerate() {
                            if !line.trim().is_empty() && present.remove(line) {
                                saved.insert(line.to_owned(), index);
                                if present.is_empty() {
                                    break;
                                }
                            }
                        }
                    }
                    Err(_) => self.coverage.order_incomplete = true,
                },
                Err(ReadFailure::Missing | ReadFailure::Cancelled) => {}
                Err(_) => self.coverage.order_incomplete = true,
            }
        }
        results.sort_by_key(|e| match saved.get(&e.component) {
            Some(&index) => (true, Reverse(0), index),
            None => (false, Reverse(e.modified), 0),
        });
        results
    }
}

impl FinderIndex {
    /// Blocking, bounded construction. Use the asynchronous owner for the GUI.
    /// Linux with an available procfs self-fd path only.
    pub fn capture(root: PathBuf, cancelled: impl Fn() -> bool) -> Result<Self, FinderError> {
        Self::capture_with_untitled(root, cancelled, crate::tr(UNTITLED))
    }

    fn capture_with_untitled(root: PathBuf, cancelled: impl Fn() -> bool, untitled: &str) -> Result<Self, FinderError> {
        if cancelled() {
            return Err(FinderError::Cancelled);
        }
        let opened = open_root(&root).map_err(|_| FinderError::RootUnavailable)?;
        let root_id = Identity::of(&opened).map_err(|_| FinderError::RootUnavailable)?;
        let mut scan = Scan {
            cancelled: &cancelled,
            untitled,
            coverage: FinderCoverage::default(),
            remaining: MAX_READ,
            used: 0,
            count: 0,
        };
        let entries = scan.enumerate(&opened, None);
        if cancelled() {
            return Err(FinderError::Cancelled);
        }
        if Identity::of(&open_root(&root).map_err(|_| FinderError::RootUnavailable)?)
            .map_err(|_| FinderError::RootUnavailable)?
            != root_id
        {
            return Err(FinderError::RootUnavailable);
        }
        let rows = entries.into_iter().flat_map(|entry| entry.rows).collect();
        Ok(Self { root, root_id, rows, token: Arc::new(()), epoch: None, coverage: scan.coverage })
    }

    pub fn is_current(&self) -> bool {
        self.epoch.as_ref().is_none_or(|(current, generation)| current.load(Ordering::Acquire) == *generation)
    }

    pub fn rows(&self) -> &[FinderRow] {
        &self.rows
    }
    pub fn coverage(&self) -> FinderCoverage {
        self.coverage
    }

    /// In-memory only. The returned indices refer to this exact immutable snapshot.
    /// Empty text matches all; tokens may match either artwork or stack title.
    /// Dimensions, when supplied, are exact, independent of text matching.
    pub fn query(
        &self,
        text: &str,
        dimensions: Option<(u32, u32)>,
        sort: FinderSort,
    ) -> Result<Vec<usize>, FinderError> {
        self.query_cancellable(text, dimensions, sort, || false)
    }

    /// The same exact immutable index and result ordering, with cooperative
    /// query-owner checks during the bounded scan and around the in-place sort.
    /// Never return a partial result, even if the current owner changes as a
    /// sort finishes. A sort that has started is not interrupted inside its
    /// comparator (the comparator must remain a total order).
    pub fn query_cancellable(
        &self,
        text: &str,
        dimensions: Option<(u32, u32)>,
        sort: FinderSort,
        cancelled: impl Fn() -> bool,
    ) -> Result<Vec<usize>, FinderError> {
        self.query_filtered_cancellable(text, dimensions, None, sort, cancelled)
    }

    /// Optional minimum print size is conjunctive with the unchanged, exact
    /// raw pixel-dimension search. Both use this same immutable/cancellable scan.
    pub fn query_filtered_cancellable(
        &self,
        text: &str,
        dimensions: Option<(u32, u32)>,
        minimum_print: Option<FinderPrintSize>,
        sort: FinderSort,
        cancelled: impl Fn() -> bool,
    ) -> Result<Vec<usize>, FinderError> {
        self.query_filtered_inner(text, dimensions, minimum_print, sort, false, cancelled).map(|result| result.rows)
    }

    /// Same result membership, sorting, filters and cancellation. Include
    /// only words for which the saved-name alias was actually necessary.
    pub fn query_filtered_with_saved_names_cancellable(
        &self,
        text: &str,
        dimensions: Option<(u32, u32)>,
        minimum_print: Option<FinderPrintSize>,
        sort: FinderSort,
        cancelled: impl Fn() -> bool,
    ) -> Result<FinderQueryResult, FinderError> {
        self.query_filtered_inner(text, dimensions, minimum_print, sort, true, cancelled)
    }

    fn query_filtered_inner(
        &self,
        text: &str,
        dimensions: Option<(u32, u32)>,
        minimum_print: Option<FinderPrintSize>,
        sort: FinderSort,
        explain_saved_names: bool,
        cancelled: impl Fn() -> bool,
    ) -> Result<FinderQueryResult, FinderError> {
        if text.len() > MAX_QUERY {
            return Err(FinderError::QueryTooLong);
        }
        let key = finder_key(text);
        let mut words: Vec<_> = key.split_whitespace().collect();
        words.sort_unstable();
        words.dedup();
        if words.len() > MAX_QUERY_TERMS {
            return Err(FinderError::QueryTooLong);
        }
        let check = || {
            #[cfg(test)]
            QUERY_WORK.with(|w| {
                let (rows, checks, sorts) = w.get();
                w.set((rows, checks + 1, sorts));
            });
            if cancelled() {
                Err(FinderError::Cancelled)
            } else if !self.is_current() {
                Err(FinderError::StaleSelection)
            } else {
                Ok(())
            }
        };
        check()?;
        let mut matches = Vec::new();
        let mut alias_masks = Vec::new();
        for (index, row) in self.rows.iter().enumerate() {
            if index != 0 && index.is_multiple_of(QUERY_CANCEL_ROWS) {
                check()?;
            }
            #[cfg(test)]
            QUERY_WORK.with(|w| {
                let (rows, checks, sorts) = w.get();
                w.set((rows + 1, checks, sorts));
            });
            let stack = row.identity.stack.as_ref().map_or("", |s| s.searchable.as_str());
            if dimensions.is_none_or(|d| row.print_dimensions_known && d == (row.width, row.height))
                && minimum_print.is_none_or(|minimum| minimum.matches(row))
                && let Some(mask) = query_row_mask(row, stack, &words, explain_saved_names)
            {
                matches.push(index);
                if mask != 0 {
                    alias_masks.push((index, mask));
                }
            }
        }
        check()?;
        #[cfg(test)]
        if sort != FinderSort::GalleryOrder {
            QUERY_WORK.with(|w| {
                let (rows, checks, sorts) = w.get();
                w.set((rows, checks, sorts + 1));
            });
        }
        match sort {
            FinderSort::GalleryOrder => {}
            // Scan order is ascending row index. Break ties explicitly to retain the
            // snapshot's Gallery order without allocating a stable-sort buffer.
            FinderSort::MostRecent => {
                matches.sort_unstable_by_key(|&i| (Reverse(self.rows.get(i).map(|row| row.modified_ms)), i))
            }
            FinderSort::Title => matches.sort_unstable_by_key(|&i| (self.rows.get(i).map(FinderRow::sort_title), i)),
        }
        // The sort is bounded by MAX_ROWS. If ownership
        // changed during it, discard the entire result rather than publishing it.
        let saved_names = (!alias_masks.is_empty()).then(|| FinderSavedNameMatches {
            owner: self.token.clone(),
            words: words.into_iter().map(str::to_owned).collect(),
            masks: alias_masks,
        });
        // Masks stay ordered by immutable row index, independent of display sort.
        check()?;
        Ok(FinderQueryResult { rows: matches, saved_names })
    }

    pub fn select(&self, row: usize) -> Option<FinderSelection> {
        (self.is_current() && row < self.rows.len()).then(|| FinderSelection { owner: self.token.clone(), row })
    }

    /// Targeted verification, never enumerates the directory tree. This should
    /// run off the GUI thread; Layer/auxiliary-path validation and session
    /// adoption are OUT OF SCOPE, so don't pass a normal path to project open.
    pub fn validate(&self, selected: &FinderSelection) -> Result<ValidatedFinderManifest, FinderError> {
        Ok(ValidatedFinderManifest { bytes: self.acquire_read_lease(selected)?.into_manifest() })
    }

    // Same targeted manifest/ancestry verification, retaining the exact
    // descriptors for detached preparation; never expose an openable path.
    pub(crate) fn acquire_read_lease(&self, selected: &FinderSelection) -> Result<FinderReadLease<'_>, FinderError> {
        if !Arc::ptr_eq(&self.token, &selected.owner) {
            return Err(FinderError::ForeignSelection);
        }
        if !self.is_current() {
            return Err(FinderError::StaleSelection);
        }
        let cancelled = || !self.is_current();
        let stale = |_| FinderError::StaleSelection;
        let row = self.rows.get(selected.row).ok_or(FinderError::ForeignSelection)?;
        let root = open_root(&self.root).map_err(stale)?;
        if Identity::of(&root).map_err(|_| FinderError::StaleSelection)? != self.root_id {
            return Err(FinderError::StaleSelection);
        }
        let mut remaining = MAX_STACK + MAX_MANIFEST;
        let stack_dir = if let Some(stack) = &row.identity.stack {
            let dir = open_directory(&root, OsStr::new(&stack.component)).map_err(stale)?;
            if Identity::of(&dir).map_err(|_| FinderError::StaleSelection)? != stack.id || being_imported(&dir) {
                return Err(FinderError::StaleSelection);
            }
            let (_, evidence) = bounded_read(&dir, STACK_FILE, MAX_STACK, &mut remaining, &cancelled).map_err(stale)?;
            if evidence != stack.descriptor {
                return Err(FinderError::StaleSelection);
            }
            Some(dir)
        } else {
            None
        };
        let parent = stack_dir.as_ref().unwrap_or(&root);
        let dir = open_directory(parent, OsStr::new(&row.identity.directory)).map_err(stale)?;
        if Identity::of(&dir).map_err(|_| FinderError::StaleSelection)? != row.identity.id || being_imported(&dir) {
            return Err(FinderError::StaleSelection);
        }
        let (bytes, evidence) =
            bounded_read(&dir, ARTWORK_FILE, MAX_MANIFEST, &mut remaining, &cancelled).map_err(stale)?;
        if evidence != row.identity.manifest || being_imported(&dir) {
            return Err(FinderError::StaleSelection);
        }
        // Verify the current ancestry once more. This rejects ordinary
        // renames/replacements during receipt preparation; no claim that an
        // independently mutable filesystem can be frozen after this check.
        let now = open_root(&self.root).map_err(stale)?;
        if Identity::of(&now).map_err(|_| FinderError::StaleSelection)? != self.root_id {
            return Err(FinderError::StaleSelection);
        }
        let now_stack = if let Some(stack) = &row.identity.stack {
            let dir = open_directory(&now, OsStr::new(&stack.component)).map_err(stale)?;
            if Identity::of(&dir).map_err(|_| FinderError::StaleSelection)? != stack.id
                || stamp(&pin(&dir, STACK_FILE).map_err(stale)?).map_err(stale)? != stack.descriptor.stamp
                || being_imported(&dir)
            {
                return Err(FinderError::StaleSelection);
            }
            Some(dir)
        } else {
            None
        };
        let now_dir =
            open_directory(now_stack.as_ref().unwrap_or(&now), OsStr::new(&row.identity.directory)).map_err(stale)?;
        if Identity::of(&now_dir).map_err(|_| FinderError::StaleSelection)? != row.identity.id
            || stamp(&pin(&now_dir, ARTWORK_FILE).map_err(stale)?).map_err(stale)? != evidence.stamp
            || being_imported(&now_dir)
        {
            return Err(FinderError::StaleSelection);
        }
        if cancelled() {
            return Err(FinderError::StaleSelection);
        }
        Ok(FinderReadLease::new(self, row, root, stack_dir, dir, bytes))
    }
}

/// One worker, one replaceable pending job, one current result. No unbounded
/// channel. The owner must be long-lived (e.g. one Gallery), not per query.
pub struct FinderWorker {
    shared: Arc<Shared>,
}

struct Shared {
    generation: Arc<AtomicU64>,
    slots: Mutex<Slots>,
    work: Condvar,
}
struct Slots {
    next: u64,
    stopped: bool,
    pending: Option<(u64, PathBuf)>,
    completed: Option<FinderCompletion>,
}

pub struct FinderCompletion {
    pub generation: u64,
    pub result: Result<Arc<FinderIndex>, FinderError>,
}

impl FinderWorker {
    pub fn new() -> io::Result<Self> {
        let shared = Arc::new(Shared {
            generation: Arc::new(AtomicU64::new(0)),
            slots: Mutex::new(Slots { next: 0, stopped: false, pending: None, completed: None }),
            work: Condvar::new(),
        });
        let runner = shared.clone();
        let _worker = thread::Builder::new().name("gallery-finder".into()).spawn(move || {
            loop {
                let (generation, root) = {
                    let mut slots = runner.slots.lock().unwrap_or_else(|p| p.into_inner());
                    loop {
                        if slots.stopped {
                            return;
                        }
                        if let Some(request) = slots.pending.take() {
                            break request;
                        }
                        slots = runner.work.wait(slots).unwrap_or_else(|p| p.into_inner());
                    }
                };
                let cancelled = || runner.generation.load(Ordering::Acquire) != generation;
                let result = FinderIndex::capture(root, cancelled).map(|mut index| {
                    index.epoch = Some((runner.generation.clone(), generation));
                    Arc::new(index)
                });
                let mut slots = runner.slots.lock().unwrap_or_else(|p| p.into_inner());
                if !slots.stopped && !cancelled() {
                    slots.completed = Some(FinderCompletion { generation, result });
                }
            }
        })?;
        Ok(Self { shared })
    }

    pub fn request(&self, root: PathBuf) -> Option<u64> {
        let mut slots = self.shared.slots.lock().unwrap_or_else(|p| p.into_inner());
        if slots.stopped {
            return None;
        }
        let generation = slots.next.checked_add(1)?;
        slots.next = generation;
        self.shared.generation.store(generation, Ordering::Release);
        slots.pending = Some((generation, root));
        slots.completed = None;
        self.shared.work.notify_one();
        Some(generation)
    }

    /// Invalidate any outstanding work on leaving Finder without joining the UI
    /// thread to a filesystem operation.
    pub fn cancel(&self) {
        let mut slots = self.shared.slots.lock().unwrap_or_else(|p| p.into_inner());
        self.shared.generation.store(0, Ordering::Release);
        slots.pending = None;
        slots.completed = None;
    }

    pub fn poll(&self) -> Option<FinderCompletion> {
        self.shared.slots.lock().unwrap_or_else(|p| p.into_inner()).completed.take()
    }
}

impl Drop for FinderWorker {
    fn drop(&mut self) {
        let mut slots = self.shared.slots.lock().unwrap_or_else(|p| p.into_inner());
        self.shared.generation.store(0, Ordering::Release);
        slots.stopped = true;
        slots.pending = None;
        slots.completed = None;
        self.shared.work.notify_one();
        // Worker exits after an outstanding bounded I/O operation returns.
        // Do not block UI on slow/unavailable storage.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::time::{Duration, Instant};

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!("procraft-finder-{}", super::super::fresh_name()));
            fs::create_dir(&p).unwrap();
            Self(fs::canonicalize(p).unwrap())
        }
        fn write(&self, relative: &str, bytes: &[u8]) {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        fn artwork(&self, relative: &str, name: &str, width: u32) {
            self.write(
                &format!("{relative}/{ARTWORK_FILE}"),
                &serde_json::to_vec(&serde_json::json!({
                    "name": name, "turns": 6, "document": {"width": width, "height": 32, "layers": []}
                }))
                .unwrap(),
            );
        }
        fn capture(&self) -> FinderIndex {
            FinderIndex::capture(self.0.clone(), || false).unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn tree(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        fn recurse(root: &Path, at: &Path, result: &mut Vec<(PathBuf, Vec<u8>)>) {
            for entry in fs::read_dir(at).unwrap() {
                let entry = entry.unwrap();
                let path = entry.path();
                let relative = path.strip_prefix(root).unwrap().to_owned();
                let ty = entry.file_type().unwrap();
                if ty.is_dir() {
                    result.push((relative, b"directory".to_vec()));
                    recurse(root, &path, result);
                } else if ty.is_symlink() {
                    result.push((relative, fs::read_link(&path).unwrap().into_os_string().into_encoded_bytes()));
                } else {
                    result.push((relative, fs::read(&path).unwrap()));
                }
            }
        }
        let mut result = Vec::new();
        recurse(root, root, &mut result);
        result.sort();
        result
    }

    #[test]
    fn finder_projects_only_explicit_generated_titles_and_keeps_raw_search_read_only() {
        let f = Fixture::new();
        let raw = crate::DEFAULT_NAME;
        f.artwork("authored", raw, 8);
        f.write(
            "generated/artwork.json",
            &serde_json::to_vec(&serde_json::json!({
                "name":raw, "generated_untitled_name":raw, "document":{"width":16,"height":32}
            }))
            .unwrap(),
        );
        f.write(
            "stale/artwork.json",
            &serde_json::to_vec(&serde_json::json!({
                "name":"模型: {0}", "generated_untitled_name":raw, "document":{"width":24,"height":32}
            }))
            .unwrap(),
        );
        f.write(
            "malformed/artwork.json",
            &serde_json::to_vec(&serde_json::json!({
                "name":raw, "generated_untitled_name":{"kind":"unknown"}, "document":{"width":32,"height":32}
            }))
            .unwrap(),
        );
        let before = tree(&f.0);
        let catalog = crate::i18n::messages_for(&[crate::i18n::language_tag("zh-Hans")]);
        let chinese = catalog[raw];
        assert_eq!(chinese, "未命名作品");
        // Genuine read-only scanning/query, same manifest bytes for each catalog; no global
        // process locale mutation and no writable/sole-owner transfer to this detached index.
        for untitled in [raw, chinese, raw] {
            let index = FinderIndex::capture_with_untitled(f.0.clone(), || false, untitled).unwrap();
            let title = |width| index.rows.iter().find(|r| r.width == width).unwrap().title.as_str();
            assert_eq!(title(8), raw);
            assert_eq!(title(16), untitled);
            assert_eq!(title(24), "模型: {0}");
            assert_eq!(title(32), raw);
            let found = |query: &str| {
                let mut widths = index
                    .query(query, None, FinderSort::GalleryOrder)
                    .unwrap()
                    .into_iter()
                    .map(|i| index.rows[i].width)
                    .collect::<Vec<_>>();
                widths.sort_unstable();
                widths
            };
            assert_eq!(found(raw), [8, 16, 32]);
            assert_eq!(found(chinese), if untitled == chinese { vec![16] } else { vec![] });
            assert_eq!(found("模型: {0}"), [24]);
            assert_eq!(tree(&f.0), before);
        }
    }

    #[test]
    fn native_finder_moves_decoded_display_title_and_preserves_alias_projection_and_bounds() {
        let f = Fixture::new();
        // Include escaped and borrowed JSON strings, missing name, explicit
        // empty name, authored default text, a stale and malformed receipt,
        // an actual differing locale, equal-locale receipt, and decomposed
        // Unicode raw alias. These are the real Header reader and provenance.
        let locale = "Création sans titre";
        let cases = [
            (r#"{"name":"Ink Lab","document":{"width":1,"height":32}}"#, false),
            (r#"{"name":"Ink \u00e9","document":{"width":2,"height":32}}"#, false),
            (r#"{"document":{"width":3,"height":32}}"#, false),
            (r#"{"name":"","document":{"width":4,"height":32}}"#, false),
            (r#"{"name":"Untitled Artwork","document":{"width":5,"height":32}}"#, false),
            (r#"{"name":"Current","generated_untitled_name":"Old","document":{"width":6,"height":32}}"#, false),
            (r#"{"name":"Keep","generated_untitled_name":{},"document":{"width":7,"height":32}}"#, false),
            (
                r#"{"name":"Untitled Artwork","generated_untitled_name":"Untitled Artwork","document":{"width":8,"height":32}}"#,
                true,
            ),
            (
                r#"{"name":"Création sans titre","generated_untitled_name":"Création sans titre","document":{"width":9,"height":32}}"#,
                false,
            ),
            (
                r#"{"name":"CAFE\u0301","generated_untitled_name":"CAFE\u0301","document":{"width":10,"height":32}}"#,
                true,
            ),
        ];
        // Same-artifact old title projection. Independent of the new
        // ownership helper, retain the former normalize/copy/boundary order.
        let former = |raw: &str, generated: bool, default: &str| {
            let title = crate::artwork_title::display_with_default(raw, generated, default).to_owned();
            let mut searchable = finder_key(&title);
            let end = searchable.len();
            if generated && title != raw {
                let alias = finder_key(raw);
                searchable.reserve(1 + alias.len());
                searchable.push(' ');
                searchable.push_str(&alias);
            }
            (title, searchable, end)
        };
        let mut expected = Vec::new();
        let mut old_copies = 0;
        let mut old_bytes = 0;
        let mut new_copies = 0;
        let mut new_bytes = 0;
        TITLE_DISPLAY_COPIES.with(|count| count.set((0, 0)));
        for (i, (json, different)) in cases.into_iter().enumerate() {
            let header: Header = serde_json::from_slice(json.as_bytes()).unwrap();
            let generated = header
                .name
                .as_deref()
                .is_some_and(|raw| crate::artwork_title::generated(raw, header.generated_untitled_name.as_deref()));
            let raw = header.name.unwrap_or_else(|| locale.to_owned());
            let pointer = raw.as_ptr();
            let capacity = raw.capacity();
            // Pinned serde_json delivers a borrowed or copied str to
            // StringVisitor; neither transfers a large parser scratch Vec.
            assert!(capacity <= 4 * raw.len());
            let old = former(&raw, generated, locale);
            assert_eq!(different, old.0 != raw);
            if !old.0.is_empty() {
                old_copies += 1;
                old_bytes += old.0.len();
            }
            if different {
                new_copies += 1;
                new_bytes += old.0.len();
            }
            let projected = project_title(raw, generated, locale, &|| false).unwrap();
            assert_eq!(projected, old);
            if !different {
                assert_eq!(projected.0.as_ptr(), pointer);
                assert_eq!(projected.0.capacity(), capacity);
            }
            expected.push((i as u32 + 1, old));
            f.write(&format!("art-{i}/artwork.json"), json.as_bytes());
        }
        assert_eq!((old_copies, new_copies), (9, 2));
        assert!(old_bytes > new_bytes);
        assert_eq!(TITLE_DISPLAY_COPIES.with(std::cell::Cell::get), (new_copies, new_bytes));

        // Exact actual Scan capture invokes the same ownership helper for
        // every manifest; no second display name on ordinary rows.
        let before = tree(&f.0);
        TITLE_DISPLAY_COPIES.with(|count| count.set((0, 0)));
        let index = FinderIndex::capture_with_untitled(f.0.clone(), || false, locale).unwrap();
        assert_eq!(TITLE_DISPLAY_COPIES.with(std::cell::Cell::get), (new_copies, new_bytes));
        assert_eq!(index.rows().len(), expected.len());
        assert!(!index.coverage().incomplete());
        for (width, (title, key, end)) in expected {
            let row = index.rows().iter().find(|r| r.width == width).unwrap();
            assert_eq!((&row.title, &row.searchable, row.sort_title_end), (&title, &key, end));
        }
        assert_eq!(
            index
                .query("café", None, FinderSort::GalleryOrder)
                .unwrap()
                .iter()
                .map(|&i| index.rows()[i].width)
                .collect::<Vec<_>>(),
            [10]
        );
        assert_eq!(tree(&f.0), before);

        // Repeated ordinary maximum-width names retain the actual input
        // allocation and all key bytes; no display copies in the warm
        // source workload. This is a work-count, not a wall-clock claim.
        let name = "a".repeat(MAX_TITLE);
        TITLE_DISPLAY_COPIES.with(|count| count.set((0, 0)));
        for _ in 0..256 {
            let owned = name.clone();
            let pointer = owned.as_ptr();
            let old = former(&owned, false, locale);
            let actual = project_title(owned, false, locale, &|| false).unwrap();
            assert_eq!(actual, old);
            assert_eq!(actual.0.as_ptr(), pointer);
        }
        assert_eq!(TITLE_DISPLAY_COPIES.with(std::cell::Cell::get), (0, 0));
        assert_eq!(256 * MAX_TITLE, 1_048_576);
        assert_eq!(project_title("a".repeat(MAX_TITLE + 1), false, locale, &|| true), Err(ReadFailure::Limit));
        assert_eq!(project_title("a".into(), true, &"b".repeat(MAX_TITLE + 1), &|| true), Err(ReadFailure::Limit));
        assert_eq!(project_title("a".into(), false, locale, &|| true), Err(ReadFailure::Cancelled));
        assert_eq!(TITLE_DISPLAY_COPIES.with(std::cell::Cell::get), (0, 0));
    }

    #[test]
    fn native_finder_nfc_keys_preserve_authored_titles_aliases_and_exact_stable_source_order() {
        let f = Fixture::new();
        f.artwork("decomposed", "CAFE\u{0301}", 16);
        f.artwork("composed", "Café", 32);
        f.artwork("unaccented", "Cafe", 48);
        f.artwork("greek-decomposed", "\u{0399}\u{0308}\u{0301}", 64);
        f.artwork("greek-composed", "\u{0390}", 80);
        f.artwork("j-caron", "J\u{030C}", 96);
        f.artwork("j-composed", "\u{01F0}", 112);
        f.artwork("stack/leaf", "Leaf", 128);
        f.write("stack/stack.json", br#"{"name":"A\u030A Stack"}"#);
        let raw = "CAFE\u{0301}";
        let display = "J\u{030C}";
        f.write(
            "generated/artwork.json",
            &serde_json::to_vec(&serde_json::json!({
                "name": raw, "generated_untitled_name": raw, "document":{"width":144,"height":32}
            }))
            .unwrap(),
        );
        f.artwork("growth", "Witness:\u{0344}", 160);
        f.artwork("punctuation", "A—B", 176);
        f.write(
            "order.txt",
            b"decomposed\ncomposed\nunaccented\ngreek-decomposed\ngreek-composed\nj-caron\nj-composed\nstack\ngenerated\ngrowth\npunctuation\n",
        );
        let before = tree(&f.0);
        let index = FinderIndex::capture_with_untitled(f.0.clone(), || false, display).unwrap();
        let widths = |text, dimensions, sort| {
            index.query(text, dimensions, sort).unwrap().into_iter().map(|i| index.rows()[i].width).collect::<Vec<_>>()
        };

        assert_eq!(finder_key("ASCII A-B!"), "ascii a-b!");
        assert_eq!(finder_key("CAFÉ"), "café");
        assert_eq!(finder_key(raw), "café");
        assert_eq!(finder_key("\u{0344}"), "\u{0308}\u{0301}");
        assert_eq!(finder_key("\u{0344}").len(), 4); // canonical decomposition grows two bytes to four
        assert_eq!(finder_key(display), "\u{01F0}"); // lowercase then NFC; three bytes contract to two
        assert_eq!(finder_key("\u{0399}\u{0308}\u{0301}"), "\u{0390}");
        assert_eq!(finder_key("\u{0391}\u{0313}\u{0300}\u{0345}"), "\u{1F82}");
        assert_eq!(finder_key("Ａ—Ｂ"), "ａ—ｂ"); // no compatibility folding or punctuation removal

        for equivalent in ["CAFÉ", raw] {
            let source = widths(equivalent, None, FinderSort::GalleryOrder);
            assert_eq!(source, [16, 32, 144]);
            assert_eq!(widths(equivalent, None, FinderSort::Title), source);
            assert_eq!(widths(equivalent, Some((32, 32)), FinderSort::Title), [32]);
        }
        assert_eq!(widths("cafe", None, FinderSort::Title), [48]);
        assert_eq!(widths("\u{0390}", None, FinderSort::Title), [64, 80]);
        assert_eq!(widths("\u{0399}\u{0308}\u{0301}", None, FinderSort::Title), [64, 80]);
        assert_eq!(widths("\u{01F0}", None, FinderSort::Title), [96, 112, 144]);
        assert_eq!(widths(display, None, FinderSort::Title), [96, 112, 144]);
        assert_eq!(widths("Å leaf", None, FinderSort::Title), [128]);
        assert_eq!(widths("A\u{030A} LEAF", None, FinderSort::Title), [128]);
        assert_eq!(widths("Witness:\u{0344}", None, FinderSort::Title), [160]);
        assert_eq!(widths("witness:\u{0308}\u{0301}", None, FinderSort::Title), [160]);
        assert_eq!(widths("a—b", None, FinderSort::Title), [176]);
        assert!(widths("a-b", None, FinderSort::Title).is_empty());
        let row = |width| index.rows().iter().find(|row| row.width == width).unwrap();
        assert_eq!(row(16).title, raw);
        assert_eq!(row(32).title, "Café");
        assert_eq!(row(128).stack_title(), Some("A\u{030A} Stack"));
        assert_eq!(row(144).title, display);
        assert_eq!(row(144).sort_title(), "\u{01F0}");
        assert_eq!(row(144).sort_title_end, 2);
        assert_eq!(row(144).searchable, "\u{01F0} café");
        assert_eq!(row(160).title, "Witness:\u{0344}");
        assert_eq!(tree(&f.0), before);
    }

    #[test]
    fn native_finder_saved_name_explanation_requires_an_exclusive_normalized_query_word() {
        let f = Fixture::new();
        let en = crate::DEFAULT_NAME;
        let catalog = crate::i18n::messages_for(&["fr".into()]);
        let fr = catalog[en];
        assert_eq!(fr, "Création sans titre");
        let generated = |dir: &str, raw: &str, width: u32| {
            f.write(
                &format!("{dir}/artwork.json"),
                &serde_json::to_vec(&serde_json::json!({
                    "name": raw, "generated_untitled_name": raw, "document": {"width": width, "height":32}
                }))
                .unwrap(),
            );
        };
        generated("generated-en", en, 16);
        generated("en-stack/leaf", en, 32);
        f.write("en-stack/stack.json", br#"{"name":"Untitled Caf\u00e9"}"#);
        f.artwork("authored-en", en, 48);
        generated("accent-raw", "CAFE\u{0301}", 64);
        generated("accent-stack/leaf", "CAFE\u{0301}", 80);
        f.write("accent-stack/stack.json", br#"{"name":"Caf\u00e9 stack"}"#);
        f.artwork("accent-display", "Café", 96);
        f.write("order.txt", b"generated-en\nen-stack\nauthored-en\naccent-raw\naccent-stack\naccent-display\n");
        let before = tree(&f.0);
        let index = FinderIndex::capture_with_untitled(f.0.clone(), || false, fr).unwrap();
        let foreign = FinderIndex::capture_with_untitled(f.0.clone(), || false, fr).unwrap();
        let row = |width| index.rows().iter().position(|row| row.width == width).unwrap();
        let check = |query: &str, expected: &[(u32, &[&str])]| {
            for sort in [FinderSort::GalleryOrder, FinderSort::MostRecent, FinderSort::Title] {
                let result =
                    index.query_filtered_with_saved_names_cancellable(query, None, None, sort, || false).unwrap();
                assert_eq!(result.rows(), index.query(query, None, sort).unwrap().as_slice());
                let (rows, saved) = result.into_parts();
                let mut widths = rows.iter().map(|&i| index.rows()[i].width).collect::<Vec<_>>();
                widths.sort_unstable();
                let mut expected_widths = expected.iter().map(|&(width, _)| width).collect::<Vec<_>>();
                expected_widths.sort_unstable();
                assert_eq!(widths, expected_widths);
                for &(width, terms) in expected {
                    let at = row(width);
                    let found = saved
                        .as_ref()
                        .and_then(|m| m.terms(&index, at))
                        .map(|m| m.iter().collect::<Vec<_>>())
                        .unwrap_or_default();
                    assert_eq!(found, terms, "query {query}, width {width}");
                    assert!(saved.as_ref().and_then(|m| m.terms(&foreign, at)).is_none());
                }
                for at in 0..index.rows().len() {
                    if !rows.contains(&at) {
                        assert!(saved.as_ref().and_then(|m| m.terms(&index, at)).is_none());
                    }
                }
            }
        };
        check("UNTITLED", &[(16, &["untitled"]), (32, &[]), (48, &[])]);
        check("ARTWORK untitled ARTWORK", &[(16, &["artwork", "untitled"]), (32, &["artwork"]), (48, &[])]);
        check("CRE\u{0301}ATION", &[(16, &[]), (32, &[]), (64, &[]), (80, &[])]);
        check("CAFÉ", &[(32, &[]), (64, &["café"]), (80, &[]), (96, &[])]);
        check("CAFE\u{0301}", &[(32, &[]), (64, &["café"]), (80, &[]), (96, &[])]);
        check("CRE\u{0301}ATION artwork", &[(16, &["artwork"]), (32, &["artwork"])]);
        check("not-present", &[]);
        let result = index
            .query_filtered_with_saved_names_cancellable(
                "untitled artwork",
                Some((32, 32)),
                FinderPrintSize::from_hundredths_mm(2540, 2540, 32),
                FinderSort::GalleryOrder,
                || false,
            )
            .unwrap();
        assert_eq!(result.rows(), &[row(32)]);
        let (_, saved) = result.into_parts();
        let saved = saved.unwrap();
        assert_eq!(saved.terms(&index, row(32)).unwrap().iter().collect::<Vec<_>>(), ["artwork"]);
        assert!(saved.terms(&index, row(16)).is_none());

        // When the actual captured locale already displays the saved name,
        // neither a generated nor an authored English title needs an alias.
        let same = FinderIndex::capture_with_untitled(f.0.clone(), || false, en).unwrap();
        let (_, matches) = same
            .query_filtered_with_saved_names_cancellable("untitled artwork", None, None, FinderSort::Title, || false)
            .unwrap()
            .into_parts();
        assert!(matches.is_none());
        let mut retired = FinderIndex::capture_with_untitled(f.0.clone(), || false, fr).unwrap();
        let epoch = Arc::new(AtomicU64::new(8));
        retired.epoch = Some((epoch.clone(), 8));
        let (_, matches) = retired
            .query_filtered_with_saved_names_cancellable("artwork", None, None, FinderSort::Title, || false)
            .unwrap()
            .into_parts();
        let at = retired.rows().iter().position(|row| row.width == 16).unwrap();
        let matches = matches.unwrap();
        assert!(matches.terms(&retired, at).is_some());
        epoch.store(9, Ordering::Release);
        assert!(matches.terms(&retired, at).is_none());
        assert!(matches!(
            retired.query_filtered_with_saved_names_cancellable("artwork", None, None, FinderSort::Title, || true),
            Err(FinderError::Cancelled)
        ));
        assert_eq!(tree(&f.0), before);
    }

    #[test]
    fn native_finder_saved_name_query_reuses_proven_combined_hits_without_rechecking_parent_or_alias() {
        let f = Fixture::new();
        let locale = "Création sans titre";
        let generated = |dir: &str, raw: &str, width| {
            f.write(
                &format!("{dir}/artwork.json"),
                &serde_json::to_vec(&serde_json::json!({
                    "name":raw, "generated_untitled_name":raw, "document":{"width":width,"height":32}
                }))
                .unwrap(),
            );
        };
        generated("generated", "Untitled Artwork", 16);
        generated("stack/leaf", "Untitled Artwork", 32);
        f.write("stack/stack.json", br#"{"name":"Untitled Caf\u00e9 library"}"#);
        f.artwork("authored", "Untitled Artwork", 48);
        generated("accent-root", "CAFE\u{0301} Σ", 64);
        generated("accent-stack/leaf", "CAFE\u{0301} Σ", 80);
        f.write("accent-stack/stack.json", br#"{"name":"Caf\u00e9 parent"}"#);
        generated("same-locale", locale, 96);
        let many = (0..32).map(|i| format!("word{i:02}")).collect::<Vec<_>>().join(" ");
        generated("many", &many, 128);
        f.write("order.txt", b"generated\nstack\nauthored\naccent-root\naccent-stack\nsame-locale\nmany\n");
        let before = tree(&f.0);
        let index = FinderIndex::capture_with_untitled(f.0.clone(), || false, locale).unwrap();

        // Independent same-artifact literal former rich membership and
        // explanation. Instrument only rows with actual saved-name aliases,
        // just as the new owner does, and retain exact first-match sorting.
        let former = |text: &str, dimensions: Option<(u32, u32)>, print: Option<FinderPrintSize>, sort: FinderSort| {
            let key = finder_key(text);
            let mut words: Vec<_> = key.split_whitespace().collect();
            words.sort_unstable();
            words.dedup();
            let mut work = [0; 4];
            let mut matches = Vec::new();
            let mut masks = Vec::new();
            for (at, row) in index.rows().iter().enumerate() {
                let parent = row.identity.stack.as_ref().map_or("", |s| s.searchable.as_str());
                let alias = row.saved_name_alias();
                let mut contains = |value: &str, word: &str, part: usize| {
                    if alias.is_some() {
                        work[part] += 1;
                    }
                    value.contains(word)
                };
                if dimensions.is_none_or(|d| row.print_dimensions_known && d == (row.width, row.height))
                    && print.is_none_or(|minimum| minimum.matches(row))
                    && words.iter().all(|word| contains(&row.searchable, word, 0) || contains(parent, word, 2))
                {
                    matches.push(at);
                    if let Some(alias) = alias {
                        let mask = words.iter().enumerate().fold(0u32, |mask, (i, &word)| {
                            if !contains(row.sort_title(), word, 1)
                                && !contains(parent, word, 2)
                                && contains(alias, word, 3)
                            {
                                mask | (1u32 << i)
                            } else {
                                mask
                            }
                        });
                        if mask != 0 {
                            masks.push((at, mask));
                        }
                    }
                }
            }
            match sort {
                FinderSort::GalleryOrder => {}
                FinderSort::MostRecent => matches.sort_by_key(|&i| Reverse(index.rows()[i].modified_ms)),
                FinderSort::Title => {
                    matches.sort_by(|&a, &b| index.rows()[a].sort_title().cmp(index.rows()[b].sort_title()))
                }
            }
            (matches, words.into_iter().map(str::to_owned).collect::<Vec<_>>(), masks, work)
        };
        let compare = |text, dimensions, print, sort| {
            let (expected, words, masks, old) = former(text, dimensions, print, sort);
            ALIAS_QUERY_WORD_WORK.with(|work| work.set([0; 4]));
            let actual =
                index.query_filtered_with_saved_names_cancellable(text, dimensions, print, sort, || false).unwrap();
            let work = ALIAS_QUERY_WORD_WORK.with(std::cell::Cell::get);
            assert_eq!(actual.rows(), expected.as_slice());
            assert_eq!(
                actual.rows(),
                index.query_filtered_cancellable(text, dimensions, print, sort, || false).unwrap().as_slice()
            );
            assert_eq!(old[0], work[0], "same original combined membership probes");
            assert!(work[1] <= old[1] && work[2] <= old[2]);
            assert_eq!(work[3], 0, "no second alias search");
            let (rows, saved) = actual.into_parts();
            assert_eq!(rows, expected);
            if masks.is_empty() {
                assert!(saved.is_none());
            } else {
                let saved = saved.unwrap();
                assert_eq!(saved.words, words);
                assert_eq!(saved.masks, masks);
                assert!(Arc::ptr_eq(&saved.owner, &index.token));
                for (row, mask) in masks {
                    assert_eq!(
                        saved.terms(&index, row).unwrap().iter().collect::<Vec<_>>(),
                        words
                            .iter()
                            .enumerate()
                            .filter_map(|(i, w)| (mask & (1 << i) != 0).then_some(w.as_str()))
                            .collect::<Vec<_>>()
                    );
                }
            }
            (old, work)
        };
        let print = FinderPrintSize::from_hundredths_mm(2540, 2540, 32);
        for text in [
            "",
            "untitled ARTWORK",
            "library",
            "titre",
            "création library artwork",
            "artwork zzz",
            "titreuntitled",
            "titre\u{2003}untitled",
            "CRE\u{0301}ATION",
            "CAFE\u{0301}\u{2003}Σ",
            "café",
            "parent",
            "untitled\u{00a0}artwork artwork",
            many.as_str(),
        ] {
            for sort in [FinderSort::GalleryOrder, FinderSort::MostRecent, FinderSort::Title] {
                for dimensions in [None, Some((16, 32)), Some((32, 32)), Some((128, 32))] {
                    compare(text, dimensions, None, sort);
                    compare(text, dimensions, print, sort);
                }
            }
        }

        // Concrete isolated native rows make the actual work difference
        // discriminating: parent-only, alias-only, display and rejected
        // rows. No extra membership substring probes on an eventual miss.
        let stack = Some((32, 32));
        assert_eq!(compare("library", stack, None, FinderSort::GalleryOrder), ([1, 1, 2, 0], [1, 0, 1, 0]));
        assert_eq!(compare("artwork", stack, None, FinderSort::GalleryOrder), ([1, 1, 1, 1], [1, 1, 1, 0]));
        assert_eq!(compare("titre", stack, None, FinderSort::GalleryOrder), ([1, 1, 0, 0], [1, 1, 0, 0]));
        assert_eq!(compare("artwork zzz", stack, None, FinderSort::GalleryOrder), ([2, 0, 1, 0], [2, 0, 1, 0]));
        assert_eq!(
            compare(&many, Some((128, 32)), None, FinderSort::GalleryOrder),
            ([32, 32, 32, 32], [32, 32, 32, 0])
        );
        let all = index
            .query_filtered_with_saved_names_cancellable(&many, Some((128, 32)), None, FinderSort::GalleryOrder, || {
                false
            })
            .unwrap();
        assert_eq!(all.rows().len(), 1);
        let (rows, saved) = all.into_parts();
        assert_eq!(saved.unwrap().masks, [(rows[0], u32::MAX)]);
        assert!(matches!(
            index.query_filtered_with_saved_names_cancellable(
                &format!("{many} additional"),
                None,
                None,
                FinderSort::Title,
                || false
            ),
            Err(FinderError::QueryTooLong)
        ));
        let checks = std::cell::Cell::new(0);
        assert!(matches!(
            index.query_filtered_with_saved_names_cancellable("artwork", None, None, FinderSort::Title, || {
                checks.set(checks.get() + 1);
                checks.get() == 2
            }),
            Err(FinderError::Cancelled)
        ));
        assert_eq!(tree(&f.0), before);
    }

    #[test]
    fn native_finder_nfc_exact_normalized_key_budget_admits_only_complete_row() {
        let f = Fixture::new();
        let raw = "\u{0344}".repeat(256); // 512 raw bytes; 1,024 after NFC.
        let display = "J\u{030C}".repeat(64); // 192 raw bytes; 128 after lowercase/NFC.
        let stack_title = "\u{0399}\u{0308}\u{0301}".repeat(32); // 192 raw bytes; 64 normalized.
        f.write(
            "stack/leaf/artwork.json",
            &serde_json::to_vec(&serde_json::json!({
                "name":raw, "generated_untitled_name":raw, "document":{"width":32,"height":32}
            }))
            .unwrap(),
        );
        f.write("stack/stack.json", &serde_json::to_vec(&serde_json::json!({"name": stack_title})).unwrap());
        let before = tree(&f.0);
        let dir = open_root(&f.0.join("stack")).unwrap();

        // Independently literal expected final normalized bytes, not an
        // invocation of the implementation of finder_key being tested.
        let expected_title_key = "\u{01F0}".repeat(64);
        let expected_alias = "\u{0308}\u{0301}".repeat(256);
        let expected_search = format!("{expected_title_key} {expected_alias}");
        let expected_stack = "\u{0390}".repeat(32);
        assert_eq!(
            (display.len(), expected_title_key.len(), expected_alias.len(), expected_stack.len()),
            (192, 128, 1024, 64)
        );
        let charge = 768
            + 4 * ("leaf".len()
                + display.len()
                + expected_search.len()
                + "stack".len()
                + stack_title.len()
                + expected_stack.len());
        assert_eq!(charge, 7208);
        let never_cancel = || false;
        let scan = |used| Scan {
            cancelled: &never_cancel,
            untitled: &display,
            coverage: FinderCoverage::default(),
            remaining: MAX_READ,
            used,
            count: 0,
        };
        let mut exact = scan(MAX_RETAINED - charge);
        let entry = exact.stack(&dir, "stack").unwrap();
        assert_eq!(entry.rows.len(), 1);
        let row = &entry.rows[0];
        assert_eq!(row.title, display);
        assert_eq!(row.sort_title(), expected_title_key);
        assert_eq!(row.sort_title_end, 128);
        assert_eq!(row.searchable, expected_search);
        let stack = row.identity.stack.as_ref().unwrap();
        assert_eq!(stack.title, stack_title);
        assert_eq!(stack.searchable, expected_stack);
        assert_eq!(exact.used, MAX_RETAINED);
        assert_eq!(exact.count, 1);

        let mut short = scan(MAX_RETAINED - charge + 1);
        let refused = short.stack(&dir, "stack").unwrap();
        assert!(refused.rows.is_empty());
        assert_eq!(short.count, 0);
        assert_eq!(short.used, MAX_RETAINED - charge + 1);
        assert!(short.coverage.budget_limited);
        assert_eq!(tree(&f.0), before);
    }

    #[test]
    fn finder_title_sort_uses_displayed_title_not_localized_search_alias_and_keeps_stable_ties() {
        let f = Fixture::new();
        let english = crate::DEFAULT_NAME;
        let catalog = crate::i18n::messages_for(&[crate::i18n::language_tag("zh-Hans")]);
        let chinese = catalog[english];
        assert_eq!(chinese, "未命名作品");
        for (dir, raw, width) in [("generated-cjk", chinese, 8), ("generated-en", english, 16)] {
            f.write(
                &format!("{dir}/artwork.json"),
                &serde_json::to_vec(&serde_json::json!({
                    "name":raw, "generated_untitled_name":raw,
                    "document":{"width":width,"height":32}
                }))
                .unwrap(),
            );
        }
        f.artwork("authored-cjk", chinese, 24);
        f.artwork("authored-en", english, 32);
        f.artwork("authored-case", &english.to_uppercase(), 40);
        f.artwork("prefix-en", &format!("{english} suffix"), 48);
        f.artwork("prefix-cjk", &format!("{chinese} 额外"), 56);
        // U+0130 lowercases to i plus combining dot (three UTF-8 bytes,
        // not the original two). A title prefix is measured after folding.
        f.artwork("expanded", "İ", 64);
        f.write(
            "order.txt",
            b"generated-cjk\ngenerated-en\nauthored-cjk\nauthored-en\nauthored-case\nprefix-en\nprefix-cjk\nexpanded\n",
        );
        let before = tree(&f.0);

        for (untitled, expected, expected_raw_en, expected_raw_cjk) in [
            (english, [64, 8, 16, 32, 40, 48, 24, 56], vec![8, 16, 32, 40, 48], vec![8, 24, 56]),
            (chinese, [64, 32, 40, 48, 8, 16, 24, 56], vec![16, 32, 40, 48], vec![8, 16, 24, 56]),
        ] {
            let index = FinderIndex::capture_with_untitled(f.0.clone(), || false, untitled).unwrap();
            let widths = |query, sort| {
                index.query(query, None, sort).unwrap().into_iter().map(|i| index.rows()[i].width).collect::<Vec<_>>()
            };
            assert_eq!(widths("", FinderSort::GalleryOrder), [8, 16, 24, 32, 40, 48, 56, 64]);
            assert_eq!(widths("", FinderSort::Title), expected);

            // Each locale continues to search both the actual stored
            // alias and its displayed title, in the same Gallery order.
            assert_eq!(widths(english, FinderSort::GalleryOrder), expected_raw_en);
            assert_eq!(widths(chinese, FinderSort::GalleryOrder), expected_raw_cjk);
            for (query, matched) in [(english, expected_raw_en), (chinese, expected_raw_cjk)] {
                let sorted: Vec<_> = expected.into_iter().filter(|w| matched.contains(w)).collect();
                assert_eq!(widths(query, FinderSort::Title), sorted);
            }
            assert_eq!(index.rows().last().unwrap().sort_title(), "i\u{307}");
            assert_eq!(tree(&f.0), before);
        }
    }

    #[test]
    fn finder_exact_dimensions_refuse_wrapped_and_unknown_metadata_without_hiding_browse_rows() {
        let f = Fixture::new();
        let sources = [
            ("exact", serde_json::json!({"width":64,"height":32})),
            ("wide", serde_json::json!({"width":4294967360_u64,"height":32})),
            ("tall", serde_json::json!({"width":64,"height":4294967328_u64})),
            ("zero", serde_json::json!({"width":0,"height":32})),
            ("unknown", serde_json::json!({"height":32})),
            ("maximum", serde_json::json!({"width":u32::MAX,"height":u32::MAX})),
        ];
        for (name, document) in sources {
            f.write(
                &format!("{name}/{ARTWORK_FILE}"),
                &serde_json::to_vec(&serde_json::json!({"name":name,"document":document})).unwrap(),
            );
        }
        f.write("order.txt", b"exact\nwide\ntall\nzero\nunknown\nmaximum\n");
        let before = tree(&f.0);
        let index = f.capture();
        assert_eq!(index.rows.len(), 6);
        assert_eq!(index.query("", None, FinderSort::GalleryOrder).unwrap(), [0, 1, 2, 3, 4, 5]);
        assert_eq!(index.rows[1].width, 64);
        assert_eq!(index.rows[2].height, 32);
        assert_eq!(index.query("", Some((64, 32)), FinderSort::GalleryOrder).unwrap(), [0]);
        assert!(index.query("", Some((0, 32)), FinderSort::GalleryOrder).unwrap().is_empty());
        assert_eq!(index.query("", Some((u32::MAX, u32::MAX)), FinderSort::GalleryOrder).unwrap(), [5]);
        assert_eq!(tree(&f.0), before);
    }

    #[test]
    fn native_finder_query_cancellation_bounds_scan_skips_sort_and_keeps_exact_order() {
        let f = Fixture::new();
        for n in 0..160 {
            let title = match n % 4 {
                0 => "Ink",
                1 => "ink",
                2 => "Ink Lab",
                _ => "Oil",
            };
            f.artwork(&format!("art-{n:03}"), title, if n % 2 == 0 { 16 } else { 32 });
        }
        let before = tree(&f.0);
        let mut index = f.capture();
        assert_eq!(index.rows.len(), 160);
        for (n, row) in index.rows.iter_mut().enumerate() {
            row.modified_ms = [i64::MIN, 0, i64::MAX][n % 3];
        }
        let epoch = Arc::new(AtomicU64::new(1));
        index.epoch = Some((epoch.clone(), 1));
        // Same old stable filtering/sort algorithm on this exact index,
        // including equal case-folded titles and tied modification times.
        let prior = |text: &str, dimensions: Option<(u32, u32)>, sort: FinderSort| {
            let key = finder_key(text);
            let mut words: Vec<_> = key.split_whitespace().collect();
            words.sort_unstable();
            words.dedup();
            let mut matches: Vec<_> = index
                .rows
                .iter()
                .enumerate()
                .filter_map(|(i, row)| {
                    let stack = row.identity.stack.as_ref().map_or("", |s| s.searchable.as_str());
                    (dimensions.is_none_or(|d| d == (row.width, row.height))
                        && words.iter().all(|word| row.searchable.contains(*word) || stack.contains(*word)))
                    .then_some(i)
                })
                .collect();
            match sort {
                FinderSort::GalleryOrder => {}
                FinderSort::MostRecent => matches.sort_by_key(|&i| Reverse(index.rows[i].modified_ms)),
                FinderSort::Title => {
                    matches.sort_by(|&a, &b| index.rows[a].sort_title().cmp(index.rows[b].sort_title()))
                }
            }
            matches
        };
        for sort in [FinderSort::GalleryOrder, FinderSort::MostRecent, FinderSort::Title] {
            for (text, dimensions) in [("", None), ("INK ink", None), ("ink", Some((16, 32))), ("not there", None)] {
                QUERY_WORK.with(|w| w.set((0, 0, 0)));
                assert_eq!(
                    index.query_cancellable(text, dimensions, sort, || false).unwrap(),
                    prior(text, dimensions, sort)
                );
                assert_eq!(
                    QUERY_WORK.with(std::cell::Cell::get),
                    (160, 5, usize::from(sort != FinderSort::GalleryOrder))
                );
            }
        }
        for (cancel_on, expected) in [(1, (0, 1, 0)), (2, (64, 2, 0)), (4, (160, 4, 0)), (5, (160, 5, 1))] {
            let checks = std::cell::Cell::new(0);
            let cancelled = || {
                checks.set(checks.get() + 1);
                checks.get() == cancel_on
            };
            QUERY_WORK.with(|w| w.set((0, 0, 0)));
            assert_eq!(index.query_cancellable("", None, FinderSort::Title, cancelled), Err(FinderError::Cancelled));
            assert_eq!(QUERY_WORK.with(std::cell::Cell::get), expected);
        }
        // A surviving current query is still valid after the canceled ones.
        assert_eq!(index.query("ink", None, FinderSort::Title).unwrap(), prior("ink", None, FinderSort::Title));
        let checks = std::cell::Cell::new(0);
        QUERY_WORK.with(|w| w.set((0, 0, 0)));
        assert_eq!(
            index.query_cancellable("", None, FinderSort::Title, || {
                checks.set(checks.get() + 1);
                if checks.get() == 2 {
                    epoch.store(2, Ordering::Release);
                }
                false
            }),
            Err(FinderError::StaleSelection)
        );
        assert_eq!(QUERY_WORK.with(std::cell::Cell::get), (64, 2, 0));
        assert!(!index.is_current());
        assert_eq!(tree(&f.0), before);
        // A refresh at the final check must discard even a fully sorted result.
        index.epoch = Some((epoch.clone(), 2));
        let checks = std::cell::Cell::new(0);
        QUERY_WORK.with(|w| w.set((0, 0, 0)));
        assert_eq!(
            index.query_cancellable("", None, FinderSort::MostRecent, || {
                checks.set(checks.get() + 1);
                if checks.get() == 5 {
                    epoch.store(3, Ordering::Release);
                }
                false
            }),
            Err(FinderError::StaleSelection)
        );
        assert_eq!(QUERY_WORK.with(std::cell::Cell::get), (160, 5, 1));
        println!("FINDER_QUERY_COOPERATIVE_SCAN_WORK_EXECUTED");
    }

    #[test]
    fn native_finder_minimum_print_size_exact_ceil_saved_orientation_and_threshold() {
        let p = FinderPrintSize::from_hundredths_mm(21_000, 29_700, 300).unwrap();
        assert_eq!(p.minimum_pixels(), (2481, 3508));
        assert_eq!(FinderPrintSize::from_hundredths_mm(2540, 2541, 1).unwrap().minimum_pixels(), (1, 2));
        assert_eq!(FinderPrintSize::from_hundredths_mm(1, 1, 1).unwrap().minimum_pixels(), (1, 1));
        assert_eq!(
            FinderPrintSize::from_hundredths_mm(u32::MAX, u32::MAX, 2540).unwrap().minimum_pixels(),
            (u32::MAX, u32::MAX)
        );
        for (w, h, ppi) in [(0, 1, 1), (1, 0, 1), (1, 1, 0), (u32::MAX, 1, 2541), (u32::MAX, u32::MAX, u32::MAX)] {
            assert!(FinderPrintSize::from_hundredths_mm(w, h, ppi).is_none());
        }

        let f = Fixture::new();
        for (title, width, height, turns) in [
            ("Exact", 2481_u64, 3508_u64, 0),
            ("Even", 2481, 3508, 2),
            ("Odd", 3508, 2481, 1),
            ("Odd again", 3508, 2481, 7),
            ("Larger", 2482, 3509, 0),
            ("Width short", 2480, 3508, 0),
            ("Height short", 2481, 3507, 0),
            ("Rotated short", 3507, 2481, 3),
            ("Wrong orientation", 3508, 2481, 0),
            ("Wrong turn", 2481, 3508, 3),
            ("Malformed wrap", 2481 + (1_u64 << 32), 3508, 0),
            ("Unknown height", 2481, 0, 0),
        ] {
            f.write(
                &format!("{title}/{ARTWORK_FILE}"),
                &serde_json::to_vec(&serde_json::json!({"name":title, "turns":turns,
                    "document":{"width":width,"height":height}}))
                .unwrap(),
            );
        }
        let before = tree(&f.0);
        let index = f.capture();
        assert_eq!(index.rows().len(), 12);
        let matching = |text, exact, minimum, sort| {
            index.query_filtered_cancellable(text, exact, minimum, sort, || false).unwrap()
        };
        let titles =
            |matches: Vec<usize>| matches.into_iter().map(|i| index.rows()[i].title.as_str()).collect::<Vec<_>>();
        assert_eq!(
            titles(matching("", None, Some(p), FinderSort::Title)),
            ["Even", "Exact", "Larger", "Odd", "Odd again"]
        );
        assert_eq!(titles(matching("odd", None, Some(p), FinderSort::Title)), ["Odd", "Odd again"]);
        assert_eq!(titles(matching("", Some((3508, 2481)), Some(p), FinderSort::Title)), ["Odd", "Odd again"]);
        assert_eq!(titles(matching("", Some((2481, 3508)), Some(p), FinderSort::Title)), ["Even", "Exact"]);
        for sort in [FinderSort::GalleryOrder, FinderSort::MostRecent, FinderSort::Title] {
            assert_eq!(
                matching("", Some((2481, 3508)), None, sort),
                index.query("", Some((2481, 3508)), sort).unwrap()
            );
            let previous = index.query("", None, sort).unwrap();
            let expected = previous
                .into_iter()
                .filter(|&i| {
                    matches!(index.rows()[i].title.as_str(), "Even" | "Exact" | "Larger" | "Odd" | "Odd again")
                })
                .collect::<Vec<_>>();
            assert_eq!(matching("", None, Some(p), sort), expected);
        }
        assert_eq!(
            index.query_filtered_cancellable("", None, Some(p), FinderSort::Title, || true),
            Err(FinderError::Cancelled)
        );
        assert_eq!(tree(&f.0), before);
    }

    #[test]
    fn native_finder_large_saved_root_and_stack_order_matches_gallery_reader_without_writes() {
        let f = Fixture::new();
        f.artwork("root-a", "A", 8);
        f.artwork("root-b", "B", 16);
        f.artwork("stack/leaf-a", "A", 32);
        f.artwork("stack/leaf-b", "B", 64);
        f.artwork("new", "New", 99);
        f.write("stack/stack.json", br#"{"name":"A stack"}"#);

        // 28,340 distinct UUID-length historical names alone exceed the
        // former 1 MiB Finder cap, although the ordinary Gallery accepts
        // this order. Keep the fixture small on disk: only five current
        // artwork members need manifests, not 28,340 temporary directories.
        let mut historical = String::new();
        for i in 0..28_340 {
            use std::fmt::Write as _;
            writeln!(historical, "{i:08x}-0000-4000-8000-000000000000").unwrap();
        }
        assert_eq!(historical.len(), 1_048_580);
        let root_order = format!("{historical}root-b\nstack\nroot-a\nroot-b\n");
        let stack_order = format!("{historical}leaf-b\nleaf-a\nleaf-b\n");
        f.write(ORDER_FILE, root_order.as_bytes());
        f.write("stack/order.txt", stack_order.as_bytes());

        // The actual ordinary Gallery parser and stable arrange function,
        // not a second Finder implementation, decide visible saved order.
        let saved = super::super::listing_saved_order(&f.0).unwrap();
        let children = super::super::listing_saved_order(&f.0.join("stack")).unwrap();
        let present = |names: &[&str]| names.iter().map(|&n| (n.to_owned(), 0)).collect::<Vec<_>>();
        assert_eq!(
            super::super::arrange(&present(&["root-a", "root-b", "stack", "new"]), &saved),
            ["new", "root-b", "stack", "root-a"]
        );
        assert_eq!(super::super::arrange(&present(&["leaf-a", "leaf-b"]), &children), ["leaf-b", "leaf-a"]);
        let before = tree(&f.0);
        let root_stamp = Stamp::from(&fs::metadata(f.0.join(ORDER_FILE)).unwrap());
        let child_stamp = Stamp::from(&fs::metadata(f.0.join("stack/order.txt")).unwrap());

        let index = f.capture();
        assert!(!index.coverage().incomplete());
        assert!(!index.coverage().order_incomplete);
        assert_eq!(index.coverage().omitted, 0);
        assert_eq!(index.rows().iter().map(|r| r.width).collect::<Vec<_>>(), [99, 16, 64, 32, 8]);
        assert_eq!(index.query("", None, FinderSort::GalleryOrder).unwrap(), [0, 1, 2, 3, 4]);
        assert_eq!(tree(&f.0), before);
        assert_eq!(Stamp::from(&fs::metadata(f.0.join(ORDER_FILE)).unwrap()), root_stamp);
        assert_eq!(Stamp::from(&fs::metadata(f.0.join("stack/order.txt")).unwrap()), child_stamp);
    }

    #[test]
    fn native_finder_order_shared_file_cap_and_total_budget_refusal_keep_all_rows() {
        let f = Fixture::new();
        f.artwork("a", "A", 8);
        f.artwork("b", "B", 16);
        // An unavailable saved order has an observable different fallback.
        for (name, secs) in [("a", 1_700_000_200), ("b", 1_700_000_100)] {
            fs::OpenOptions::new()
                .write(true)
                .open(f.0.join(name).join(ARTWORK_FILE))
                .unwrap()
                .set_times(fs::FileTimes::new().set_modified(std::time::UNIX_EPOCH + Duration::from_secs(secs)))
                .unwrap();
        }
        assert_eq!(MAX_ORDER_BYTES, 16 * 1024 * 1024);
        let tail = b"b\r\na\nb\n";
        let line = b"00000000-0000-4000-8000-000000000000\n";
        let mut order = Vec::with_capacity(MAX_ORDER_BYTES + 1);
        while order.len() + line.len() <= MAX_ORDER_BYTES - tail.len() {
            order.extend_from_slice(line);
        }
        order.resize(MAX_ORDER_BYTES - tail.len(), b'\n');
        order.extend_from_slice(tail);
        assert_eq!(order.len(), MAX_ORDER_BYTES);
        f.write(ORDER_FILE, &order);
        assert!(super::super::listing_saved_order(&f.0).is_some());
        let bytes_of_manifest = ["a", "b"]
            .into_iter()
            .map(|n| fs::metadata(f.0.join(n).join(ARTWORK_FILE)).unwrap().len() as usize)
            .sum::<usize>();
        let widths = |index: &FinderIndex| index.rows().iter().map(|r| r.width).collect::<Vec<_>>();
        let before = tree(&f.0);
        let order_stamp = Stamp::from(&fs::metadata(f.0.join(ORDER_FILE)).unwrap());

        let exact = f.capture();
        assert_eq!(widths(&exact), [16, 8]);
        assert_eq!(exact.coverage().bytes_read, bytes_of_manifest + MAX_ORDER_BYTES);
        assert!(!exact.coverage().incomplete());
        assert_eq!(tree(&f.0), before);
        assert_eq!(Stamp::from(&fs::metadata(f.0.join(ORDER_FILE)).unwrap()), order_stamp);

        // Exercise the actual scan's aggregate budget, not a made-up
        // larger per-file read budget. A one-byte-short remaining receipt
        // refuses the entire order before reading it, retaining both rows.
        let live = || false;
        let available = bytes_of_manifest + MAX_ORDER_BYTES - 1;
        let mut scan = Scan {
            cancelled: &live,
            untitled: "Untitled",
            coverage: FinderCoverage::default(),
            remaining: available,
            used: 0,
            count: 0,
        };
        let dir = open_root(&f.0).unwrap();
        let entries = scan.enumerate(&dir, None);
        assert_eq!(entries.iter().map(|e| e.component.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(scan.remaining, MAX_ORDER_BYTES - 1);
        assert!(scan.coverage.budget_limited && scan.coverage.order_incomplete);
        assert_eq!(scan.coverage.omitted, 0);
        assert_eq!(tree(&f.0), before);
        drop(before);

        order.push(b'\n');
        f.write(ORDER_FILE, &order);
        assert!(super::super::listing_saved_order(&f.0).is_none());
        let before = tree(&f.0);
        let order_stamp = Stamp::from(&fs::metadata(f.0.join(ORDER_FILE)).unwrap());
        let over = f.capture();
        assert_eq!(widths(&over), [8, 16]);
        assert_eq!(over.coverage().bytes_read, bytes_of_manifest);
        assert!(over.coverage().budget_limited && over.coverage().order_incomplete);
        assert!(over.coverage().incomplete());
        assert_eq!(over.coverage().omitted, 0);
        assert_eq!(tree(&f.0), before);
        assert_eq!(Stamp::from(&fs::metadata(f.0.join(ORDER_FILE)).unwrap()), order_stamp);

        // Malformed existing metadata is not a missing order. It must not
        // report missing artwork rows or the resource-limit reason.
        f.write(ORDER_FILE, b"b\n\xffa\n");
        let before = tree(&f.0);
        let malformed = f.capture();
        assert_eq!(widths(&malformed), [8, 16]);
        assert!(malformed.coverage().incomplete());
        assert!(malformed.coverage().order_incomplete);
        assert!(!malformed.coverage().budget_limited);
        assert_eq!(malformed.coverage().omitted, 0);
        assert_eq!(tree(&f.0), before);

        fs::remove_file(f.0.join(ORDER_FILE)).unwrap();
        let before = tree(&f.0);
        let absent = f.capture();
        assert_eq!(widths(&absent), [8, 16]);
        assert!(!absent.coverage().incomplete());
        assert_eq!(tree(&f.0), before);
    }

    #[test]
    fn finder_read_only_order_duplicates_and_query() {
        let f = Fixture::new();
        f.artwork("a", "Duplicate", 8);
        f.artwork("b", "Duplicate", 16);
        f.artwork("stack/s1", "Duplicate", 32);
        f.artwork("stack/s2", "Other", 64);
        f.write("stack/stack.json", br#"{"name":"Ink Lab"}"#);
        f.write("stack/order.txt", b"s2\ns1\ns2\n");
        f.write("order.txt", b"stack\nb\nb\nnot-present\n");
        f.write("empty/stack.json", br#"{"name":"Empty"}"#);
        f.artwork("import", "Not ready", 96);
        f.write("import/making.run", b"interrupted");
        f.write("interrupted/artwork.1.tmp", b"leave alone");
        f.artwork("previous", "Not current", 128);

        let before = tree(&f.0);
        let index = f.capture();
        assert_eq!(index.rows.iter().map(|r| r.width).collect::<Vec<_>>(), [8, 64, 32, 16]);
        assert_eq!(index.rows[1].stack_title(), Some("Ink Lab"));
        assert_eq!(index.rows[0].turns, 2);
        assert_eq!(index.query("DUPLICATE lab", None, FinderSort::GalleryOrder).unwrap(), [2]);
        assert_eq!(index.query("duplicate", Some((16, 32)), FinderSort::Title).unwrap(), [3]);
        assert_eq!(index.query("", None, FinderSort::Title).unwrap(), [0, 2, 3, 1]);
        assert_eq!(index.query(&"x".repeat(MAX_QUERY + 1), None, FinderSort::Title), Err(FinderError::QueryTooLong));
        let selected = index.select(2).unwrap();
        let manifest = index.validate(&selected).unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(manifest.bytes()).unwrap();
        assert_eq!(parsed["document"]["width"], 32);
        assert_eq!(tree(&f.0), before);
        assert!(index.coverage().incomplete()); // transient import explicitly omitted
    }

    #[test]
    fn finder_refuses_linked_or_foreign_paths_and_stale_manifests() {
        let f = Fixture::new();
        let outside = Fixture::new();
        outside.artwork("real", "Outside", 99);
        f.artwork("original", "Original", 12);
        symlink(outside.0.join("real"), f.0.join("linked")).unwrap();
        fs::create_dir(f.0.join("linked-manifest")).unwrap();
        symlink(outside.0.join("real/artwork.json"), f.0.join("linked-manifest/artwork.json")).unwrap();
        fs::create_dir(f.0.join("hard-manifest")).unwrap();
        fs::hard_link(outside.0.join("real/artwork.json"), f.0.join("hard-manifest/artwork.json")).unwrap();
        symlink(&outside.0, f.0.join("foreign-root")).unwrap();
        assert!(matches!(FinderIndex::capture(f.0.join("foreign-root"), || false), Err(FinderError::RootUnavailable)));

        let index = f.capture();
        assert_eq!(index.rows().len(), 1);
        assert!(index.coverage().incomplete());
        let selection = index.select(0).unwrap();
        let other = f.capture();
        assert_eq!(other.validate(&selection).err(), Some(FinderError::ForeignSelection));

        let path = f.0.join("original/artwork.json");
        let before = fs::read(&path).unwrap();
        let old_mtime = fs::metadata(&path).unwrap().modified().unwrap();
        let mut altered = before.clone();
        let offset = altered.windows(b"Original".len()).position(|w| w == b"Original").unwrap();
        altered[offset] = b'o';
        fs::write(&path, &altered).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(old_mtime))
            .unwrap();
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), old_mtime);
        assert_eq!(before.len(), altered.len());
        assert_ne!(Sha256::digest(before), Sha256::digest(altered));
        assert_eq!(index.validate(&selection).err(), Some(FinderError::StaleSelection));

        let fresh = f.capture();
        let selection = fresh.select(0).unwrap();
        fs::remove_file(&path).unwrap();
        symlink(outside.0.join("real/artwork.json"), &path).unwrap();
        assert_eq!(fresh.validate(&selection).err(), Some(FinderError::StaleSelection));
        assert_eq!(outside.capture().rows().len(), 0); // hard-linked manifest remains refused
    }

    #[test]
    fn finder_refuses_replaced_root_stack_and_import_after_lookup() {
        let f = Fixture::new();
        f.write("stack/stack.json", br#"{"name":"Stack"}"#);
        f.artwork("stack/a", "Target", 10);
        let index = f.capture();
        let selection = index.select(0).unwrap();
        f.write("stack/a/import.run", b"making");
        assert_eq!(index.validate(&selection).err(), Some(FinderError::StaleSelection));
        fs::remove_file(f.0.join("stack/a/import.run")).unwrap();

        // Move the stack away; a new directory holding identically named
        // content is still a different identity.
        fs::rename(f.0.join("stack"), f.0.join("previous")).unwrap();
        f.write("stack/stack.json", br#"{"name":"Stack"}"#);
        f.artwork("stack/a", "Target", 10);
        assert_eq!(index.validate(&selection).err(), Some(FinderError::StaleSelection));
        let index = f.capture();
        let selection = index.select(0).unwrap();

        let holder = Fixture::new();
        fs::rename(&f.0, holder.0.join("old")).unwrap();
        fs::create_dir(&f.0).unwrap();
        f.write("stack/stack.json", br#"{"name":"Stack"}"#);
        f.artwork("stack/a", "Target", 10);
        assert_eq!(index.validate(&selection).err(), Some(FinderError::StaleSelection));
    }

    #[test]
    fn finder_caps_inputs_and_never_enumerates_when_selecting() {
        let f = Fixture::new();
        f.artwork("a", "Target", 100);
        f.write("oversize/artwork.json", b"");
        fs::OpenOptions::new()
            .write(true)
            .open(f.0.join("oversize/artwork.json"))
            .unwrap()
            .set_len((MAX_MANIFEST + 1) as u64)
            .unwrap();
        let mut index = f.capture();
        assert!(index.coverage().budget_limited);
        assert_eq!(index.rows().len(), 1);
        assert!(index.coverage().bytes_read < MAX_MANIFEST);
        let exact = index.rows.pop().unwrap();
        // Ten thousand in-memory rows, each with an unrelated (nonexistent)
        // relative identity. No enormous fixture or repeated filesystem scan.
        let manifest = exact.identity.manifest;
        for n in 0..10_000 {
            let searchable = format!("book {n}");
            let sort_title_end = searchable.len();
            index.rows.push(FinderRow {
                title: format!("Book {n}"),
                width: 1,
                height: 1,
                modified_ms: 0,
                turns: 0,
                print_dimensions_known: true,
                searchable,
                sort_title_end,
                identity: RowIdentity {
                    directory: format!("not-found-{n}"),
                    id: Identity(0, 0),
                    manifest,
                    stack: None,
                },
            });
        }
        index.rows.push(exact);
        let [hit] = index.query("target", None, FinderSort::GalleryOrder).unwrap()[..] else { panic!("unique match") };
        assert_eq!(hit, 10_000);
        let calls = ENUMERATION_CALLS.with(|count| count.get());
        let selection = index.select(hit).unwrap();
        assert!(index.validate(&selection).is_ok());
        assert_eq!(ENUMERATION_CALLS.with(|count| count.get()), calls);
        assert!(matches!(FinderIndex::capture(f.0.clone(), || true), Err(FinderError::Cancelled)));
    }

    fn wait(worker: &FinderWorker) -> FinderCompletion {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(done) = worker.poll() {
                return done;
            }
            assert!(Instant::now() < deadline, "finder worker did not finish");
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn finder_worker_only_publishes_latest_and_revokes_old_snapshot() {
        let f = Fixture::new();
        f.artwork("a", "First", 1);
        let second = Fixture::new();
        second.artwork("b", "Second", 2);
        let worker = FinderWorker::new().unwrap();
        let first_request = worker.request(f.0.clone()).unwrap();
        let first = wait(&worker);
        assert_eq!(first.generation, first_request);
        let first = first.result.unwrap();
        let selection = first.select(0).unwrap();
        let mut last = 0;
        for n in 0..64 {
            last = worker.request(if n % 2 == 0 { f.0.clone() } else { second.0.clone() }).unwrap();
        }
        assert!(!first.is_current());
        assert_eq!(first.validate(&selection).err(), Some(FinderError::StaleSelection));
        let latest = wait(&worker);
        assert_eq!(latest.generation, last);
        let latest = latest.result.unwrap();
        assert_eq!(latest.rows()[0].title, "Second");
        assert!(latest.is_current());
        worker.cancel();
        assert!(!latest.is_current());
        assert!(worker.poll().is_none());
        assert!(latest.select(0).is_none());
    }
}
