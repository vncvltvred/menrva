//! Ordinary desktop PNG import with an exact, bounded embedded editing
//! profile. Legacy untagged PNGs use the same RGBA8 import as before.
//! No claim of LUT/ICC conformance, HDR, 16-bit paint or calibrated display.
use crate::{CanvasSession, ThumbnailImage, tr};
use menrva_engine::{
    cms::{CanvasIcc, IccProfile},
    document::Document,
    profile::Profile,
};
use std::{
    fs::File,
    io::{BufRead, BufReader, Cursor, Read, Seek, SeekFrom},
    path::Path,
    sync::Arc,
};

const MAX_FILE: u64 = 128 * 1024 * 1024;
const MAX_PIXELS: u64 = 32_000_000;
const MAX_ICC: usize = 1024 * 1024;
const MAX_CHUNKS: usize = 65_536;
fn corrupt() -> String {
    tr("This PNG is damaged or has conflicting colour metadata.").into()
}
fn unsupported() -> String {
    tr("This PNG's colour encoding is not supported for exact artwork import. Convert a copy to sRGB or a supported RGB matrix profile.").into()
}
fn too_large() -> String {
    tr("Tagged PNG exceeds the supported artwork or profile size.").into()
}
fn io(e: std::io::Error) -> String {
    e.to_string()
}
#[derive(Debug, PartialEq, Eq)]
struct Source {
    size: (u32, u32),
    bits: u8,
    kind: u8,
    icc: Option<Vec<u8>>,
    /// Other stored metadata that the model colour admission does not interpret.
    texture_auxiliary: bool,
}
pub(crate) fn iccp(chunk: &[u8]) -> Result<Vec<u8>, String> {
    use miniz_oxide::{
        DataFormat, MZFlush, MZStatus,
        inflate::stream::{InflateState, inflate},
    };
    let zero = chunk.iter().position(|&v| v == 0).filter(|n| (1..=79).contains(n)).ok_or_else(corrupt)?;
    if chunk.get(zero + 1) != Some(&0) {
        return Err(corrupt());
    }
    let compressed = chunk.get(zero + 2..).ok_or_else(corrupt)?;
    let mut output = vec![0; MAX_ICC + 1];
    let mut state = InflateState::new_boxed(DataFormat::Zlib);
    let r = inflate(&mut state, compressed, &mut output, MZFlush::Finish);
    if r.bytes_written > MAX_ICC {
        return Err(too_large());
    }
    if r.status != Ok(MZStatus::StreamEnd) || r.bytes_consumed != compressed.len() || r.bytes_written == 0 {
        return Err(corrupt());
    }
    output.truncate(r.bytes_written);
    Ok(output)
}
// The PNG decoder may skip damaged ancillary chunks. Explicitly inspect
// colour chunk identity/order/CRC in the actual byte owner before decoding.
fn source(r: &mut (impl Read + Seek), length: u64) -> Result<Source, String> {
    let mut signature = [0u8; 8];
    r.read_exact(&mut signature).map_err(io)?;
    if &signature != b"\x89PNG\r\n\x1a\n" {
        return Err(corrupt());
    }
    let mut at = 8u64;
    let mut ihdr = None;
    let (mut seen_idat, mut seen_plte) = (false, false);
    let mut tags = std::collections::HashSet::new();
    let mut profile = None;
    let mut texture_auxiliary = false;
    for _ in 0..MAX_CHUNKS {
        let mut head = [0u8; 8];
        r.read_exact(&mut head).map_err(io)?;
        let [a, b, c, d, e, f, g, h] = head;
        let len = u64::from(u32::from_be_bytes([a, b, c, d]));
        let kind = [e, f, g, h];
        let end = at.checked_add(12).and_then(|v| v.checked_add(len)).filter(|&v| v <= length).ok_or_else(corrupt)?;
        if ihdr.is_none() && &kind != b"IHDR" {
            return Err(corrupt());
        }
        // Only a model's conservative tint admission uses this flag; ordinary PNG
        // artwork import retains its own existing EXIF/animation policy.
        texture_auxiliary |= matches!(&kind, b"eXIf" | b"acTL" | b"fcTL" | b"fdAT");
        let colour = matches!(&kind, b"iCCP" | b"sRGB" | b"cICP" | b"gAMA" | b"cHRM" | b"mDCV" | b"cLLI");
        if colour || matches!(&kind, b"IHDR" | b"IEND") {
            if colour && (seen_idat || seen_plte) {
                return Err(corrupt());
            }
            if !tags.insert(kind) {
                return Err(corrupt());
            }
            let expected = match &kind {
                b"IHDR" => 13,
                b"IEND" => 0,
                b"sRGB" => 1,
                b"gAMA" | b"cICP" => 4,
                b"cHRM" => 32,
                b"mDCV" => 24,
                b"cLLI" => 8,
                b"iCCP" => len,
                _ => return Err(corrupt()),
            };
            if len != expected {
                return Err(corrupt());
            }
            if len > 2 * MAX_ICC as u64 {
                return Err(too_large());
            }
            let mut payload = Vec::with_capacity(len as usize + 4);
            payload.extend_from_slice(&kind);
            payload.resize(len as usize + 4, 0);
            r.read_exact(payload.get_mut(4..).ok_or_else(corrupt)?).map_err(io)?;
            let mut crc = [0; 4];
            r.read_exact(&mut crc).map_err(io)?;
            if menrva_engine::zip::crc32(&payload) != u32::from_be_bytes(crc) {
                return Err(corrupt());
            }
            let p = payload.get(4..).ok_or_else(corrupt)?;
            match &kind {
                b"IHDR" => {
                    let (width, rest) = p.split_first_chunk::<4>().ok_or_else(corrupt)?;
                    let (height, rest) = rest.split_first_chunk::<4>().ok_or_else(corrupt)?;
                    let &[bits, colour_type, _, _, _] = rest else { return Err(corrupt()) };
                    let w = u32::from_be_bytes(*width);
                    let h = u32::from_be_bytes(*height);
                    if w == 0 || h == 0 {
                        return Err(corrupt());
                    }
                    ihdr = Some(((w, h), bits, colour_type));
                }
                b"iCCP" => profile = Some(iccp(p)?),
                b"sRGB" if !matches!(p, [0..=3]) => return Err(corrupt()),
                b"IEND" => {
                    if !seen_idat || end != length {
                        return Err(corrupt());
                    }
                    let (size, bits, kind) = ihdr.ok_or_else(corrupt)?;
                    let srgb = tags.contains(b"sRGB");
                    if (srgb && profile.is_some())
                        || tags.contains(b"cICP")
                        || tags.contains(b"mDCV")
                        || tags.contains(b"cLLI")
                    {
                        return Err(unsupported());
                    }
                    if profile.is_none() && !srgb && (tags.contains(b"gAMA") || tags.contains(b"cHRM")) {
                        return Err(unsupported());
                    }
                    return Ok(Source { size, bits, kind, icc: profile, texture_auxiliary });
                }
                _ => {}
            }
        } else {
            if &kind == b"IDAT" {
                seen_idat = true
            }
            if &kind == b"PLTE" {
                seen_plte = true
            }
            r.seek(SeekFrom::Start(end)).map_err(io)?;
        }
        at = end;
    }
    Err(too_large())
}
/// The exact original PNG bytes admit the model importer's ordinary sRGB sample convention.
/// Untagged RGB(A)8 adopts the same default as ordinary artwork; explicit sRGB or the exact
/// built-in sRGB ICC also qualifies. Other encodings/metadata stay on the old model import path.
pub(crate) fn model_colour_srgb_png(bytes: &[u8]) -> bool {
    if bytes.len() as u64 > MAX_FILE || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return false;
    }
    let Ok(tag) = source(&mut Cursor::new(bytes), bytes.len() as u64) else { return false };
    tag.bits == 8
        && matches!(tag.kind, 2 | 6)
        && u64::from(tag.size.0) * u64::from(tag.size.1) <= MAX_PIXELS
        && !tag.texture_auxiliary
        && tag.icc.as_deref().is_none_or(|icc| icc == menrva_engine::icc::icc(Profile::Srgb).as_slice())
}

