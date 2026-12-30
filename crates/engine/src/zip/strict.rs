//! Strict plain, indexed ZIP admission for OpenRaster exchange and explicit
//! versioned portable native backups. Unlike the legacy salvage reader, one
//! physical record inventory must agree with its central directory, and
//! DEFLATE must consume exactly the admitted bytes. Compatible artwork/package,
//! legacy history and painting PNG recovery retain their existing readers.

use super::{
    Entry, EntryFacts, MAX_DIRECTORY, MAX_ENTRY, Source, TAIL, WIDE, ZipReader, crc32, crc32_update, u16le, u32le,
    u64le,
};
use std::{collections::HashMap, fs};

/// A bounded, single-disk archive with mutually consistent local/central
/// headers and descriptors. Only STORED and DEFLATE are supported. Every
/// physical local record is accounted for, and exact payload checks run
/// upon read. Keep legacy ZipReader callers on their existing policy.
pub struct StrictZipReader<'a> {
    zip: ZipReader<'a>,
    data: Vec<u64>,
}

/// Failure to complete a strict payload visit. The visitor may have seen
/// unverified bytes; only an overall success authenticates the exact
/// admitted length and ZIP CRC. Keep any visitor effects private until then.
#[derive(Debug, PartialEq, Eq)]
pub enum VerifiedChunksError<E> {
    Unreadable,
    Visitor(E),
}

const VERIFY_CHUNK: usize = 64 * 1024;

struct Central {
    entry: Entry,
    zip64: bool,
    wide_sizes: bool,
}

impl<'a> StrictZipReader<'a> {
    pub fn new(bytes: &'a [u8], max_entries: usize, max_entry: usize) -> Option<Self> {
        Self::of(Source::Memory(bytes), max_entries, max_entry)
    }

    fn of(source: Source<'a>, max_entries: usize, max_entry: usize) -> Option<Self> {
        let (at, dir_len, count) = directory_layout(&source, max_entries)?;
        let bytes = source.get(at, dir_len)?;
        let central = central_entries(&bytes, count, max_entry.min(MAX_ENTRY))?;
        let mut order: Vec<usize> = (0..central.len()).collect();
        let local = |&i: &usize| central.get(i).map(|c| c.entry.local);
        order.sort_unstable_by_key(local);
        // Only the end of the physical inventory falls back to the directory.
        // An invalid central index must fail admission instead.
        let boundary = |pos| order.get(pos).map_or(Some(at), local);
        if boundary(0)? != 0 {
            return None;
        }
        let mut data = vec![0; central.len()];
        for (k, &i) in order.iter().enumerate() {
            *data.get_mut(i)? = local_record(&source, central.get(i)?, boundary(k + 1)?)?;
        }
        let entries: Vec<Entry> = central.into_iter().map(|c| c.entry).collect();
        let mut by_name = HashMap::with_capacity(entries.len());
        for (i, e) in entries.iter().enumerate() {
            if by_name.insert(e.name.clone(), i).is_some() {
                return None;
            }
        }
        Some(Self { zip: ZipReader { source, entries, by_name }, data })
    }

