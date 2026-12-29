//! Bounded OpenRaster 0.0.6 exchange of ordinary sRGB raster layers.
//! This is not a native project backup. No unsupported owner is silently
//! replaced by the merged image, and no external resources are resolved.
//! Sources: https://www.openraster.org/baseline/file-layout-spec.html and
//! https://www.openraster.org/baseline/layer-stack-spec.html
//! First native tier deliberately admits Normal/source-over and isolated
//! groups only. It does not infer compatibility by a blend's display name.

use super::{CanvasSession, ExportLayers, MobileError, file_error, file_said, thumbnail, write_file_atomically};
use menrva_engine::{
    document::{BlendMode, Document, Layer, LayerId, LayerKind},
    profile::Profile,
    zip::{StrictZipReader as ZipReader, ZipWriter},
};
use roxmltree::Node;
use std::{collections::BTreeSet, io::Cursor, path::Path, sync::Arc};

const MIME: &str = "image/openraster";
const MAX_SIDE: u32 = 2048;
const MAX_NODES: usize = 128;
const MAX_DEPTH: usize = 16;
const MAX_XML: usize = 128 * 1024;
const MAX_PNG: usize = 24 * 1024 * 1024;
const MAX_TOTAL: u64 = 128 * 1024 * 1024;
const MAX_ARCHIVE: u64 = 160 * 1024 * 1024;
const MERGED: &str = "mergedimage.png";
const THUMB: &str = "Thumbnails/thumbnail.png";
type Result<T> = std::result::Result<T, String>;
fn fail(s: &str) -> String {
    crate::tr(s).to_owned()
}
fn invalid() -> String {
    fail("Unreadable or unsafe OpenRaster file. No flattened substitute was imported.")
}
fn unsupported() -> String {
    fail(
        "This OpenRaster version supports ordinary 8-bit sRGB raster layers, Normal blending and isolated groups only. Unsupported structure or color metadata was not discarded.",
    )
}
fn limit() -> String {
    fail("This OpenRaster file exceeds the bounded canvas, layer or byte limits.")
}

fn dimensions(w: u32, h: u32) -> Result<usize> {
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return Err(limit());
    }
    Ok(w as usize * h as usize * 4)
}
fn safe_path(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 512
        && !s.contains(['\\', ':'])
        && s.split('/').all(|p| !p.is_empty() && p != "." && p != ".." && !p.chars().any(char::is_control))
}
fn layer_path(s: &str) -> bool {
    safe_path(s) && s.starts_with("data/") && s.ends_with(".png")
}
fn name(s: &str) -> Result<String> {
    // Keep our existing control-character restrictions and also reject the
    // two remaining non-XML-1.0 scalar values representable in a Rust str.
    if s.trim().is_empty()
        || s.chars().count() > 256
        || s.chars()
            .any(|c| (c.is_control() && !matches!(c, '\n' | '\r' | '\t')) || matches!(c, '\u{fffe}' | '\u{ffff}'))
    {
        return Err(unsupported());
    }
    Ok(s.to_owned())
}
fn number<T: std::str::FromStr>(v: Option<&str>) -> Result<T> {
    v.ok_or_else(invalid)?.parse().map_err(|_| invalid())
}
fn boolean(v: Option<&str>) -> Result<bool> {
    match v {
        None | Some("false") => Ok(false),
        Some("true") => Ok(true),
        _ => Err(unsupported()),
    }
}
fn attributes(n: Node<'_, '_>, allowed: &[&str]) -> Result<()> {
    if n.tag_name().namespace().is_some()
        || n.attributes().any(|a| a.namespace().is_some() || !allowed.contains(&a.name()))
    {
        return Err(unsupported());
    }
    Ok(())
}
fn children<'a, 'input>(n: Node<'a, 'input>) -> Result<Vec<Node<'a, 'input>>> {
    if n.children().any(|c| c.is_pi() || (c.is_text() && c.text().is_some_and(|s| !s.trim().is_empty()))) {
        return Err(unsupported());
    }
    Ok(n.children().filter(|n| n.is_element()).collect())
}
#[derive(Clone)]
struct Props {
    name: String,
    opacity: f32,
    visible: bool,
    locked: bool,
    selected: bool,
}
fn props(n: Node<'_, '_>, default_name: &str) -> Result<Props> {
    if !matches!(n.attribute("composite-op"), None | Some("svg:src-over")) {
        return Err(unsupported());
    }
    let opacity = match n.attribute("opacity") {
        Some(v) => number::<f32>(Some(v))?,
        None => 1.0,
    };
    if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
        return Err(unsupported());
    }
    let visible = match n.attribute("visibility") {
        None | Some("visible") => true,
        Some("hidden") => false,
        _ => return Err(unsupported()),
    };
    Ok(Props {
        name: name(n.attribute("name").unwrap_or(default_name))?,
        opacity,
        visible,
        locked: boolean(n.attribute("edit-locked"))?,
        selected: boolean(n.attribute("selected"))?,
    })
}
enum Entry {
    Paint { props: Props, path: String, x: i32, y: i32 },
    Group { props: Props, children: Vec<Entry> },
}
struct Stack {
    w: u32,
    h: u32,
    dpi: u32,
    legacy: bool,
    title: Option<String>,
    entries: Vec<Entry>,
    paths: BTreeSet<String>,
}
struct Limits {
    nodes: usize,
    selected: usize,
    paths: BTreeSet<String>,
}
fn read_tree(n: Node<'_, '_>, depth: usize, l: &mut Limits) -> Result<Entry> {
    l.nodes += 1;
    if depth > MAX_DEPTH || l.nodes > MAX_NODES {
        return Err(limit());
    }
    match n.tag_name().name() {
        "layer" => {
            attributes(
                n,
                &["name", "opacity", "visibility", "composite-op", "src", "x", "y", "selected", "edit-locked"],
            )?;
            if !children(n)?.is_empty() {
                return Err(unsupported());
            }
            let props = props(n, "Layer")?;
            l.selected += usize::from(props.selected);
            if l.selected > 1 {
                return Err(unsupported());
            }
            let path = n.attribute("src").ok_or_else(invalid)?;
            if !layer_path(path) || !l.paths.insert(path.to_owned()) {
                return Err(invalid());
            }
            let offset = |k| n.attribute(k).map_or(Ok(0), |v| number::<i32>(Some(v)));
            Ok(Entry::Paint { props, path: path.to_owned(), x: offset("x")?, y: offset("y")? })
        }
        "stack" => {
            attributes(n, &["name", "opacity", "visibility", "composite-op", "isolation", "selected", "edit-locked"])?;
            if !matches!(n.attribute("isolation"), None | Some("isolate")) {
                return Err(unsupported());
            }
            let props = props(n, "Group")?;
            if props.selected {
                return Err(unsupported());
            }
            let children = children(n)?.into_iter().map(|c| read_tree(c, depth + 1, l)).collect::<Result<Vec<_>>>()?;
            if children.is_empty() {
                return Err(unsupported());
            }
            Ok(Entry::Group { props, children })
        }
        _ => Err(unsupported()),
    }
}
// Conservative raw-byte budgets, before the XML parser can allocate
// namespace/attribute tables. The same limits apply to our own output.
fn xml_budget(bytes: &[u8]) -> Result<()> {
    if bytes.len() > MAX_XML
        || bytes.iter().filter(|&&b| b == b'=').count() > 2048
        || bytes.iter().filter(|&&b| b == b'<').count() > 1024
    {
        return Err(limit());
    }
    Ok(())
}
fn parse_stack(bytes: &[u8]) -> Result<Stack> {
    xml_budget(bytes)?;
    let text = std::str::from_utf8(bytes).map_err(|_| invalid())?;
    let xml = roxmltree::Document::parse_with_options(
        text,
        roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: 1024, ..Default::default() },
    )
    .map_err(|_| invalid())?;
    if xml.descendants().any(|n| n.is_pi()) {
        return Err(unsupported());
    }
    let root = xml.root_element();
    if root.tag_name().name() != "image" {
        return Err(invalid());
    }
    attributes(root, &["w", "h", "version", "xres", "yres", "name"])?;
    if !matches!(root.attribute("version"), None | Some("0.0.1" | "0.0.2" | "0.0.3" | "0.0.4" | "0.0.5" | "0.0.6")) {
        return Err(unsupported());
    }
    let (w, h) = (number(root.attribute("w"))?, number(root.attribute("h"))?);
    let full = dimensions(w, h)?;
    let dpi = match (root.attribute("xres"), root.attribute("yres")) {
        (None, None) => 72,
        (Some(x), Some(y)) => {
            let (x, y) = (number::<u32>(Some(x))?, number::<u32>(Some(y))?);
            if x != y || !(1..=9999).contains(&x) {
                return Err(unsupported());
            }
            x
        }
        _ => return Err(unsupported()),
    };
    let list = children(root)?;
    let [stack] = list.as_slice() else { return Err(invalid()) };
    if stack.tag_name().name() != "stack" {
        return Err(invalid());
    }
    attributes(*stack, &[])?;
    let mut limits = Limits { nodes: 0, selected: 0, paths: BTreeSet::new() };
    let nested = children(*stack)?;
    // A legacy versionless producer may omit a group's isolation mode
    // even for pass-through groups. Only admit flat legacy raster stacks;
    // the explicitly versioned group's existing rules remain unchanged.
    let legacy = root.attribute("version").is_none();
    if legacy && nested.iter().any(|n| n.tag_name().name() == "stack") {
        return Err(unsupported());
    }
    let entries = nested.into_iter().map(|n| read_tree(n, 1, &mut limits)).collect::<Result<Vec<_>>>()?;
    // Restrict versionless imports to the independently verified flat,
    // zero-offset dialect; explicit modern ORA keeps its offset support.
    if legacy && entries.iter().any(|entry| !matches!(entry, Entry::Paint { x: 0, y: 0, .. })) {
        return Err(unsupported());
    }
    if limits.paths.is_empty() || full as u64 * limits.paths.len() as u64 > MAX_TOTAL {
        return Err(limit());
    }
    let title = root.attribute("name").map(name).transpose()?;
    Ok(Stack { w, h, dpi, legacy, title, entries, paths: limits.paths })
}