fn decoded(r: impl BufRead + Seek, strict: bool) -> Result<ThumbnailImage, String> {
    let mut decoder = png::Decoder::new(r);
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    if strict {
        // ICC was independently read and bounded from the same exact
        // source bytes; do not independently inflate it inside the decoder.
        decoder.set_ignore_iccp_chunk(true);
        decoder.set_ignore_text_chunk(true);
        decoder.set_limits(png::Limits { bytes: 192 * 1024 * 1024 });
    }
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    if (strict && reader.info().animation_control.is_some()) || (!strict && reader.info().icc_profile.is_some()) {
        return Err(unsupported());
    }
    let n = reader.output_buffer_size().ok_or_else(too_large)?;
    if strict && n > MAX_PIXELS as usize * 4 {
        return Err(too_large());
    }
    let mut buf = vec![0; n];
    let frame = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let data = buf.get(..frame.buffer_size()).ok_or_else(corrupt)?;
    let rgba = match frame.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::GrayscaleAlpha if !strict => {
            let (pairs, tail) = data.as_chunks::<2>();
            if !tail.is_empty() {
                return Err(corrupt());
            }
            pairs.iter().flat_map(|&[gray, alpha]| [gray, gray, gray, alpha]).collect()
        }
        _ => return Err(unsupported()),
    };
    if strict {
        reader.finish().map_err(|e| e.to_string())?;
    }
    Ok(ThumbnailImage { width: frame.width, height: frame.height, rgba })
}
fn admit_icc(bytes: &[u8]) -> Result<(Profile, Option<CanvasIcc>), String> {
    // Built-in means exact generated byte identity, never a display name
    // or similarly worded vendor profile.
    if let Some(p) = Profile::ALL.into_iter().find(|&p| menrva_engine::icc::icc(p).as_slice() == bytes) {
        return Ok((p, None));
    }
    let icc = IccProfile::parse_embedded_matrix_rgb(bytes).ok_or_else(unsupported)?;
    // The custom profile itself owns this encoding. The fallback built-in
    // is only a compatibility field, not an asserted gamut classification.
    Ok((Profile::Srgb, Some(CanvasIcc(Arc::new(icc)))))
}
fn from_tagged(image: ThumbnailImage, name: &str, source: &Source) -> Result<Arc<CanvasSession>, String> {
    let (w, h) = source.size;
    if (image.width, image.height) != (w, h) || source.bits != 8 || !matches!(source.kind, 2 | 3 | 6) {
        return Err(unsupported());
    }
    let pixels = u64::from(w) * u64::from(h);
    let most = menrva_engine::document::canvas_edge_most();
    if w > most || h > most || pixels > MAX_PIXELS || image.rgba.len() as u64 != pixels * 4 {
        return Err(too_large());
    }
    let (profile, icc) = admit_icc(source.icc.as_ref().ok_or_else(corrupt)?)?;
    let mut pixels = image.rgba;
    for px in pixels.as_chunks_mut::<4>().0 {
        let a = u16::from(px[3]);
        for c in px.iter_mut().take(3) {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
    let mut doc = Document::new(w, h);
    doc.profile = profile;
    doc.icc = icc;
    // Image alpha is authored. The new tagged route does not silently add
    // an opaque white background; standard premultiplication still loses
    // hidden RGB at zero alpha and quantizes low-coverage samples.
    doc.background_visible = false;
    let id = doc.current();
    let (name, generated) = crate::artwork_title::normalized(name, crate::DEFAULT_NAME);
    Ok(CanvasSession::with_document_title(doc, name, generated, vec![(id, pixels)]))
}
/// Actual desktop ordinary artwork import, not palette/reference decoding.
pub fn open(path: &Path, name: &str) -> Result<Arc<CanvasSession>, String> {
    let mut file = File::open(path).map_err(io)?;
    let initial = file.metadata().map_err(io)?;
    let length = initial.len();
    let tag = source(&mut file, length)?;
    file.seek(SeekFrom::Start(0)).map_err(io)?;
    if tag.icc.is_none() {
        // Valid untagged and explicitly sRGB PNG retain the old default
        // sRGB, background and size handling.
        let image = decoded(BufReader::new(&mut file), false)?;
        let end = file.metadata().map_err(io)?;
        if end.len() != length || initial.modified().ok() != end.modified().ok() {
            return Err(corrupt());
        }
        return Ok(CanvasSession::from_image(image, name.to_owned()));
    }
    if length > MAX_FILE {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1).read_to_end(&mut bytes).map_err(io)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(too_large());
    }
    // Metadata and pixels now from one immutable byte snapshot; never
    // reopen by path or use a separately selected global profile.
    let tag = source(&mut Cursor::new(&bytes), bytes.len() as u64)?;
    let (w, h) = tag.size;
    let icc = tag.icc.as_deref().ok_or_else(unsupported)?;
    if tag.bits != 8 || !matches!(tag.kind, 2 | 3 | 6) {
        return Err(unsupported());
    }
    if w > menrva_engine::document::canvas_edge_most()
        || h > menrva_engine::document::canvas_edge_most()
        || u64::from(w) * u64::from(h) > MAX_PIXELS
    {
        return Err(too_large());
    }
    // Refuse unsupported profiles before allocating decoded picture bytes.
    admit_icc(icc)?;
    let image = decoded(Cursor::new(&bytes), true)?;
    from_tagged(image, name, &tag)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn png(icc: Option<&[u8]>, depth: png::BitDepth) -> Vec<u8> {
        let rgba = [20, 200, 80, 255, 64, 128, 192, 128, 90, 70, 50, 0, 210, 20, 160, 255];
        let mut info = png::Info::with_size(2, 2);
        info.color_type = png::ColorType::Rgba;
        info.bit_depth = depth;
        info.icc_profile = icc.map(std::borrow::Cow::Borrowed);
        let mut out = Vec::new();
        let mut writer = png::Encoder::with_info(&mut out, info).unwrap().write_header().unwrap();
        if depth == png::BitDepth::Sixteen {
            writer.write_image_data(&rgba.into_iter().flat_map(|v| [v, v]).collect::<Vec<_>>()).unwrap()
        } else {
            writer.write_image_data(&rgba).unwrap()
        }
        writer.finish().unwrap();
        out
    }
    fn row(prof: &[u8], sig: &[u8; 4]) -> usize {
        let n = u32::from_be_bytes(prof[128..132].try_into().unwrap()) as usize;
        (0..n).map(|i| 132 + i * 12).find(|&at| &prof[at..at + 4] == sig).unwrap()
    }
    fn offset(prof: &[u8], sig: &[u8; 4]) -> usize {
        let at = row(prof, sig);
        u32::from_be_bytes(prof[at + 4..at + 8].try_into().unwrap()) as usize
    }
    fn custom() -> Vec<u8> {
        // Same claimed name as generated Display P3 but different actual
        // calibrated matrix bytes; white sum unchanged. Never alias by name.
        let mut b = menrva_engine::icc::icc(Profile::DisplayP3);
        for (sig, delta) in [(b"rXYZ", 64i32), (b"gXYZ", -64i32)] {
            let at = offset(&b, sig) + 8;
            let v = i32::from_be_bytes(b[at..at + 4].try_into().unwrap()) + delta;
            b[at..at + 4].copy_from_slice(&v.to_be_bytes());
        }
        b
    }
    fn inspect(bytes: &[u8]) -> Result<Source, String> {
        source(&mut Cursor::new(bytes), bytes.len() as u64)
    }
    fn inserted(bytes: &[u8], kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut chunk = Vec::new();
        chunk.extend_from_slice(&(data.len() as u32).to_be_bytes());
        chunk.extend_from_slice(kind);
        chunk.extend_from_slice(data);
        let crc = menrva_engine::zip::crc32(&chunk[4..]);
        chunk.extend_from_slice(&crc.to_be_bytes());
        let mut out = bytes.to_vec();
        out.splice(33..33, chunk);
        out
    }
    #[test]
    fn tagged_png_strict_profile_source_identity_not_name_or_partial_tag() {
        let built = menrva_engine::icc::icc(Profile::DisplayP3);
        assert_eq!(admit_icc(&built).unwrap().0, Profile::DisplayP3);
        assert!(admit_icc(&built).unwrap().1.is_none());
        let actual = custom();
        let (fallback, icc) = admit_icc(&actual).unwrap();
        assert_eq!(fallback, Profile::Srgb);
        let retained = icc.unwrap();
        assert_eq!(retained.0.name, Profile::DisplayP3.name());
        assert_eq!(retained.0.bytes.as_slice(), actual);
        assert_ne!(
            retained.0.to_xyz(&[1., 0., 0.]),
            menrva_engine::cms::builtin(Profile::DisplayP3).to_xyz(&[1., 0., 0.])
        );
        let mut truncated = actual.clone();
        let trc = row(&truncated, b"rTRC");
        truncated[trc + 8..trc + 12].copy_from_slice(&8u32.to_be_bytes());
        assert!(admit_icc(&truncated).is_err(), "a valid following tag cannot repair a truncated TRC");
        let mut duplicate = actual.clone();
        let a = row(&duplicate, b"gTRC");
        duplicate[a..a + 4].copy_from_slice(b"rTRC");
        assert!(admit_icc(&duplicate).is_err());
        let mut singular = actual.clone();
        let red = offset(&singular, b"rXYZ");
        let green = offset(&singular, b"gXYZ");
        let p = singular[red..red + 20].to_vec();
        singular[green..green + 20].copy_from_slice(&p);
        assert!(admit_icc(&singular).is_err());
        let mut lut = actual.clone();
        let desc = row(&lut, b"desc");
        lut[desc..desc + 4].copy_from_slice(b"A2B0");
        assert!(admit_icc(&lut).is_err());
        assert!(admit_icc(&menrva_engine::cmyk::profile()).is_err());
        let tagged = png(Some(&actual), png::BitDepth::Eight);
        assert_eq!(inspect(&tagged).unwrap().icc.as_deref(), Some(actual.as_slice()));
        assert!(inspect(&inserted(&tagged, b"sRGB", &[0])).is_err());
        assert!(inspect(&inserted(&tagged, b"cICP", &[12, 13, 0, 1])).is_err());
        let untagged = png(None, png::BitDepth::Eight);
        assert!(inspect(&untagged).unwrap().icc.is_none());
        assert!(inspect(&inserted(&untagged, b"gAMA", &45455u32.to_be_bytes())).is_err());
        assert!(inspect(&inserted(&untagged, b"sRGB", &[1])).unwrap().icc.is_none());
        let mut damaged = tagged.clone();
        let p = damaged.windows(4).position(|v| v == b"iCCP").unwrap();
        damaged[p + 5] ^= 1;
        assert!(inspect(&damaged).is_err());
    }
    #[test]
    fn obj_model_colour_admission_uses_exact_existing_png_colour_source_gate() {
        let bare = png(None, png::BitDepth::Eight);
        assert!(model_colour_srgb_png(&bare));
        assert!(model_colour_srgb_png(&inserted(&bare, b"sRGB", &[0])));
        let srgb = menrva_engine::icc::icc(Profile::Srgb);
        assert!(model_colour_srgb_png(&png(Some(&srgb), png::BitDepth::Eight)));
        let p3 = menrva_engine::icc::icc(Profile::DisplayP3);
        assert!(!model_colour_srgb_png(&png(Some(&p3), png::BitDepth::Eight)));
        assert!(!model_colour_srgb_png(&png(None, png::BitDepth::Sixteen)));
        assert!(!model_colour_srgb_png(&inserted(&bare, b"cICP", &[12, 13, 0, 1])));
        assert!(!model_colour_srgb_png(&inserted(&bare, b"gAMA", &45455u32.to_be_bytes())));
        assert!(!model_colour_srgb_png(&inserted(&bare, b"eXIf", b"ambiguous")));
        assert!(!model_colour_srgb_png(&inserted(&bare, b"acTL", &[0, 0, 0, 1, 0, 0, 0, 0])));
        assert!(!model_colour_srgb_png(&inserted(&bare, b"iCCP", b"invalid profile")));
        let mut damaged = inserted(&bare, b"sRGB", &[0]);
        damaged[41] ^= 1;
        assert!(!model_colour_srgb_png(&damaged));
        assert!(!model_colour_srgb_png(b"not a PNG"));
    }

    #[test]
    fn tagged_png_actual_native_import_saved_profile_pixels_and_export() {
        use menrva_engine::view::View;
        let gpu = menrva_gpu::Gpu::headless().expect("native tagged import/export GPU required");
        let dir = std::env::temp_dir().join(format!("procraft-tagged-artwork-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let profile = custom();
        let path = dir.join("source.png");
        std::fs::write(&path, png(Some(&profile), png::BitDepth::Eight)).unwrap();
        let session = open(&path, "Tagged").unwrap();
        let show = |s: &CanvasSession| {
            let mut g = s.shared.lock();
            g.window_size = (16, 16);
            g.view = Some(View::fit((2, 2), (16, 16)));
            g.gpu = Some(gpu.clone());
            g.ensure_canvas();
        };
        let exact = |s: &CanvasSession| {
            let mut g = s.shared.lock();
            let st = &mut *g;
            let (c, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
            c.render(gpu, &mut st.doc, None);
            assert_eq!(st.doc.picture_icc(), profile);
            assert_eq!(st.doc.profile, Profile::Srgb);
            assert!(!st.doc.background_visible);
            c.read_layer(gpu, st.doc.current()).unwrap()
        };
        show(&session);
        let raw = exact(&session);
        assert_eq!(raw, [20, 200, 80, 255, 32, 64, 96, 128, 0, 0, 0, 0, 210, 20, 160, 255]);
        let folder = dir.join("saved");
        let f = folder.to_string_lossy().into_owned();
        session.save(f.clone()).unwrap();
        drop(session);
        let reopened = CanvasSession::open(f).unwrap();
        show(&reopened);
        assert_eq!(exact(&reopened), raw);
        let out = dir.join("export.png");
        reopened.export_png(out.to_string_lossy().into_owned()).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        let tag = inspect(&bytes).unwrap();
        assert_eq!(tag.icc.as_deref(), Some(profile.as_slice()));
        let picture = decoded(Cursor::new(&bytes), true).unwrap();
        assert_eq!(picture.rgba, crate::project::straight_alpha(&raw));
        assert_eq!(gpu.errors(), 0);
        std::fs::write(&path, png(Some(&profile), png::BitDepth::Sixteen)).unwrap();
        assert!(open(&path, "Unsupported").is_err());
        std::fs::write(&path, png(None, png::BitDepth::Eight)).unwrap();
        let legacy = open(&path, "Legacy").unwrap();
        assert_eq!(legacy.shared.lock().doc.profile, Profile::Srgb);
        assert!(legacy.shared.lock().doc.icc.is_none());
        assert!(legacy.shared.lock().doc.background_visible);
        drop(legacy);
        drop(reopened);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