    pub fn facts(&self) -> impl Iterator<Item = EntryFacts<'_>> {
        self.zip.facts()
    }

    pub fn size(&self, name: &str) -> Option<usize> {
        self.zip.size(name)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.zip.names()
    }

    /// The actual first local file, not merely the first central entry;
    /// central directory order is independent of physical file order.
    pub fn first_stored_entry(&self, name: &str) -> bool {
        self.zip.entry(name).is_some_and(|e| e.local == 0 && e.method == 0 && e.compressed == e.size)
    }

    /// Verification-only streaming of the admitted member. Stored file
    /// bodies need at most one reusable 64-KiB read window (memory-backed
    /// entries are borrowed); each slice updates the same exact ZIP CRC.
    /// A deflated member still goes through the existing complete bounded
    /// inflater, exact consumed-input and CRC gates before being visited.
    ///
    /// The visitor must treat bytes as *provisional* until this returns Ok.
    /// On error (including a visitor cancellation) no complete receipt is
    /// granted. The file lock is not held across the visitor call.
    pub fn visit_verified<E>(
        &self,
        name: &str,
        mut visit: impl FnMut(&[u8]) -> Result<(), E>,
    ) -> Result<(), VerifiedChunksError<E>> {
        use VerifiedChunksError::{Unreadable, Visitor};
        let index = *self.zip.by_name.get(name).ok_or(Unreadable)?;
        let e = self.zip.entries.get(index).ok_or(Unreadable)?;
        let size = usize::try_from(e.size).map_err(|_| Unreadable)?;
        let at = *self.data.get(index).ok_or(Unreadable)?;
        match e.method {
            0 => {
                if e.size != e.compressed {
                    return Err(Unreadable);
                }
                let mut crc = !0u32;
                let mut consume = |chunk: &[u8]| {
                    crc = crc32_update(crc, chunk);
                    visit(chunk).map_err(Visitor)
                };
                match &self.zip.source {
                    Source::Memory(bytes) => {
                        let at = usize::try_from(at).map_err(|_| Unreadable)?;
                        let end = at.checked_add(size).ok_or(Unreadable)?;
                        let raw = bytes.get(at..end).ok_or(Unreadable)?;
                        for chunk in raw.chunks(VERIFY_CHUNK) {
                            consume(chunk)?;
                        }
                    }
                    Source::File { .. } => {
                        let mut out = vec![0; size.min(VERIFY_CHUNK)];
                        let mut remaining = size;
                        let mut from = at;
                        while remaining > 0 {
                            let n = out.len().min(remaining);
                            let chunk = out.get_mut(..n).ok_or(Unreadable)?;
                            self.zip.source.read_at_into(from, chunk).ok_or(Unreadable)?;
                            consume(chunk)?;
                            from = from.checked_add(n as u64).ok_or(Unreadable)?;
                            remaining -= n;
                        }
                    }
                }
                if !crc != e.crc {
                    return Err(Unreadable);
                }
                Ok(())
            }
            8 => {
                let bytes = self.read(name).ok_or(Unreadable)?;
                for chunk in bytes.chunks(VERIFY_CHUNK) {
                    visit(chunk).map_err(Visitor)?;
                }
                Ok(())
            }
            _ => Err(Unreadable),
        }
    }

    /// Reuse only the data span admitted from the actual opened source.
    /// The central/local record and descriptor already agree; require
    /// exact decompressed extent, CRC and complete DEFLATE input as well.
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let index = *self.zip.by_name.get(name)?;
        let e = self.zip.entries.get(index)?;
        let size = usize::try_from(e.size).ok()?;
        let compressed = usize::try_from(e.compressed).ok()?;
        let raw = self.zip.source.get(*self.data.get(index)?, compressed)?;
        let bytes = match e.method {
            0 => raw.into_owned(),
            8 => inflate_exact(&raw, size)?,
            _ => return None,
        };
        (bytes.len() == size && crc32(&bytes) == e.crc).then_some(bytes)
    }
}

impl StrictZipReader<'static> {
    /// Bound the actual opened regular file before directory allocation, and
    /// each member and directory count before another payload is read.
    pub fn from_file(file: fs::File, max_archive: u64, max_entries: usize, max_entry: usize) -> Option<Self> {
        let meta = file.metadata().ok()?;
        if !meta.is_file() || meta.len() > max_archive {
            return None;
        }
        Self::of(Source::File { file: std::sync::Mutex::new(file), len: meta.len() }, max_entries, max_entry)
    }
}

fn inflate_exact(raw: &[u8], size: usize) -> Option<Vec<u8>> {
    use miniz_oxide::inflate::{
        TINFLStatus,
        core::{DecompressorOxide, decompress, inflate_flags},
    };
    // The pinned convenience inflater accepts a valid prefix. Use the
    // same nonwrapping mode, including prior-distance validation, with the
    // known entry's exact bound and one byte of end-of-stream headroom.
    let mut out = vec![0; size.checked_add(1)?];
    let mut state = Box::<DecompressorOxide>::default();
    let (status, used, written) =
        decompress(&mut state, raw, &mut out, 0, inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF);
    if status != TINFLStatus::Done || used != raw.len() || written != size {
        return None;
    }
    out.truncate(size);
    Some(out)
}

