//! Collects the library's bundled brush previews for the release build.

use std::{io, path::PathBuf};

use menrva_core::CanvasSession;
use menrva_engine::zip::{Ready, ZipWriter};

// Quick Look producer-only lossless packaging. Current previews are
// RGBA8, noninterlaced IHDR/IDAT/IEND PNGs. Recompress the exact zlib
// *filtered scanline bytes*, not pixels, without another runtime ZIP
// inflate or a different pixel/filter/alpha value. Metadata-bearing,
// unsupported or malformed inputs stay byte-for-byte the original.
// The release cache's source digest includes this example.
const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const MAX_PREVIEW: usize = 64 * 1024 * 1024;

fn word(bytes: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.try_into().ok()?))
}
fn exact_zlib(bytes: &[u8], expected: usize) -> Option<Vec<u8>> {
    use miniz_oxide::{
        DataFormat, MZFlush, MZStatus,
        inflate::stream::{InflateState, inflate},
    };
    if expected > MAX_PREVIEW {
        return None;
    }
    let mut raw = vec![0; expected.checked_add(1)?];
    let mut state = InflateState::new_boxed(DataFormat::Zlib);
    let result = inflate(&mut state, bytes, &mut raw, MZFlush::Finish);
    if result.status != Ok(MZStatus::StreamEnd)
        || result.bytes_consumed != bytes.len()
        || result.bytes_written != expected
    {
        return None;
    }
    raw.truncate(expected);
    Some(raw)
}
fn png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) -> Option<()> {
    out.extend_from_slice(&u32::try_from(data.len()).ok()?.to_be_bytes());
    let from = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = menrva_engine::zip::crc32(out.get(from..)?);
    out.extend_from_slice(&crc.to_be_bytes());
    Some(())
}
fn compact_png(original: &[u8]) -> Option<Vec<u8>> {
    if original.len() > MAX_PREVIEW || !original.starts_with(PNG_SIGNATURE) {
        return None;
    }
    let (mut at, mut ihdr, mut idat) = (8usize, None, Vec::new());
    let (mut chunks, mut done) = (0usize, false);
    while at < original.len() {
        chunks += 1;
        if chunks > 4096 {
            return None;
        }
        let n = word(original.get(at..at.checked_add(4)?)?)? as usize;
        let start = at.checked_add(8)?;
        let end = start.checked_add(n)?;
        let after = end.checked_add(4)?;
        let kind = original.get(at + 4..start)?;
        let data = original.get(start..end)?;
        if word(original.get(end..after)?)? != menrva_engine::zip::crc32(original.get(at + 4..end)?) {
            return None;
        }
        match kind {
            b"IHDR" if at == 8 && n == 13 => ihdr = Some(data),
            b"IDAT" if ihdr.is_some() => {
                if idat.len().checked_add(data.len())? > MAX_PREVIEW {
                    return None;
                }
                idat.extend_from_slice(data);
            }
            b"IEND" if ihdr.is_some() && !idat.is_empty() && n == 0 && after == original.len() => done = true,
            _ => return None,
        }
        at = after;
    }
    if !done {
        return None;
    }
    let header = ihdr?;
    // Bit depth 8, RGB with alpha, compression/filter 0, no interlace.
    if header.get(8..13)? != [8, 6, 0, 0, 0] {
        return None;
    }
    let w = word(header.get(..4)?)? as usize;
    let h = word(header.get(4..8)?)? as usize;
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return None;
    }
    let row = w.checked_mul(4)?.checked_add(1)?;
    let raw = exact_zlib(&idat, row.checked_mul(h)?)?;
    if raw.chunks_exact(row).any(|r| r.first().is_none_or(|v| *v > 4)) {
        return None;
    }
    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
    if compressed.len() >= idat.len() || exact_zlib(&compressed, raw.len())? != raw {
        return None;
    }
    let mut packed = Vec::with_capacity(original.len().min(compressed.len() + 57));
    packed.extend_from_slice(PNG_SIGNATURE);
    png_chunk(&mut packed, b"IHDR", header)?;
    png_chunk(&mut packed, b"IDAT", &compressed)?;
    png_chunk(&mut packed, b"IEND", &[])?;
    (packed.len() < original.len()).then_some(packed)
}
fn lossless_preview(original: Vec<u8>) -> Vec<u8> {
    compact_png(&original).unwrap_or(original)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn proof_png() -> (Vec<u8>, Vec<u8>) {
        let (w, h) = (128u32, 32u32);
        let mut raw = Vec::new();
        let mut expected = Vec::new();
        for y in 0..h {
            raw.push(0);
            for x in 0..w {
                let pixel = [x as u8, 67, 192, if (x + y) % 3 == 0 { 0 } else { 153 }];
                raw.extend_from_slice(&pixel);
                expected.extend_from_slice(&pixel);
            }
        }
        let mut png = PNG_SIGNATURE.to_vec();
        let mut header = Vec::new();
        header.extend_from_slice(&w.to_be_bytes());
        header.extend_from_slice(&h.to_be_bytes());
        header.extend_from_slice(&[8, 6, 0, 0, 0]);
        png_chunk(&mut png, b"IHDR", &header).unwrap();
        png_chunk(&mut png, b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 0)).unwrap();
        png_chunk(&mut png, b"IEND", &[]).unwrap();
        (png, expected)
    }
    fn decode(bytes: &[u8]) -> Vec<u8> {
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
        let mut raw = vec![0; reader.output_buffer_size().unwrap()];
        let frame = reader.next_frame(&mut raw).unwrap();
        raw.truncate(frame.buffer_size());
        reader.finish().unwrap();
        raw
    }
    #[test]
    fn stock_quick_look_smaller_inner_idat_keeps_exact_rgba_and_archive_bytes() {
        let (original, pixels) = proof_png();
        assert_eq!(decode(&original), pixels);
        let compact = compact_png(&original).expect("lossless inner compression saves space");
        assert!(compact.len() < original.len() / 2);
        assert_eq!(decode(&compact), pixels, "includes RGB at alpha zero as well as visible pixels");
        let mut zip = ZipWriter::new();
        zip.add_ready("0/0/QuickLook/Thumbnail.png", Ready::of(&compact, false));
        let zipped = zip.finish();
        assert_eq!(
            menrva_engine::zip::ZipReader::new(&zipped).unwrap().read("0/0/QuickLook/Thumbnail.png").unwrap(),
            compact
        );
        // Unknown/ancillary metadata cannot disappear merely to save bytes.
        let mut tagged = original.clone();
        let mut chunk = Vec::new();
        png_chunk(&mut chunk, b"tEXt", b"comment\0keep this").unwrap();
        tagged.splice(33..33, chunk);
        assert_eq!(lossless_preview(tagged.clone()), tagged);
        let mut wrong = original.clone();
        wrong[29] ^= 1;
        assert_eq!(lossless_preview(wrong.clone()), wrong);
        assert_eq!(lossless_preview(compact.clone()), compact);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os().nth(1).map(PathBuf::from).ok_or_else(|| {
        io::Error::other("usage: cargo run -p menrva-core --example stock_quick_looks -- <output.zip>")
    })?;
    let session = CanvasSession::new(64, 64);
    if !session.prepare_offscreen() {
        return Err(io::Error::other("could not open an offscreen renderer").into());
    }
    let mut archive = ZipWriter::new();
    archive.add("preview-key", env!("PROCRAFT_PREVIEW_KEY").as_bytes());
    let mut count = 0;
    let (mut original_bytes, mut packed_bytes) = (0u64, 0u64);
    for set in session.brush_library() {
        eprintln!("Collecting {}", set.name);
        for brush in set.brushes {
            let png = session
                .stock_quick_look_png(brush.set, brush.index)
                .filter(|png| !png.is_empty())
                .ok_or_else(|| io::Error::other(format!("could not prepare {}", brush.name)))?;
            let name = format!("{}/{}/QuickLook/Thumbnail.png", brush.set, brush.index);
            original_bytes += png.len() as u64;
            let png = lossless_preview(png);
            packed_bytes += png.len() as u64;
            archive.add_ready(&name, Ready::of(&png, false));
            count += 1;
        }
    }
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, archive.finish())?;
    eprintln!(
        "Quick Look exact IDAT packaging: {original_bytes} -> {packed_bytes} bytes ({} saved)",
        original_bytes - packed_bytes
    );
    eprintln!("Packed {count} Quick Look PNGs");
    Ok(())
}