struct Image {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}
#[derive(Default)]
struct Tags {
    srgb: bool,
    icc: bool,
    gamma: bool,
    chrm: bool,
    background: bool,
    exif: bool,
}
// Admit only the observed legacy thumbnail-only Exif shape: a valid
// TIFF header, an empty main image IFD, and a bounded optional thumbnail
// IFD table. No EXIF orientation/profile/geometry is applied or inferred.
// A nonempty primary IFD remains unsupported, including rotation tags.
fn thumbnail_only_exif(data: &[u8]) -> bool {
    let little = match data.get(..4) {
        Some(b"II*\0") => true,
        Some(b"MM\0*") => false,
        _ => return false,
    };
    let u16_at = |i: usize| -> Option<u16> {
        let a: [u8; 2] = data.get(i..i.checked_add(2)?)?.try_into().ok()?;
        Some(if little { u16::from_le_bytes(a) } else { u16::from_be_bytes(a) })
    };
    let u32_at = |i: usize| -> Option<u32> {
        let a: [u8; 4] = data.get(i..i.checked_add(4)?)?.try_into().ok()?;
        Some(if little { u32::from_le_bytes(a) } else { u32::from_be_bytes(a) })
    };
    let Some(primary) = u32_at(4).map(|n| n as usize) else { return false };
    if primary < 8 || u16_at(primary) != Some(0) {
        return false;
    }
    let Some(next) = primary.checked_add(2).and_then(u32_at).map(|n| n as usize) else { return false };
    if next == 0 {
        return true;
    }
    if next < primary.saturating_add(6) {
        return false;
    }
    let Some(count) = u16_at(next).map(|n| n as usize) else { return false };
    if count > 256 {
        return false;
    }
    let Some(end) = next.checked_add(2).and_then(|v| v.checked_add(count * 12)) else { return false };
    // Don't decode the thumbnail or traverse its metadata; only accept
    // a complete table and no additional image IFD chain.
    u32_at(end) == Some(0)
}
fn be32(b: &[u8]) -> Result<u32> {
    Ok(u32::from_be_bytes(b.try_into().map_err(|_| invalid())?))
}
fn png_tags(bytes: &[u8]) -> Result<Tags> {
    if bytes.len() > MAX_PNG || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(invalid());
    }
    let (mut at, mut count, mut idat) = (8usize, 0usize, false);
    let mut tags = Tags::default();
    while at < bytes.len() {
        count += 1;
        if count > 4096 {
            return Err(limit());
        }
        let n = be32(bytes.get(at..at + 4).ok_or_else(invalid)?)? as usize;
        let start = at.checked_add(8).ok_or_else(invalid)?;
        let end = start.checked_add(n).ok_or_else(invalid)?;
        let kind = bytes.get(at + 4..start).ok_or_else(invalid)?;
        let data = bytes.get(start..end).ok_or_else(invalid)?;
        let checksum = bytes.get(end..end.checked_add(4).ok_or_else(invalid)?).ok_or_else(invalid)?;
        if menrva_engine::zip::crc32(bytes.get(at + 4..end).ok_or_else(invalid)?) != be32(checksum)? {
            return Err(invalid());
        }
        if count == 1 && (kind != b"IHDR" || n != 13) {
            return Err(invalid());
        }
        match kind {
            b"IHDR" if count == 1 && n == 13 => (),
            b"IDAT" => {
                idat = true;
            }
            b"IEND" if n == 0 && idat && end + 4 == bytes.len() => {
                if tags.icc && tags.srgb || ((tags.gamma || tags.chrm || tags.exif) && !(tags.srgb || tags.icc)) {
                    return Err(unsupported());
                }
                return Ok(tags);
            }
            b"sRGB" if !idat && !tags.srgb && n == 1 && data.first().is_some_and(|v| *v <= 3) => tags.srgb = true,
            b"iCCP" if !idat && !tags.icc && n <= 1024 * 1024 => {
                // Reuse the native tagged-PNG exact bounded zlib owner;
                // no second decoder inflation or profile-name guessing.
                let profile = crate::tagged_png::iccp(data).map_err(|_| invalid())?;
                if profile != menrva_engine::icc::icc(Profile::Srgb) {
                    return Err(unsupported());
                }
                tags.icc = true;
            }
            b"gAMA" if !idat && !tags.gamma && be32(data)? == 45455 => tags.gamma = true,
            b"cHRM" if !idat && !tags.chrm && n == 32 => {
                let actual = data.as_chunks::<4>().0.iter().copied().map(u32::from_be_bytes).collect::<Vec<_>>();
                if actual != [31270, 32900, 64000, 33000, 30000, 60000, 15000, 6000] {
                    return Err(unsupported());
                }
                tags.chrm = true;
            }
            // bKGD is only a presentation suggestion, not stored layer
            // pixels or alpha. Accept the exact RGB(A) eight-bit form.
            b"bKGD"
                if !idat
                    && !tags.background
                    && n == 6
                    && bytes.get(24) == Some(&8)
                    && matches!(bytes.get(25), Some(2 | 6))
                    && data.as_chunks::<2>().0.iter().all(|[high, _]| *high == 0) =>
            {
                tags.background = true
            }
            b"eXIf" if !idat && !tags.exif && n <= 1024 * 1024 && thumbnail_only_exif(data) => tags.exif = true,
            // Non-pixel descriptive metadata is not an artwork/layer owner.
            // The stack carries DPI; text and timestamps are not rendered.
            b"pHYs" | b"tIME" | b"tEXt" | b"zTXt" | b"iTXt" if n <= 1024 * 1024 => (),
            _ => return Err(unsupported()),
        }
        at = end + 4;
    }
    Err(invalid())
}
fn decode_png(bytes: &[u8]) -> Result<Image> {
    png_tags(bytes)?;
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_limits(png::Limits { bytes: 48 * 1024 * 1024 });
    let mut reader = decoder.read_info().map_err(|_| invalid())?;
    let info = reader.info();
    let (w, h) = (info.width, info.height);
    let full = dimensions(w, h)?;
    if info.bit_depth != png::BitDepth::Eight
        || info.interlaced
        || info.animation_control.is_some()
        || !matches!(info.color_type, png::ColorType::Rgb | png::ColorType::Rgba)
    {
        return Err(unsupported());
    }
    let channels = if info.color_type == png::ColorType::Rgb { 3 } else { 4 };
    let expected = full / 4 * channels;
    if reader.output_buffer_size() != Some(expected) {
        return Err(invalid());
    }
    // The decoder alone can return its final row before seeing the exact
    // Adler boundary. Validate the actual bounded complete compressed
    // stream using the existing native backup owner (RGB/RGBA only).
    super::native_backup::exact_png_zlib(bytes, w, h, channels, MAX_SIDE).map_err(|_| invalid())?;
    let mut data = vec![0; expected];
    let frame = reader.next_frame(&mut data).map_err(|_| invalid())?;
    if frame.buffer_size() != expected || frame.width != w || frame.height != h {
        return Err(invalid());
    }
    reader.finish().map_err(|_| invalid())?;
    let rgba = if channels == 4 {
        data
    } else {
        data.as_chunks::<3>().0.iter().flat_map(|&[r, g, b]| [r, g, b, 255]).collect()
    };
    Ok(Image { w, h, rgba })
}
fn premultiply(rgba: &mut [u8]) {
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = u16::from(p[3]);
        for c in p.iter_mut().take(3) {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
}
fn offset(image: Image, w: u32, h: u32, x: i32, y: i32) -> Result<Vec<u8>> {
    let mut full = vec![0; dimensions(w, h)?];
    let mut rgba = image.rgba;
    premultiply(&mut rgba);
    for (i, p) in rgba.as_chunks::<4>().0.iter().enumerate() {
        let dx = i64::from(x) + (i as u32 % image.w) as i64;
        let dy = i64::from(y) + (i as u32 / image.w) as i64;
        if dx < 0 || dy < 0 || dx >= i64::from(w) || dy >= i64::from(h) {
            // Never silently crop authored nontransparent support.
            if p[3] != 0 {
                return Err(unsupported());
            }
            continue;
        }
        let at = (dy as usize * w as usize + dx as usize) * 4;
        full.get_mut(at..at + 4).ok_or_else(invalid)?.copy_from_slice(p);
    }
    Ok(full)
}
fn archive(path: &Path) -> Result<(ZipReader<'static>, Stack)> {
    let m = std::fs::symlink_metadata(path).map_err(|_| invalid())?;
    if !m.file_type().is_file() || m.len() > MAX_ARCHIVE {
        return Err(limit());
    }
    // Admit the actual opened regular file; on Unix a substituted FIFO or
    // symlink must not block the import worker after the path's first stat.
    #[cfg(unix)]
    let file = {
        use rustix::fs::{Mode, OFlags, open};
        std::fs::File::from(
            open(path, OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty())
                .map_err(|_| invalid())?,
        )
    };
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        let file =
            std::fs::OpenOptions::new().read(true).custom_flags(0x0020_0000).open(path).map_err(|_| invalid())?;
        if file.metadata().map_err(|_| invalid())?.file_attributes() & 0x400 != 0 {
            return Err(invalid());
        }
        file
    };
    #[cfg(not(any(unix, windows)))]
    let file = std::fs::File::open(path).map_err(|_| invalid())?;
    let zip = ZipReader::from_file(file, MAX_ARCHIVE, MAX_NODES + 32, MAX_PNG).ok_or_else(invalid)?;
    // Already admitted one exact physical/central record inventory; the
    // physical first file must be uncompressed, independent of CD order.
    if !zip.first_stored_entry("mimetype")
        || zip.size("mimetype") != Some(MIME.len())
        || zip.read("mimetype").as_deref() != Some(MIME.as_bytes())
    {
        return Err(invalid());
    }
    let mut files = BTreeSet::new();
    let mut dirs = BTreeSet::new();
    let mut total = 0u64;
    for e in zip.facts() {
        if e.encrypted || e.compressed > MAX_PNG || files.len() + dirs.len() >= MAX_NODES + 32 {
            return Err(invalid());
        }
        if e.directory {
            let dir = e.name.strip_suffix('/').ok_or_else(invalid)?;
            if e.size != 0
                || !safe_path(dir)
                || !(dir == "Thumbnails" || dir == "data" || dir.starts_with("data/"))
                || !dirs.insert(dir.to_owned())
                || zip.read(e.name).as_deref() != Some(&[][..])
            {
                return Err(invalid());
            }
            continue;
        }
        if !e.plain
            || !(matches!(e.name, "mimetype" | "stack.xml" | MERGED | THUMB) || layer_path(e.name))
            || e.compressed > MAX_PNG
            || e.size > MAX_PNG
            || !files.insert(e.name.to_owned())
        {
            return Err(invalid());
        }
        total = total.checked_add(e.size as u64).ok_or_else(limit)?;
        if total > MAX_TOTAL {
            return Err(limit());
        }
    }
    if zip.size("stack.xml").is_none_or(|n| n > MAX_XML) {
        return Err(invalid());
    }
    let stack = parse_stack(&zip.read("stack.xml").ok_or_else(invalid)?)?;
    let mut required = stack.paths.clone();
    required.extend(["mimetype", "stack.xml", MERGED, THUMB].into_iter().map(str::to_owned));
    if files != required
        || dirs
            .iter()
            .any(|dir| !files.iter().any(|p| p.strip_prefix(dir.as_str()).is_some_and(|r| r.starts_with('/'))))
    {
        return Err(invalid());
    }
    // Required previews are real complete PNGs, never fallback paint.
    let merged = decode_png(&zip.read(MERGED).ok_or_else(invalid)?)?;
    if (merged.w, merged.h) != (stack.w, stack.h) {
        return Err(invalid());
    }
    let thumb = decode_png(&zip.read(THUMB).ok_or_else(invalid)?)?;
    if thumb.w.max(thumb.h) > 256 {
        return Err(invalid());
    }
    Ok((zip, stack))
}