/// End of central directory and the actual declared central byte interval,
/// including standard Zip64 end records when present even for small files.
fn directory_layout(source: &Source<'_>, max_entries: usize) -> Option<(u64, usize, usize)> {
    let len = source.len();
    let tail_from = len.saturating_sub(TAIL as u64);
    let tail = source.get(tail_from, usize::try_from(len - tail_from).ok()?)?;
    // A marker in a comment is not authority to change the end boundary.
    let mut candidates = (0..tail.len().checked_sub(21)?).filter(|&i| {
        u32le(&tail, i) == Some(0x0605_4B50)
            && u16le(&tail, i + 20).is_some_and(|c| i.checked_add(22 + usize::from(c)) == Some(tail.len()))
    });
    let end = candidates.next()?;
    if candidates.next().is_some() {
        return None;
    }
    let end_at = tail_from.checked_add(end as u64)?;
    let disk = u64::from(u16le(&tail, end + 4)?);
    let directory_disk = u64::from(u16le(&tail, end + 6)?);
    let count_disk = u64::from(u16le(&tail, end + 8)?);
    let count_total = u64::from(u16le(&tail, end + 10)?);
    let size = u64::from(u32le(&tail, end + 12)?);
    let start = u64::from(u32le(&tail, end + 16)?);
    let locator_at = end_at.checked_sub(20);
    let locator = locator_at.and_then(|p| source.get(p, 20)).filter(|v| u32le(v, 0) == Some(0x0706_4B50));
    // A normal central comment may incidentally contain the locator's
    // signature at this offset. Only an actual complete agreeing Zip64
    // layout counts; the narrow layout must independently end at EOCD.
    let wide_layout = (|| {
        let locator = locator.as_ref()?;
        let locator_at = locator_at?;
        if u32le(locator, 4)? != 0 || u32le(locator, 16)? != 1 {
            return None;
        }
        let record_at = u64le(locator, 8)?;
        let record = source.get(record_at, 56)?;
        if u32le(&record, 0)? != 0x0606_4B50 {
            return None;
        }
        let record_size = u64le(&record, 4)?;
        if record_size < 44 || record_at.checked_add(12)?.checked_add(record_size)? != locator_at {
            return None;
        }
        if u32le(&record, 16)? != 0 || u32le(&record, 20)? != 0 {
            return None;
        }
        let actual_count = u64le(&record, 32)?;
        if u64le(&record, 24)? != actual_count {
            return None;
        }
        let actual_size = u64le(&record, 40)?;
        let actual_start = u64le(&record, 48)?;
        let agree = |literal: u64, actual: u64, wide: u64| literal == wide || literal == actual;
        if !agree(disk, 0, 0xffff)
            || !agree(directory_disk, 0, 0xffff)
            || !agree(count_disk, actual_count, 0xffff)
            || !agree(count_total, actual_count, 0xffff)
            || !agree(size, actual_size, u64::from(WIDE))
            || !agree(start, actual_start, u64::from(WIDE))
        {
            return None;
        }
        Some((actual_start, actual_size, actual_count, record_at))
    })();
    let (at, size, count, dir_end) = if let Some(layout) = wide_layout {
        layout
    } else {
        if disk != 0
            || directory_disk != 0
            || count_disk != count_total
            || count_total == 0xffff
            || size == u64::from(WIDE)
            || start == u64::from(WIDE)
        {
            return None;
        }
        (start, size, count_total, end_at)
    };
    if at.checked_add(size)? != dir_end
        || size > MAX_DIRECTORY
        || count > max_entries as u64
        || count.checked_mul(46)? > size
    {
        return None;
    }
    Some((at, usize::try_from(size).ok()?, usize::try_from(count).ok()?))
}