struct Import<'a> {
    zip: &'a ZipReader<'static>,
    w: u32,
    h: u32,
    legacy: bool,
    template: Layer,
    next: u64,
    layers: Vec<Layer>,
    pixels: Vec<(LayerId, Vec<u8>)>,
    selected: Option<LayerId>,
}
impl Import<'_> {
    fn owner(&mut self, p: &Props, kind: LayerKind, parent: Option<LayerId>) -> Layer {
        let id = LayerId(self.next);
        self.next += 1;
        let mut layer = self.template.clone();
        layer.id = id;
        layer.kind = kind;
        layer.parent = parent;
        layer.name = p.name.clone();
        layer.opacity = p.opacity;
        layer.visible = p.visible;
        layer.locked = p.locked;
        if p.selected {
            self.selected = Some(id);
        }
        layer
    }
    fn entry(&mut self, entry: &Entry, parent: Option<LayerId>) -> Result<()> {
        match entry {
            Entry::Paint { props, path, x, y } => {
                let layer = self.owner(props, LayerKind::Paint, parent);
                let image = decode_png(&self.zip.read(path).ok_or_else(invalid)?)?;
                if self.legacy && (image.w != self.w || image.h != self.h) {
                    return Err(unsupported());
                }
                self.pixels.push((layer.id, offset(image, self.w, self.h, *x, *y)?));
                self.layers.push(layer);
            }
            Entry::Group { props, children } => {
                let layer = self.owner(props, LayerKind::Group, parent);
                for child in children.iter().rev() {
                    self.entry(child, Some(layer.id))?;
                }
                self.layers.push(layer);
            }
        }
        Ok(())
    }
}
/// Actual ordinary native layered import. No Gallery folder is allocated
/// until the desktop's existing destination-bound worker succeeds.
pub fn open(path: &Path, file_name: &str) -> Result<Arc<CanvasSession>> {
    let (zip, stack) = archive(path)?;
    let template = Document::new(stack.w, stack.h).layers().first().cloned().ok_or_else(invalid)?;
    let mut into = Import {
        zip: &zip,
        w: stack.w,
        h: stack.h,
        legacy: stack.legacy,
        template,
        next: 1,
        layers: Vec::new(),
        pixels: Vec::new(),
        selected: None,
    };
    for entry in stack.entries.iter().rev() {
        into.entry(entry, None)?;
    }
    let selected = into
        .selected
        .or_else(|| into.layers.iter().rev().find(|l| l.kind == LayerKind::Paint).map(|l| l.id))
        .ok_or_else(invalid)?;
    let mut doc = Document::from_layers(stack.w, stack.h, into.layers.clone(), selected);
    if doc.layers() != into.layers.as_slice() || doc.current() != selected {
        return Err(unsupported());
    }
    doc.background_visible = false;
    doc.dpi = stack.dpi as f32;
    let (name, generated) = match stack.title {
        Some(title) => (title, false),
        None => crate::artwork_title::normalized(file_name, crate::tr(crate::DEFAULT_NAME)),
    };
    Ok(CanvasSession::with_document_title(doc, name, generated, into.pixels))
}

fn xml_name(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // Attribute data is not an attribute delimiter. Preserve the
            // name exactly, but don't consume the reader's raw '=' budget.
            '=' => out.push_str("&#61;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            _ => out.push(c),
        }
    }
    out
}
fn vis(v: bool) -> &'static str {
    if v { "visible" } else { "hidden" }
}
fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    if rgba.len() != dimensions(w, h)? {
        return Err(invalid());
    }
    let mut output = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut output, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let mut writer = enc.write_header().map_err(|_| invalid())?;
        writer.write_image_data(rgba).map_err(|_| invalid())?;
        writer.finish().map_err(|_| invalid())?;
    }
    if output.len() > MAX_PNG {
        return Err(limit());
    }
    Ok(output)
}
struct RenderLayer {
    path: String,
    id: Option<LayerId>,
}
fn xml_tree(
    doc: &Document,
    parent: Option<LayerId>,
    depth: usize,
    seen: &mut BTreeSet<LayerId>,
    xml: &mut String,
    sources: &mut Vec<RenderLayer>,
) -> Result<()> {
    use std::fmt::Write as _;
    if depth > MAX_DEPTH {
        return Err(limit());
    }
    for layer in doc.layers().iter().rev().filter(|l| l.parent == parent) {
        if !seen.insert(layer.id) {
            return Err(invalid());
        }
        let props = format!(
            "name=\"{}\" opacity=\"{}\" visibility=\"{}\" composite-op=\"svg:src-over\" edit-locked=\"{}\"",
            xml_name(&layer.name),
            layer.opacity,
            vis(layer.visible),
            layer.locked
        );
        match layer.kind {
            LayerKind::Group => {
                let prior = sources.len();
                let _ = writeln!(xml, "<stack {props} isolation=\"isolate\">");
                xml_tree(doc, Some(layer.id), depth + 1, seen, xml, sources)?;
                if sources.len() == prior {
                    return Err(unsupported());
                }
                let _ = writeln!(xml, "</stack>");
            }
            LayerKind::Paint => {
                let path = format!("data/layer-{}.png", layer.id.0);
                let _ = writeln!(
                    xml,
                    "<layer {props} src=\"{path}\" x=\"0\" y=\"0\" selected=\"{}\"/>",
                    doc.current() == layer.id
                );
                sources.push(RenderLayer { path, id: Some(layer.id) });
            }
            _ => return Err(unsupported()),
        }
    }
    Ok(())
}
fn export_stack(doc: &Document) -> Result<(String, Vec<RenderLayer>)> {
    use std::fmt::Write as _;
    let full = dimensions(doc.width(), doc.height())?;
    if doc.profile != Profile::Srgb
        || doc.icc.is_some()
        || doc.solo.is_some()
        || !doc.board.is_empty()
        || doc.animation.is_some()
        || doc.layers().len() + usize::from(doc.background_visible) > MAX_NODES
        || !doc.dpi.is_finite()
        || doc.dpi.fract() != 0.0
        || !(1.0..=9999.0).contains(&doc.dpi)
    {
        return Err(unsupported());
    }
    for l in doc.layers() {
        name(&l.name)?;
        if l.kind == LayerKind::Mask
            || l.blend != BlendMode::Normal
            || l.clipped
            || l.private
            || l.drawn_from_data()
            || l.outside.is_some()
            || l.alpha_lock
            || l.reference
            || l.assisted
            || !l.marks.is_empty()
            || !l.opacity.is_finite()
            || !(0.0..=1.0).contains(&l.opacity)
        {
            return Err(unsupported());
        }
    }
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<image version=\"0.0.6\" w=\"{}\" h=\"{}\" xres=\"{}\" yres=\"{}\">\n<stack>\n",
        doc.width(),
        doc.height(),
        doc.dpi as u32,
        doc.dpi as u32
    );
    let mut seen = BTreeSet::new();
    let mut sources = Vec::new();
    xml_tree(doc, None, 1, &mut seen, &mut xml, &mut sources)?;
    if seen.len() != doc.layers().len() || sources.is_empty() {
        return Err(unsupported());
    }
    // A shown Menrva canvas background is actual picture content.
    // Make it an explicitly named bottom raster rather than quietly
    // changing the composite or pretending ORA has its native owner.
    if doc.background_visible {
        let path = "data/canvas-background.png".to_owned();
        let _ = writeln!(
            xml,
            "<layer name=\"Menrva canvas background\" src=\"{path}\" opacity=\"1\" visibility=\"visible\" composite-op=\"svg:src-over\"/>"
        );
        sources.push(RenderLayer { path, id: None });
    }
    xml.push_str("</stack>\n</image>\n");
    xml_budget(xml.as_bytes())?;
    if full as u64 * sources.len() as u64 > MAX_TOTAL {
        return Err(limit());
    }
    Ok((xml, sources))
}
fn mobile(s: String) -> MobileError {
    file_error(crate::message!("writing OpenRaster"), s)
}
impl CanvasSession {
    /// Read actual native ordinary layer/composite pixels; no compatible
    /// raster exchange is labeled as an exact private material project.
    /// Explicit desktop confirmation describes the metadata limitations.
    pub fn export_openraster(&self, path: String) -> std::result::Result<(), MobileError> {
        let run = self.begin_export("OpenRaster");
        let made = (|| {
            {
                let st = self.shared.lock();
                if st.scene.is_some()
                    || st.sphere.is_some()
                    || st.retains_oil_material()
                    || !st.pending_stores.is_empty()
                    || st.canvas.as_ref().is_some_and(|c| !c.stores().is_empty())
                {
                    return Err(mobile(unsupported()));
                }
                // Refuse unsupported structures before even preparing a
                // composite; re-evaluate the actual captured doc below.
                export_stack(&st.doc).map_err(mobile)?;
            }
            let (p, edits) = self.picture(&run)?;
            let (xml, sources) = export_stack(&p.doc).map_err(mobile)?;
            {
                let st = self.shared.lock();
                if st.retains_oil_material()
                    || !st.pending_stores.is_empty()
                    || st.canvas.as_ref().is_some_and(|c| !c.stores().is_empty())
                {
                    return Err(mobile(unsupported()));
                }
            }
            let (w, h) = (p.width, p.height);
            let reader =
                ExportLayers::new(self, &run, edits, sources.iter().filter(|s| s.id.is_some()).count(), (0.1, 0.9));
            let merged = encode_png(w, h, &p.composite).map_err(mobile)?;
            let mut t = p.composite.clone();
            premultiply(&mut t);
            let (tw, th, t) = thumbnail(&t, w, h, 256);
            let thumb = encode_png(tw, th, &t).map_err(mobile)?;
            let bg = p.doc.background.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
            run.stage("writing the file", "")?;
            write_file_atomically(Path::new(&path), |out| {
                let mut zip = ZipWriter::to(out);
                zip.add_aligned("mimetype", MIME.as_bytes(), 1);
                zip.add_aligned("stack.xml", xml.as_bytes(), 1);
                let mut bytes = xml.len() as u64 + merged.len() as u64 + thumb.len() as u64 + MIME.len() as u64;
                for source in sources {
                    let rgba = match source.id {
                        Some(id) => reader.straight(id)?,
                        None => [bg[0], bg[1], bg[2], 255].repeat(w as usize * h as usize),
                    };
                    let png = encode_png(w, h, &rgba).map_err(std::io::Error::other)?;
                    bytes = bytes.checked_add(png.len() as u64).ok_or_else(|| std::io::Error::other(limit()))?;
                    if bytes > MAX_TOTAL {
                        return Err(std::io::Error::other(limit()));
                    }
                    zip.add_aligned(&source.path, &png, 1);
                }
                zip.add_aligned(MERGED, &merged, 1);
                zip.add_aligned(THUMB, &thumb, 1);
                run.stage("writing the file", "")?;
                zip.finish_to().map(|_| ())
            })?;
            self.exported(1.0);
            Ok(())
        })();
        run.end(made, |_| file_said(&path))
    }
}

// Independent test fixtures use an ordinary PNG/ZIP writer and hand-authored
// standard XML, not the ORA exporter under test.
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<image version="0.0.6" w="8" h="8" xres="144" yres="144">
  <stack>
    <stack name="Isolated &amp; nested" opacity="0.5" isolation="isolate">
      <layer name="Hidden" visibility="hidden" edit-locked="true" src="data/hidden.png" x="2" y="3"/>
      <layer name="Rouge – étude" selected="true" src="data/red.png" x="2" y="3"/>
    </stack>
    <layer name="Bottom blue" src="data/base.png"/>
  </stack>
</image>"#;
    fn png(w: u32, h: u32, pixels: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut e = png::Encoder::new(&mut bytes, w, h);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            let mut out = e.write_header().unwrap();
            out.write_image_data(pixels).unwrap();
            out.finish().unwrap();
        }
        bytes
    }
    fn fixture(path: &Path, xml: &str, extra: Option<(&str, &[u8])>) {
        let mut merged = [0, 0, 255, 255].repeat(64);
        for y in 3..5 {
            for x in 2..4 {
                // Independent normal over: alpha(red)=128/255, isolated
                // group alpha multiplier 0.5, over opaque blue.
                merged[(y * 8 + x) * 4..(y * 8 + x) * 4 + 4].copy_from_slice(&[64, 0, 191, 255]);
            }
        }
        let mut zip = ZipWriter::new();
        zip.add_aligned("mimetype", MIME.as_bytes(), 1);
        zip.add("stack.xml", xml.as_bytes());
        zip.add("data/base.png", &png(8, 8, &[0, 0, 255, 255].repeat(64)));
        zip.add("data/red.png", &png(2, 2, &[255, 0, 0, 128].repeat(4)));
        zip.add("data/hidden.png", &png(1, 1, &[0, 255, 0, 255]));
        zip.add(MERGED, &png(8, 8, &merged));
        zip.add(THUMB, &png(8, 8, &merged));
        if let Some((name, data)) = extra {
            zip.add(name, data);
        }
        std::fs::write(path, zip.finish()).unwrap();
    }
    fn root(name: &str) -> PathBuf {
        let p = crate::history_size_tests::folder(name);
        std::fs::create_dir_all(&p).unwrap();
        p
    }
    fn at(p: &[u8], x: usize, y: usize) -> [u8; 4] {
        p[(y * 8 + x) * 4..(y * 8 + x + 1) * 4].try_into().unwrap()
    }

    // Independent fixtures produced entirely in memory with Python's
    // Python 3.12.16 standard zipfile writer, force_zip64=True for XML
    // and PNG entries. Both contain an actual 2x2 opaque red PNG and UTF-8
    // filename. The unseekable writer emits 32-bit descriptors for stored
    // mimetype and the directory, and 64-bit descriptors for each PNG/XML.
    const PYTHON_ORA_PIPE: &str = "UEsDBBQACAAAAK02ml0AAAAAAAAAAAAAAAAIAAAAbWltZXR5cGVpbWFnZS9vcGVucmFzdGVyUEsHCMea8IwQAAAAEAAAAFBLAwQUAAgAAACtNppdAAAAAAAAAAAAAAAABQAAAGRhdGEvUEsHCAAAAAAAAAAAAAAAAFBLAwQtAAgACAAAACEAAAAAAP//////////CQAUAHN0YWNrLnhtbAEAEAAAAAAAAAAAAAAAAAAAAAAAs8nMTUxPVShLLSrOzM+zVTLQM9AzU1Iot1UyUlLIAJMVRanFtkrmQFYljGVnU1ySmJxtZ5OTWJlapJCXmJtqq3S4s6Q0JVVJobgo2VYpJbEkUf/wSpCIXkFeupK+nY0+VI8+2Eo7AFBLBwjsDBQvZwAAAAAAAAB6AAAAAAAAAFBLAwQtAAgICAAAACEAAAAAAP//////////DwAUAGRhdGEvw6l0dWRlLnBuZwEAEAAAAAAAAAAAAAAAAAAAAAAA6wzwc+flkuJiYGDg9fRwCQLSTCDMwQYki7bxqgApQU8Xx5CKOck/zh/4IN8imcDD4H6K/Wd6ZN52oCSDp6ufyzqnhCYAUEsHCGq3RGxFAAAAAAAAAEoAAAAAAAAAUEsDBC0ACAAIAAAAIQAAAAAA//////////8PABQAbWVyZ2VkaW1hZ2UucG5nAQAQAAAAAAAAAAAAAAAAAAAAAADrDPBz5+WS4mJgYOD19HAJAtJMIMzBBiSLtvGqAClBTxfHkIo5yT/OH/gg3yKZwMPgfor9Z3pk3nagJIOnq5/LOqeEJgBQSwcIardEbEUAAAAAAAAASgAAAAAAAABQSwMELQAIAAgAAAAhAAAAAAD//////////xgAFABUaHVtYm5haWxzL3RodW1ibmFpbC5wbmcBABAAAAAAAAAAAAAAAAAAAAAAAOsM8HPn5ZLiYmBg4PX0cAkC0kwgzMEGJIu28aoAKUFPF8eQijnJP84f+CDfIpnAw+B+iv1nemTedqAkg6ern8s6p4QmAFBLBwhqt0RsRQAAAAAAAABKAAAAAAAAAFBLAQIUAxQACAAAAK02ml3HmvCMEAAAABAAAAAIAAAAAAAAAAAAAACAAQAAAABtaW1ldHlwZVBLAQIUAxQACAAAAK02ml0AAAAAAAAAAAAAAAAFAAAAAAAAAAAAEAD9QUYAAABkYXRhL1BLAQItAy0ACAAIAAAAIQDsDBQvZwAAAHoAAAAJAAAAAAAAAAAAAACAAXkAAABzdGFjay54bWxQSwECLQMtAAgICAAAACEAardEbEUAAABKAAAADwAAAAAAAAAAAAAAgAEzAQAAZGF0YS/DqXR1ZGUucG5nUEsBAi0DLQAIAAgAAAAhAGq3RGxFAAAASgAAAA8AAAAAAAAAAAAAAIAB0QEAAG1lcmdlZGltYWdlLnBuZ1BLAQItAy0ACAAIAAAAIQBqt0RsRQAAAEoAAAAYAAAAAAAAAAAAAACAAW8CAABUaHVtYm5haWxzL3RodW1ibmFpbC5wbmdQSwUGAAAAAAYABgBgAQAAFgMAAAAA";
    const PYTHON_ORA_SEEK: &str = "UEsDBBQAAAAAAK02ml3HmvCMEAAAABAAAAAIAAAAbWltZXR5cGVpbWFnZS9vcGVucmFzdGVyUEsDBBQAAAAAAK02ml0AAAAAAAAAAAAAAAAFAAAAZGF0YS9QSwMELQAAAAgAAAAhAOwMFC///////////wkAFABzdGFjay54bWwBABAAegAAAAAAAABnAAAAAAAAALPJzE1MT1UoSy0qzszPs1Uy0DPQM1NSKLdVMlJSyACTFUWpxbZK5kBWJYxlZ1NckpicbWeTk1iZWqSQl5ibaqt0uLOkNCVVSaG4KNlWKSWxJFH/8EqQiF5BXrqSvp2NPlSPPthKOwBQSwMELQAACAgAAAAhAGq3RGz//////////w8AFABkYXRhL8OpdHVkZS5wbmcBABAASgAAAAAAAABFAAAAAAAAAOsM8HPn5ZLiYmBg4PX0cAkC0kwgzMEGJIu28aoAKUFPF8eQijnJP84f+CDfIpnAw+B+iv1nemTedqAkg6ern8s6p4QmAFBLAwQtAAAACAAAACEAardEbP//////////DwAUAG1lcmdlZGltYWdlLnBuZwEAEABKAAAAAAAAAEUAAAAAAAAA6wzwc+flkuJiYGDg9fRwCQLSTCDMwQYki7bxqgApQU8Xx5CKOck/zh/4IN8imcDD4H6K/Wd6ZN52oCSDp6ufyzqnhCYAUEsDBC0AAAAIAAAAIQBqt0Rs//////////8YABQAVGh1bWJuYWlscy90aHVtYm5haWwucG5nAQAQAEoAAAAAAAAARQAAAAAAAADrDPBz5+WS4mJgYOD19HAJAtJMIMzBBiSLtvGqAClBTxfHkIo5yT/OH/gg3yKZwMPgfor9Z3pk3nagJIOnq5/LOqeEJgBQSwECFAMUAAAAAACtNppdx5rwjBAAAAAQAAAACAAAAAAAAAAAAAAAgAEAAAAAbWltZXR5cGVQSwECFAMUAAAAAACtNppdAAAAAAAAAAAAAAAABQAAAAAAAAAAABAA/UE2AAAAZGF0YS9QSwECLQMtAAAACAAAACEA7AwUL2cAAAB6AAAACQAAAAAAAAAAAAAAgAFZAAAAc3RhY2sueG1sUEsBAi0DLQAACAgAAAAhAGq3RGxFAAAASgAAAA8AAAAAAAAAAAAAAIAB+wAAAGRhdGEvw6l0dWRlLnBuZ1BLAQItAy0AAAAIAAAAIQBqt0RsRQAAAEoAAAAPAAAAAAAAAAAAAACAAYEBAABtZXJnZWRpbWFnZS5wbmdQSwECLQMtAAAACAAAACEAardEbEUAAABKAAAAGAAAAAAAAAAAAAAAgAEHAgAAVGh1bWJuYWlscy90aHVtYm5haWwucG5nUEsFBgAAAAAGAAYAYAEAAJYCAAAAAA==";
    // Same real writer with its ZIP64 threshold lowered *only in the
    // fixture process*. Global end records, agreeing classic narrow end
    // fields, size-wide descriptors and an offset-only empty member.
    const PYTHON_ORA_GLOBAL: &str = "UEsDBC0ACAAAAFE3ml0AAAAA//////////8IABQAbWltZXR5cGUBABAAAAAAAAAAAAAAAAAAAAAAAGltYWdlL29wZW5yYXN0ZXJQSwcIx5rwjBAAAAAAAAAAEAAAAAAAAABQSwMEFAAIAAAAUTeaXQAAAAAAAAAAAAAAAAUAAABkYXRhL1BLBwgAAAAAAAAAAAAAAABQSwMELQAIAAgAUTeaXQAAAAD//////////wkAFABzdGFjay54bWwBABAAAAAAAAAAAAAAAAAAAAAAALPJzE1MT1UoSy0qzszPs1Uy0DPQM1NSKLdVMlJSyACTFUWpxbZK5kBWJYxlZ1NckpicbWeTk1iZWqSQl5ibaqt0uLOkNCVVSaG4KNlWKSWxJFH/8EqQiF5BXrqSvp2NPlSPPthKOwBQSwcI7AwUL2cAAAAAAAAAegAAAAAAAABQSwMELQAICAgAUTeaXQAAAAD//////////w8AFABkYXRhL8OpdHVkZS5wbmcBABAAAAAAAAAAAAAAAAAAAAAAAOsM8HPn5ZLiYmBg4PX0cAkC0kwgzMEGJIu28aoAKUFPF8eQijnJP84f+CDfIpnAw+B+iv1nemTedqAkg6ern8s6p4QmAFBLBwhqt0RsRQAAAAAAAABKAAAAAAAAAFBLAwQtAAgACABRN5pdAAAAAP//////////DwAUAG1lcmdlZGltYWdlLnBuZwEAEAAAAAAAAAAAAAAAAAAAAAAA6wzwc+flkuJiYGDg9fRwCQLSTCDMwQYki7bxqgApQU8Xx5CKOck/zh/4IN8imcDD4H6K/Wd6ZN52oCSDp6ufyzqnhCYAUEsHCGq3RGxFAAAAAAAAAEoAAAAAAAAAUEsDBC0ACAAIAFE3ml0AAAAA//////////8YABQAVGh1bWJuYWlscy90aHVtYm5haWwucG5nAQAQAAAAAAAAAAAAAAAAAAAAAADrDPBz5+WS4mJgYOD19HAJAtJMIMzBBiSLtvGqAClBTxfHkIo5yT/OH/gg3yKZwMPgfor9Z3pk3nagJIOnq5/LOqeEJgBQSwcIardEbEUAAAAAAAAASgAAAAAAAABQSwECLQMtAAgAAABRN5pdx5rwjP//////////CAAUAAAAAAAAAAAAgAEAAAAAbWltZXR5cGUBABAAEAAAAAAAAAAQAAAAAAAAAFBLAQItAy0ACAAAAFE3ml0AAAAAAAAAAAAAAAAFAAwAAAAAAAAAEAD9Qf////9kYXRhLwEACABiAAAAAAAAAFBLAQItAy0ACAAIAFE3ml3sDBQv//////////8JABwAAAAAAAAAAACAAf////9zdGFjay54bWwBABgAegAAAAAAAABnAAAAAAAAAJUAAAAAAAAAUEsBAi0DLQAICAgAUTeaXWq3RGz//////////w8AHAAAAAAAAAAAAIAB/////2RhdGEvw6l0dWRlLnBuZwEAGABKAAAAAAAAAEUAAAAAAAAATwEAAAAAAABQSwECLQMtAAgACABRN5pdardEbP//////////DwAcAAAAAAAAAAAAgAH/////bWVyZ2VkaW1hZ2UucG5nAQAYAEoAAAAAAAAARQAAAAAAAADtAQAAAAAAAFBLAQItAy0ACAAIAFE3ml1qt0Rs//////////8YABwAAAAAAAAAAACAAf////9UaHVtYm5haWxzL3RodW1ibmFpbC5wbmcBABgASgAAAAAAAABFAAAAAAAAAIsCAAAAAAAAUEsGBiwAAAAAAAAALQAtAAAAAAAAAAAABgAAAAAAAAAGAAAAAAAAAPABAAAAAAAAMgMAAAAAAABQSwYHAAAAACIFAAAAAAAAAQAAAFBLBQYAAAAABgAGAPABAAAyAwAAAAA=";

    fn z16(bytes: &[u8], at: usize) -> u16 {
        u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap())
    }
    fn z32(bytes: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    }
    fn put16(bytes: &mut [u8], at: usize, n: u16) {
        bytes[at..at + 2].copy_from_slice(&n.to_le_bytes());
    }
    fn put32(bytes: &mut [u8], at: usize, n: u32) {
        bytes[at..at + 4].copy_from_slice(&n.to_le_bytes());
    }
    #[derive(Clone)]
    struct FixtureRecord {
        name: String,
        central: usize,
        local: usize,
        body: usize,
        compressed: usize,
    }

    // All local/central positions in these small generated test fixtures
    // (wide LOCAL headers are handled; their central fields fit u32).
    fn fixture_records(bytes: &[u8]) -> (usize, usize, Vec<FixtureRecord>) {
        let end = bytes.len() - 22;
        assert_eq!(z32(bytes, end), 0x0605_4B50);
        let directory = z32(bytes, end + 16) as usize;
        let mut at = directory;
        let mut records = Vec::new();
        for _ in 0..z16(bytes, end + 10) {
            assert_eq!(z32(bytes, at), 0x0201_4B50);
            let n = z16(bytes, at + 28) as usize;
            let name = std::str::from_utf8(&bytes[at + 46..at + 46 + n]).unwrap().to_owned();
            let local = z32(bytes, at + 42) as usize;
            assert_eq!(z32(bytes, local), 0x0403_4B50);
            let body = local + 30 + z16(bytes, local + 26) as usize + z16(bytes, local + 28) as usize;
            records.push(FixtureRecord { name, central: at, local, body, compressed: z32(bytes, at + 20) as usize });
            at += 46 + n + z16(bytes, at + 30) as usize + z16(bytes, at + 32) as usize;
        }
        assert_eq!(at, end);
        (directory, end, records)
    }
    fn fixture_record(bytes: &[u8], name: &str) -> FixtureRecord {
        fixture_records(bytes).2.into_iter().find(|r| r.name == name).unwrap()
    }

    // Modify only a synthetic fixture at a data/descriptor boundary.
    // Update every actual subsequent local offset and the directory start,
    // so negative cases cannot accidentally fail mere Zip offset mismatch.
    fn fixture_splice(bytes: &[u8], at: usize, remove: usize, insert: &[u8]) -> Vec<u8> {
        let (directory, end, records) = fixture_records(bytes);
        assert!(at + remove <= directory);
        let shift = |p: usize| if p >= at + remove { p - remove + insert.len() } else { p };
        let mut out = bytes.to_vec();
        out.splice(at..at + remove, insert.iter().copied());
        for r in records {
            put32(&mut out, shift(r.central) + 42, shift(r.local) as u32);
        }
        put32(&mut out, shift(end) + 16, shift(directory) as u32);
        out
    }

    #[test]
    fn actual_openraster_python_streaming_and_seekable_zip64_descriptor_controls() {
        use crate::history_size_tests::{gpu, show};
        let gpu = gpu().expect("actual native GPU required for independent Python ORA witness");
        let dir = root("openraster-strict-python");
        let seek = menrva_engine::base64::decode(PYTHON_ORA_SEEK).unwrap();
        let pipe = menrva_engine::base64::decode(PYTHON_ORA_PIPE).unwrap();
        let global = menrva_engine::base64::decode(PYTHON_ORA_GLOBAL).unwrap();
        let mut unsigned = pipe.clone();
        // Strip exactly the optional signatures from one conventional 32-bit
        // descriptor and one LOCAL Zip64 64-bit descriptor; all offsets
        // coherent, CRC and actual sizes unchanged.
        for name in ["mimetype", "stack.xml"] {
            let r = fixture_record(&unsigned, name);
            let at = r.body + r.compressed;
            assert_eq!(z32(&unsigned, at), 0x0807_4B50);
            unsigned = fixture_splice(&unsigned, at, 4, &[]);
        }
        for (n, bytes) in [("seekable", seek), ("stream", pipe), ("unsigned", unsigned), ("global", global)] {
            let file = dir.join(format!("{n}.ora"));
            std::fs::write(&file, &bytes).unwrap();
            let (zip, stack) = archive(&file).unwrap();
            assert!(zip.first_stored_entry("mimetype"));
            assert_eq!((stack.w, stack.h), (2, 2));
            assert!(zip.names().any(|name| name == "data/étude.png"));
            drop(zip);
            let session = open(&file, n).unwrap();
            show(&session, &gpu);
            {
                let mut st = session.shared.lock();
                let st = &mut *st;
                let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
                c.render(g, &mut st.doc, None);
                let [layer] = st.doc.layers() else { panic!("actual one-layer ORA") };
                assert_eq!(layer.name, "Étude");
                assert_eq!(c.read_layer(g, layer.id).unwrap(), [255, 0, 0, 255].repeat(4));
                assert_eq!(c.read_composite(g).unwrap(), [255, 0, 0, 255].repeat(4));
            }
            assert_eq!(std::fs::read(&file).unwrap(), bytes);
        }
        assert_eq!(gpu.errors(), 0);
        std::fs::remove_dir_all(dir).unwrap();
        eprintln!("NATIVE OPENRASTER EXACT ZIP PYTHON ZIP64 AND DESCRIPTORS EXECUTED");
    }

    #[test]
    fn openraster_refuses_exact_local_central_descriptor_and_deflate_disagreement() {
        let dir = root("openraster-strict-byte-mutations");
        let original = dir.join("original.ora");
        fixture(&original, XML, None);
        let good = std::fs::read(&original).unwrap();
        assert!(archive(&original).is_ok());
        let r = fixture_record(&good, "stack.xml");
        assert_eq!(z16(&good, r.local + 8), 8);
        let mut bads = Vec::new();
        // Local crc, compressed/uncompressed sizes, method or descriptor
        // flag conflict. The directory-led older reader still sees XML.
        for delta in [6usize, 8, 14, 18, 22] {
            let mut b = good.clone();
            b[r.local + delta] ^= 1;
            bads.push(b);
        }
        // Both headers say bit3 set with zero local placeholders, but no
        // actual descriptor exists between the two physical records.
        let mut no_descriptor = good.clone();
        let flags = z16(&no_descriptor, r.local + 6) | 8;
        put16(&mut no_descriptor, r.local + 6, flags);
        put16(&mut no_descriptor, r.central + 8, flags);
        no_descriptor[r.local + 14..r.local + 26].fill(0);
        bads.push(no_descriptor);
        // A valid DEFLATE prefix plus extra bytes or a second complete
        // raw stream. Both local and central sizes and every subsequent
        // physical offset are exactly adjusted. Only complete input
        // decoding can detect this, not CRC/decompressed length alone.
        for suffix in [vec![0xA5, 0x5A], miniz_oxide::deflate::compress_to_vec(b"second", 6)] {
            let mut b = fixture_splice(&good, r.body + r.compressed, 0, &suffix);
            let now = fixture_record(&b, "stack.xml");
            put32(&mut b, now.local + 18, (r.compressed + suffix.len()) as u32);
            put32(&mut b, now.central + 20, (r.compressed + suffix.len()) as u32);
            bads.push(b);
        }
        for (i, bytes) in bads.into_iter().enumerate() {
            let old = menrva_engine::zip::ZipReader::new(&bytes).unwrap();
            assert!(old.names_agree());
            assert_eq!(old.read("stack.xml").as_deref(), Some(XML.as_bytes()), "old prefix/header salvage control {i}");
            let file = dir.join(format!("bad-{i}.ora"));
            std::fs::write(&file, &bytes).unwrap();
            assert!(open(&file, "refused").is_err(), "actual ORA import refuses {i}");
            assert_eq!(std::fs::read(&file).unwrap(), bytes);
        }

        // Exact signed Zip64 descriptor and placeholder extra-field
        // mutations of the independent unseekable Python ZIP.
        let pipe = menrva_engine::base64::decode(PYTHON_ORA_PIPE).unwrap();
        let r = fixture_record(&pipe, "stack.xml");
        let at = r.body + r.compressed;
        assert_eq!(z32(&pipe, at), 0x0807_4B50);
        let local_extra = r.local + 30 + z16(&pipe, r.local + 26) as usize;
        assert_eq!(z16(&pipe, local_extra), 1);
        for (i, point) in [at + 4, at + 8, at + 16, local_extra, local_extra + 4].into_iter().enumerate() {
            let mut b = pipe.clone();
            b[point] ^= 1;
            let old = menrva_engine::zip::ZipReader::new(&b).unwrap();
            assert_eq!(old.read("stack.xml"), menrva_engine::zip::ZipReader::new(&pipe).unwrap().read("stack.xml"));
            let file = dir.join(format!("bad-descriptor-{i}.ora"));
            std::fs::write(&file, &b).unwrap();
            assert!(open(&file, "refused").is_err(), "wrong CRC/size or conflicting/missing Zip64 local extra {i}");
            assert_eq!(std::fs::read(&file).unwrap(), b);
        }
        assert_eq!(std::fs::read(&original).unwrap(), good);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn openraster_name_escape_and_raw_xml_budgets_are_symmetric() {
        let original = "Study == <&> \"' \t\n\r é 雪 🦋";
        assert_eq!(name(original).unwrap(), original);
        let escaped = xml_name(original);
        assert!(escaped.contains("&#61;&#61;"));
        assert!(!escaped.contains('='));
        let xml = format!(
            "<image version=\"0.0.6\" w=\"1\" h=\"1\"><stack><layer name=\"{escaped}\" src=\"data/x.png\"/></stack></image>"
        );
        let parsed = parse_stack(xml.as_bytes()).unwrap();
        let [Entry::Paint { props, .. }] = parsed.entries.as_slice() else { panic!("one paint layer") };
        assert_eq!(props.name, original);
        for bad in ["a\0b", "a\u{000b}b", "a\u{0085}b", "a\u{fffe}b", "a\u{ffff}b"] {
            assert!(name(bad).is_err());
        }
        assert!(xml_budget(&vec![b'='; 2048]).is_ok());
        assert!(xml_budget(&vec![b'='; 2049]).is_err());
        assert!(xml_budget(&vec![b'<'; 1024]).is_ok());
        assert!(xml_budget(&vec![b'<'; 1025]).is_err());
        assert!(xml_budget(&vec![b' '; MAX_XML]).is_ok());
        assert!(xml_budget(&vec![b' '; MAX_XML + 1]).is_err());
        // Genuine attribute delimiters remain bounded before parser allocation.
        let flood = (0..2049).map(|i| format!(" a{i}=\"x\"")).collect::<String>();
        let oversized = format!("<image {flood} w=\"1\" h=\"1\"><stack><layer src=\"data/x.png\"/></stack></image>");
        assert!(oversized.len() < MAX_XML);
        assert!(parse_stack(oversized.as_bytes()).is_err());
        // Escaping may expand valid metadata past MAX_XML. Refuse rather than
        // publish output which we cannot subsequently import or truncate names.
        let mut doc = Document::new(1, 1);
        doc.background_visible = false;
        doc.dpi = 144.0;
        for n in 0..MAX_NODES {
            let id = if n == 0 { doc.current() } else { doc.add_layer() };
            assert!(doc.rename(id, &"=".repeat(256)));
        }
        assert!(export_stack(&doc).is_err());
    }

    #[test]
    fn actual_openraster_self_export_preserves_equals_names_and_refuses_invalid_xml() {
        use crate::history_size_tests::{gpu, show, text};
        let gpu = gpu().expect("actual native GPU required for OpenRaster name roundtrip");
        let dir = root("openraster-equals-native");
        let mut doc = Document::new(8, 8);
        doc.background_visible = false;
        doc.dpi = 144.0;
        let mut expected = Vec::new();
        let mut source_pixels = Vec::new();
        let mut composite = vec![0; 8 * 8 * 4];
        // Each name is <=256 characters, yet together the literal equals
        // in names alone would exceed the reader's untouched 2048-byte guard.
        for i in 0..12u8 {
            let id = if i == 0 { doc.current() } else { doc.add_layer() };
            let label = format!("Study {i:02} {} <&> \"' \t\n\r é 雪 🦋", "=".repeat(200));
            assert!(doc.rename(id, &label));
            let colour = [i * 17, 255 - i * 11, 60, 255];
            let at = usize::from(i) * 4;
            let mut pixels = vec![0; 8 * 8 * 4];
            pixels[at..at + 4].copy_from_slice(&colour);
            composite[at..at + 4].copy_from_slice(&colour);
            expected.push((label, pixels.clone()));
            source_pixels.push((id, pixels));
        }
        assert!(expected.iter().map(|(name, _)| name.matches('=').count()).sum::<usize>() > 2048);
        let s = CanvasSession::with_document(doc, "Equals name study".to_owned(), source_pixels);
        show(&s, &gpu);
        let snapshot = |session: &CanvasSession| {
            let mut guard = session.shared.lock();
            let state = &mut *guard;
            let (c, g) = (state.canvas.as_mut().unwrap(), state.gpu.as_ref().unwrap());
            c.render(g, &mut state.doc, None);
            let layers =
                state.doc.layers().iter().map(|l| (l.name.clone(), c.read_layer(g, l.id).unwrap())).collect::<Vec<_>>();
            let chosen = state.doc.layer(state.doc.current()).unwrap().name.clone();
            (layers, c.read_composite(g).unwrap(), chosen, state.doc.dpi)
        };
        let before = (expected, composite, format!("Study 11 {} <&> \"' \t\n\r é 雪 🦋", "=".repeat(200)), 144.0);
        assert_eq!(snapshot(&s), before);
        let target = dir.join("roundtrip.ora");
        let edits = s.edits();
        // The public native export and import owners, not a replacement codec.
        s.export_openraster(text(&target)).unwrap();
        assert_eq!(s.edits(), edits);
        assert_eq!(snapshot(&s), before);
        let (zip, stack) = archive(&target).unwrap();
        let xml = zip.read("stack.xml").unwrap();
        assert_eq!(std::str::from_utf8(&xml).unwrap().matches("&#61;").count(), 2400);
        assert!(xml.iter().filter(|&&b| b == b'=').count() <= 2048);
        assert_eq!(stack.entries.len(), 12);
        assert_eq!(decode_png(&zip.read(MERGED).unwrap()).unwrap().rgba, before.1);
        drop(zip);
        let reopened = super::open(&target, "reopened equals name").unwrap();
        show(&reopened, &gpu);
        assert_eq!(snapshot(&reopened), before);
        drop(reopened);
        // Native names are not all representable by XML 1.0. Reject before
        // writing, leaving existing destinations and the source intact.
        let original = std::fs::read(&target).unwrap();
        let id = s.shared.lock().doc.current().0;
        for bad in ["a\0b", "a\u{000b}b", "a\u{fffe}b", "a\u{ffff}b"] {
            assert!(s.rename_layer(id, bad.to_owned()));
            let missing = dir.join("refused.ora");
            let edits = s.edits();
            assert!(s.export_openraster(text(&missing)).is_err());
            assert!(!missing.exists());
            assert!(s.export_openraster(text(&target)).is_err());
            assert_eq!(std::fs::read(&target).unwrap(), original);
            assert_eq!(s.edits(), edits);
            assert!(s.layers().iter().any(|layer| layer.name == bad));
        }
        assert_eq!(gpu.errors(), 0);
        drop(s);
        std::fs::remove_dir_all(dir).unwrap();
        eprintln!(
            "OPENRASTER EQUALS NAMES NATIVE EXECUTED: 12 exact layers and pixels, selected layer/DPI, unchanged output on invalid XML names"
        );
    }

    #[test]
    fn actual_openraster_native_offset_isolated_group_layer_roundtrip() {
        use crate::history_size_tests::{gpu, opened, show, text};
        let gpu = gpu().expect("actual native GPU required for OpenRaster composite witness");
        let root = root("openraster-native");
        let source = root.join("source.ora");
        fixture(&source, XML, None);
        let original = std::fs::read(&source).unwrap();
        let s = open(&source, "source").unwrap();
        show(&s, &gpu);
        let snapshot = |s: &CanvasSession| {
            let mut guard = s.shared.lock();
            let state = &mut *guard;
            let (c, g) = (state.canvas.as_mut().unwrap(), state.gpu.as_ref().unwrap());
            c.render(g, &mut state.doc, None);
            let pixels = state.doc.pixel_layer_ids().map(|id| (id, c.read_layer(g, id).unwrap())).collect::<Vec<_>>();
            (state.doc.clone(), pixels, c.read_composite(g).unwrap())
        };
        let before = snapshot(&s);
        let layers = before.0.layers();
        assert_eq!(
            layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
            ["Bottom blue", "Rouge – étude", "Hidden", "Isolated & nested"]
        );
        let (red, hidden, group) = (&layers[1], &layers[2], &layers[3]);
        assert_eq!(red.parent, Some(group.id));
        assert_eq!(hidden.parent, Some(group.id));
        assert_eq!(group.kind, LayerKind::Group);
        assert_eq!(group.opacity, 0.5);
        assert!(!hidden.visible && hidden.locked);
        assert_eq!(before.0.current(), red.id);
        assert_eq!(before.0.dpi, 144.0);
        assert!(!before.0.background_visible);
        let red_pixels = before.1.iter().find(|(id, _)| *id == red.id).unwrap();
        assert_eq!(at(&red_pixels.1, 2, 3), [128, 0, 0, 128]);
        assert_eq!(at(&red_pixels.1, 1, 3), [0; 4]);
        assert_eq!(at(&before.2, 0, 0), [0, 0, 255, 255]);
        let p = at(&before.2, 2, 3);
        assert!(
            p[0].abs_diff(64) <= 1 && p[1] == 0 && p[2].abs_diff(191) <= 1 && p[3] == 255,
            "independent source-over reference versus real native composite: {p:?}"
        );
        let native = root.join("native");
        assert!(s.save_if_idle(text(&native)).unwrap());
        let re = opened(&native, &gpu);
        assert_eq!(snapshot(&re), before);
        drop(re);
        let edits = s.edits();
        let target = root.join("native-export.ora");
        s.export_openraster(text(&target)).unwrap();
        assert_eq!(s.edits(), edits);
        assert_eq!(snapshot(&s), before);
        let (zip, stack) = archive(&target).unwrap();
        assert!(zip.first_stored_entry("mimetype"));
        assert_eq!(zip.read("mimetype").unwrap(), b"image/openraster");
        assert_eq!((stack.w, stack.h, stack.dpi), (8, 8, 144));
        let merged = decode_png(&zip.read(MERGED).unwrap()).unwrap();
        assert_eq!(merged.rgba, before.2);
        let thumb = decode_png(&zip.read(THUMB).unwrap()).unwrap();
        assert_eq!((thumb.w, thumb.h), (8, 8));
        drop(zip);
        let again = open(&target, "roundtrip").unwrap();
        show(&again, &gpu);
        assert_eq!(snapshot(&again), before);
        drop(again);
        // Unsupported native change is refused by the actual export owner,
        // not substituted with its merged image.
        assert!(s.set_layer_blend(red.id.0, BlendMode::Multiply.id()));
        let bad = root.join("unsupported.ora");
        assert!(s.export_openraster(text(&bad)).is_err());
        assert!(!bad.exists());
        assert!(s.set_layer_blend(red.id.0, BlendMode::Normal.id()));
        // A native visible canvas background becomes the disclosed ordinary
        // bottom raster, with its own actual exact color and no lost pixels.
        assert!(s.set_background_color(0.2, 0.4, 0.6, true));
        assert!(s.set_background_visible(true));
        let bg = root.join("background.ora");
        s.export_openraster(text(&bg)).unwrap();
        let bg_session = open(&bg, "background").unwrap();
        show(&bg_session, &gpu);
        let back = snapshot(&bg_session);
        let new_bottom = back.0.layers().first().unwrap();
        assert_eq!(new_bottom.name, "Menrva canvas background");
        let raw = back.1.iter().find(|(id, _)| *id == new_bottom.id).unwrap();
        assert!(raw.1.as_chunks::<4>().0.iter().all(|p| *p == [51, 102, 153, 255]));
        assert_eq!(back.2, snapshot(&s).2);
        assert_eq!(std::fs::read(&source).unwrap(), original);
        assert_eq!(gpu.errors(), 0);
        drop(bg_session);
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
        eprintln!(
            "OPENRASTER NATIVE EXECUTED: real nested render, offset, hidden/locked layers, DPI, ordinary native project and ORA roundtrip, visible background, unsupported refusal"
        );
    }

    #[test]
    fn actual_openraster_gimp_304_full_canvas_preserves_pixels_and_refuses_inconsistent_offset() {
        use crate::history_size_tests::{gpu, show, text};
        let gpu = gpu().expect("actual native GPU required for independent GIMP witness");
        let dir = root("openraster-gimp304");
        let source = dir.join("gimp.ora");
        let original = include_bytes!("../../tests/fixtures/openraster/gimp-3.0.4-full-canvas.ora");
        std::fs::write(&source, original).unwrap();
        let session = open(&source, "GIMP witness").unwrap();
        show(&session, &gpu);
        {
            let mut guard = session.shared.lock();
            let state = &mut *guard;
            let (c, g) = (state.canvas.as_mut().unwrap(), state.gpu.as_ref().unwrap());
            c.render(g, &mut state.doc, None);
            assert_eq!((state.doc.width(), state.doc.height()), (16, 12));
            assert!(!state.doc.background_visible);
            let layers = state.doc.layers();
            assert_eq!(layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Rouge – étude", "Blue test"]);
            let red = c.read_layer(g, layers[0].id).unwrap();
            let blue = c.read_layer(g, layers[1].id).unwrap();
            let merged = c.read_composite(g).unwrap();
            for y in 0..12 {
                for x in 0..16 {
                    let r = if (1..7).contains(&x) && (1..7).contains(&y) { [255, 0, 0, 255] } else { [0; 4] };
                    let b = if (8..12).contains(&x) && (2..6).contains(&y) { [0, 0, 255, 255] } else { [0; 4] };
                    let i = (y * 16 + x) * 4;
                    assert_eq!(red[i..i + 4], r);
                    assert_eq!(blue[i..i + 4], b);
                    assert_eq!(merged[i..i + 4], if b[3] > 0 { b } else { r });
                }
            }
        }
        let target = dir.join("roundtrip.ora");
        session.export_openraster(text(&target)).unwrap();
        let (zip, _) = archive(&target).unwrap();
        let checked = decode_png(&zip.read(MERGED).unwrap()).unwrap();
        assert_eq!((checked.w, checked.h), (16, 12));
        assert_eq!(&checked.rgba[(11 * 16 + 15) * 4..(11 * 16 + 16) * 4], &[0; 4]);
        let bad = dir.join("inconsistent-offset.ora");
        let original_bad = include_bytes!("../../tests/fixtures/openraster/gimp-3.0.4-offset-inconsistent.ora");
        std::fs::write(&bad, original_bad).unwrap();
        assert!(open(&bad, "inconsistent").is_err());
        assert_eq!(std::fs::read(&source).unwrap(), original);
        assert_eq!(std::fs::read(&bad).unwrap(), original_bad);
        assert_eq!(gpu.errors(), 0);
        drop(session);
        std::fs::remove_dir_all(dir).unwrap();
        eprintln!(
            "GIMP 3.0.4 OPENRASTER NATIVE EXECUTED: real exported layers, all pixel/alpha expectations, Unicode, no background fill, inconsistent offset refusal"
        );
    }

    #[test]
    fn openraster_legacy_metadata_admission_stays_bounded() {
        assert!(parse_stack(br#"<image w="2" h="2"><stack><layer src="data/x.png"/></stack></image>"#).is_ok());
        assert!(
            parse_stack(br#"<image version="9" w="2" h="2"><stack><layer src="data/x.png"/></stack></image>"#).is_err()
        );
        assert!(thumbnail_only_exif(b"II*\0\x08\0\0\0\0\0\0\0\0\0"));
        // TIFF primary IFD with a real nonidentity orientation entry.
        assert!(!thumbnail_only_exif(b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0"));
        assert!(!thumbnail_only_exif(b"II*\0\xff\xff\xff\xff"));
        assert!(!thumbnail_only_exif(b"II*\0\x08\0\0\0\0\0\xff\xff\xff\xff"));
        let dir = root("openraster-gimp-metadata");
        let path = dir.join("original.ora");
        std::fs::write(&path, include_bytes!("../../tests/fixtures/openraster/gimp-3.0.4-full-canvas.ora")).unwrap();
        let (zip, _) = archive(&path).unwrap();
        let png = zip.read("data/000.png").unwrap();
        let replace = |kind: &[u8; 4], body: &[u8]| {
            let mut i = 8;
            loop {
                let n = be32(&png[i..i + 4]).unwrap() as usize;
                if &png[i + 4..i + 8] == kind {
                    let mut chunk = Vec::new();
                    chunk.extend_from_slice(&(body.len() as u32).to_be_bytes());
                    chunk.extend_from_slice(kind);
                    chunk.extend_from_slice(body);
                    let crc = menrva_engine::zip::crc32(&chunk[4..]);
                    chunk.extend_from_slice(&crc.to_be_bytes());
                    let mut out = png[..i].to_vec();
                    out.extend_from_slice(&chunk);
                    out.extend_from_slice(&png[i + n + 12..]);
                    return out;
                }
                i += n + 12;
            }
        };
        let valid = decode_png(&png).unwrap();
        let changed = decode_png(&replace(b"bKGD", &[0, 42, 0, 3, 0, 19])).unwrap();
        assert_eq!(changed.rgba, valid.rgba);
        assert!(decode_png(&replace(b"bKGD", &[1, 0, 0, 0, 0, 0])).is_err());
        assert!(decode_png(&replace(b"bKGD", &[0, 0])).is_err());
        assert!(
            decode_png(&replace(b"eXIf", b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0")).is_err()
        );
        assert!(decode_png(&replace(b"gAMA", &[0, 0, 0, 1])).is_err());
        drop(zip);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn openraster_strict_idat_stream_refuses_real_rgb_and_rgba_import() {
        let root = root("openraster-idat-boundary");
        let path = root.join("layer.ora");
        let image = |colour_type, channels: usize| {
            let mut bytes = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
                encoder.set_color(colour_type);
                encoder.set_depth(png::BitDepth::Eight);
                let mut writer = encoder.write_header().unwrap();
                let px = if channels == 3 {
                    vec![17, 32, 75, 191, 80, 132]
                } else {
                    vec![17, 32, 75, 255, 191, 80, 132, 255]
                };
                writer.write_image_data(&px).unwrap();
                writer.finish().unwrap();
            }
            bytes
        };
        for (colour, channels) in [(png::ColorType::Rgb, 3), (png::ColorType::Rgba, 4)] {
            let good = image(colour, channels);
            let expected = [17, 32, 75, 255, 191, 80, 132, 255];
            assert_eq!(decode_png(&good).unwrap().rgba, expected);
            let mut at = 8usize;
            let mut last = None;
            while at < good.len() {
                let len = u32::from_be_bytes(good[at..at + 4].try_into().unwrap()) as usize;
                if &good[at + 4..at + 8] == b"IDAT" && len > 0 {
                    last = Some((at, len));
                }
                at += 12 + len;
            }
            let (at, len) = last.unwrap();
            assert!(len >= 4);
            let original = &good[at + 8..at + 8 + len];
            let changed = |body: &[u8]| {
                let mut bytes = good[..at].to_vec();
                bytes.extend_from_slice(&(body.len() as u32).to_be_bytes());
                let from = bytes.len();
                bytes.extend_from_slice(b"IDAT");
                bytes.extend_from_slice(body);
                let crc = menrva_engine::zip::crc32(&bytes[from..]);
                bytes.extend_from_slice(&crc.to_be_bytes());
                bytes.extend_from_slice(&good[at + 12 + len..]);
                bytes
            };
            let mut adler = original.to_vec();
            *adler.last_mut().unwrap() ^= 1;
            let mut extra = original.to_vec();
            extra.push(0);
            let xml=br#"<image version="0.0.6" w="2" h="1"><stack><layer name="Exact study" src="data/layer.png"/></stack></image>"#;
            let pack = |layer: &[u8]| {
                let mut zip = ZipWriter::new();
                zip.add_aligned("mimetype", MIME.as_bytes(), 1);
                zip.add("stack.xml", xml);
                zip.add("data/layer.png", layer);
                zip.add(MERGED, &good);
                zip.add(THUMB, &good);
                std::fs::write(&path, zip.finish()).unwrap();
            };
            pack(&good);
            let canvas = open(&path, "Valid exact stream").unwrap();
            assert_eq!((canvas.info().width, canvas.info().height), (2, 1));
            drop(canvas);
            // Every damage keeps the complete IEND and recomputes the
            // PNG chunk CRC. Only the actual IDAT stream is invalid.
            for broken in [changed(&adler), changed(&original[..len - 1]), changed(&extra)] {
                assert!(png_tags(&broken).is_ok());
                assert!(decode_png(&broken).is_err());
                pack(&broken);
                assert!(open(&path, "bad").is_err());
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn openraster_refuses_unowned_xml_zip_png_and_visual_semantics() {
        let root = root("openraster-refusal");
        let path = root.join("bad.ora");
        for xml in [
            XML.replace("isolate", "auto"),
            XML.replace("src=\"data/red.png\"", "src=\"data/red.png\" composite-op=\"svg:multiply\""),
            XML.replace("x=\"2\" y=\"3\"", "x=\"-1\" y=\"3\""),
            XML.replace("yres=\"144\"", "yres=\"72\""),
            XML.replace("<layer name=\"Hidden\"", "<text name=\"Hidden\""),
            XML.replace("data/red.png", "../red.png"),
            XML.replace("data/red.png", "data/hidden.png"),
            XML.replace("<image ", "<!DOCTYPE image SYSTEM 'https://example.invalid/ref'><image "),
            XML.replace("selected=\"true\"", "selected=\"true\" unsupported=\"true\""),
        ] {
            fixture(&path, &xml, None);
            assert!(open(&path, "bad").is_err(), "{xml}");
        }
        for entry in ["../escape.png", "data/unused.png", "data/red.png"] {
            fixture(&path, XML, Some((entry, b"not another native layer")));
            assert!(open(&path, "bad").is_err());
        }
        // First file is not mimetype, although the later field is exact.
        let mut wrong = ZipWriter::new();
        wrong.add("stack.xml", XML.as_bytes());
        wrong.add_aligned("mimetype", MIME.as_bytes(), 1);
        std::fs::write(&path, wrong.finish()).unwrap();
        assert!(open(&path, "bad").is_err());
        // Unsupported transfer metadata, never guessed sRGB.
        let mut bytes = png(1, 1, &[1, 2, 3, 255]);
        let mut chunk = Vec::new();
        chunk.extend_from_slice(&4u32.to_be_bytes());
        chunk.extend_from_slice(b"gAMA");
        chunk.extend_from_slice(&50000u32.to_be_bytes());
        chunk.extend_from_slice(&menrva_engine::zip::crc32(&chunk[4..]).to_be_bytes());
        bytes.splice(33..33, chunk);
        assert!(decode_png(&bytes).is_err());
        assert!(decode_png(&bytes[..bytes.len() - 7]).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