/// Validate all extra field boundaries; bind Zip64 only once. If a Unicode
/// path record is present, it must identify the same raw UTF-8/ASCII name,
/// not silently supply a different path for another archive reader.
fn extra_fields<'a>(mut extra: &'a [u8], name: &[u8]) -> Option<Option<&'a [u8]>> {
    let mut wide = None;
    let mut unicode = false;
    while !extra.is_empty() {
        let id = u16le(extra, 0)?;
        let len = usize::from(u16le(extra, 2)?);
        let part = extra.get(4..4 + len)?;
        match id {
            0x0001 => {
                if wide.replace(part).is_some() {
                    return None;
                }
            }
            0x7075 => {
                if unicode || part.first() != Some(&1) || u32le(part, 1)? != crc32(name) || part.get(5..)? != name {
                    return None;
                }
                unicode = true;
            }
            _ => {}
        }
        extra = extra.get(4 + len..)?;
    }
    Some(wide)
}

fn central_entries(bytes: &[u8], count: usize, max_entry: usize) -> Option<Vec<Central>> {
    let mut at = 0usize;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let fixed = bytes.get(at..at.checked_add(46)?)?;
        if u32le(fixed, 0)? != 0x0201_4B50 {
            return None;
        }
        let flags = u16le(fixed, 8)?;
        let method = u16le(fixed, 10)?;
        if !matches!(method, 0 | 8) || flags & !(0x0808u16 | if method == 8 { 6 } else { 0 }) != 0 {
            return None;
        }
        let n = usize::from(u16le(fixed, 28)?);
        let x = usize::from(u16le(fixed, 30)?);
        let c = usize::from(u16le(fixed, 32)?);
        let fields = bytes.get(at + 46..at.checked_add(46 + n + x + c)?)?;
        let name = fields.get(..n)?;
        if name.is_empty() || flags & 0x0800 == 0 && !name.is_ascii() {
            return None;
        }
        let name_text = std::str::from_utf8(name).ok()?.to_owned();
        if flags & 0x0800 != 0 && std::str::from_utf8(fields.get(n + x..)?).is_err() {
            return None;
        }
        let wide = extra_fields(fields.get(n..n + x)?, name)?;
        let mut values = wide.unwrap_or(&[]);
        // Central Zip64 values appear only for their corresponding
        // saturated fields, in uncompressed/compressed/local/disk order.
        let mut expand = |v: u32| -> Option<u64> {
            if v != WIDE {
                return Some(u64::from(v));
            }
            let n = u64le(values, 0)?;
            values = values.get(8..)?;
            Some(n)
        };
        let raw_size = u32le(fixed, 24)?;
        let raw_compressed = u32le(fixed, 20)?;
        let wide_sizes = raw_size == WIDE || raw_compressed == WIDE;
        let size = expand(raw_size)?;
        let compressed = expand(raw_compressed)?;
        let local = expand(u32le(fixed, 42)?)?;
        let disk = u16le(fixed, 34)?;
        let actual_disk = if disk == 0xffff {
            let n = u32le(values, 0)?;
            values = values.get(4..)?;
            n
        } else {
            u32::from(disk)
        };
        if !values.is_empty()
            || actual_disk != 0
            || size > max_entry as u64
            || compressed > max_entry as u64
            || method == 0 && size != compressed
        {
            return None;
        }
        if wide.is_some_and(|p| p.is_empty()) {
            return None;
        }
        out.push(Central {
            entry: Entry {
                name: name_text,
                method,
                flags,
                compressed,
                size,
                crc: u32le(fixed, 16)?,
                local,
                attributes: u32le(fixed, 38)?,
            },
            zip64: wide.is_some(),
            wide_sizes,
        });
        at = at.checked_add(46 + n + x + c)?;
    }
    // This strict plain archive subset does not support hidden central records,
    // central-directory encryption/signatures, split archives or spare
    // unindexed local records. No ignored trailing directory bytes.
    (at == bytes.len()).then_some(out)
}

/// Admit all bytes from a local header to the next physical record, allowing
/// exactly the standard signed/unsigned 32-bit or Zip64 data descriptor
/// required by bit 3. A known nonzero local value must agree with central;
/// only descriptor placeholders may be zero.
fn local_record(source: &Source<'_>, central: &Central, boundary: u64) -> Option<u64> {
    let e = &central.entry;
    let h = source.get(e.local, 30)?;
    if u32le(&h, 0)? != 0x0403_4B50 || u16le(&h, 6)? != e.flags || u16le(&h, 8)? != e.method {
        return None;
    }
    let n = usize::from(u16le(&h, 26)?);
    let x = usize::from(u16le(&h, 28)?);
    let start = e.local.checked_add((30 + n + x) as u64)?;
    let end = start.checked_add(e.compressed)?;
    if end > boundary {
        return None;
    }
    let fields = source.get(e.local.checked_add(30)?, n + x)?;
    let name = fields.get(..n)?;
    if name != e.name.as_bytes() {
        return None;
    }
    let wide = extra_fields(fields.get(n..)?, name)?;
    let descriptor = e.flags & 8 != 0;
    let crc = u32le(&h, 14)?;
    if crc != e.crc && !(descriptor && crc == 0) {
        return None;
    }
    let local_size = u32le(&h, 22)?;
    let local_compressed = u32le(&h, 18)?;
    // A local Zip64 field contains both sizes, even when an unseekable
    // writer reserved them as zeros and emits the final 64-bit descriptor.
    let (wide_size, wide_compressed) = match wide {
        Some(v) if v.len() == 16 => (Some(u64le(v, 0)?), Some(u64le(v, 8)?)),
        Some(_) => return None,
        None => (None, None),
    };
    let agrees = |literal: u32, extended: Option<u64>, actual: u64| {
        let matches = |v| v == actual || descriptor && v == 0;
        if literal == WIDE {
            extended.is_some_and(matches)
        } else {
            matches(u64::from(literal)) && extended.is_none_or(matches)
        }
    };
    if !agrees(local_size, wide_size, e.size) || !agrees(local_compressed, wide_compressed, e.compressed) {
        return None;
    }
    if !descriptor {
        return (end == boundary).then_some(start);
    }
    let remaining = boundary.checked_sub(end)?;
    // A central Zip64 OFFSET alone does not make its sizes wide (actual
    // streaming writers still use 32-bit descriptors for such entries).
    // Local size-wide evidence or central wide sizes require 64-bit
    // descriptors. When only offset/disk is wide, either explicitly
    // bounded descriptor width can agree with the actual small sizes.
    let must_wide = wide.is_some() || central.wide_sizes;
    let is_wide = matches!(remaining, 20 | 24);
    if must_wide && !is_wide || is_wide && !must_wide && !central.zip64 {
        return None;
    }
    let length = if is_wide { 20u64 } else { 12 };
    if remaining != length && remaining != length + 4 {
        return None;
    }
    let tail = source.get(end, usize::try_from(remaining).ok()?)?;
    // Physical length disambiguates a signature-less CRC whose value happens
    // to be 0x08074b50. Never opportunistically consume the next record.
    let tail = if remaining == length + 4 {
        if u32le(&tail, 0)? != 0x0807_4B50 {
            return None;
        }
        tail.get(4..)?
    } else {
        tail.as_ref()
    };
    if u32le(tail, 0)? != e.crc {
        return None;
    }
    let (compressed, size) = if is_wide {
        (u64le(tail, 4)?, u64le(tail, 12)?)
    } else {
        (u64::from(u32le(tail, 4)?), u64::from(u32le(tail, 8)?))
    };
    (compressed == e.compressed && size == e.size).then_some(start)
}

#[cfg(test)]
mod tests {
    use super::StrictZipReader;

    #[test]
    fn empty_inventory_starts_at_zero_and_cannot_hide_a_prefix() {
        let mut end = [0u8; 22];
        end[..4].copy_from_slice(&0x0605_4B50u32.to_le_bytes());
        let empty = StrictZipReader::new(&end, 0, 0).unwrap();
        assert_eq!(empty.names().count(), 0);
        end[16..20].copy_from_slice(&1u32.to_le_bytes());
        let prefixed = [b"x".as_slice(), &end].concat();
        assert!(StrictZipReader::new(&prefixed, 0, 0).is_none());
    }
}
