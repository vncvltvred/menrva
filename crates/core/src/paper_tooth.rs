//! Paper / Tooth Studio: bounded, explicitly normalized numerical
//! studies, separate from the current brush/paper renderer. Native
//! artistic height tiles and real brush stamps can be captured
//! read-only. Absorption and axial fiber fields are independently
//! generated or explicitly declared by the user, never inferred from
//! a photograph or a height map. No water solver, actual paint mass,
//! pigment chemistry, or measured paper/microscopy claim.
pub mod surface_partition;

use crate::{
    CanvasSession,
    colour_education::{decode, encode},
};
use sha2::{Digest, Sha256};
use std::{
    io::{Cursor, Read},
    path::Path,
};

pub const SIDE: usize = 128;
pub const CELLS: usize = SIDE * SIDE;
pub const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;
const NATIVE_SIDE: usize = menrva_engine::textures::TEXTURE_SIZE;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Paper study admits opaque 8-bit grayscale or equal-RGB still PNG maps.")]
    Encoding,
    #[error("Paper study maps must be exactly 128 × 128 scalar samples.")]
    Dimensions,
    #[error("A numeric field cannot be transparent; no alpha flattening.")]
    Alpha,
    #[error("A numeric field must have equal RGB channels; no automatic luminance conversion.")]
    Color,
    #[error("Paper study source exceeds its bounded file or decoded allocation.")]
    Budget,
    #[error("Cannot read the selected numeric map: {0}")]
    Io(#[from] std::io::Error),
    #[error("Map field identity does not match the selected field.")]
    Field,
    #[error("No active native paper height tile is available.")]
    NoPaper,
    #[error("Capture a Paint tool brush; Erase/Smudge do not deposit paint in this study.")]
    NoBrush,
    #[error("Study source or controls are outside their admitted ranges.")]
    Controls,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fingerprint(pub [u8; 32]);
impl Fingerprint {
    pub fn of(bytes: &[u8]) -> Self {
        Self(Sha256::digest(bytes).into())
    }
    pub fn hex(self) -> String {
        use std::fmt::Write as _;
        let mut s = String::with_capacity(64);
        for b in self.0 {
            let _ = write!(s, "{b:02x}");
        }
        s
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Height,
    Absorption,
    Fiber,
}
impl Field {
    pub const ALL: [Self; 3] = [Self::Height, Self::Absorption, Self::Fiber];
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preset {
    Uniform,
    #[default]
    Fine,
    Granular,
    Woven,
}
impl Preset {
    pub const ALL: [Self; 4] = [Self::Uniform, Self::Fine, Self::Granular, Self::Woven];
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Synthetic { preset: Preset },
    DeclaredPng { file_sha256: Fingerprint, file_bytes: usize },
    NativeHeight { source_sha256: Fingerprint, source_side: usize, picture_derived: bool },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Map {
    field: Field,
    pixels: Vec<u8>,
    origin: Origin,
    sha256: Fingerprint,
}
impl Map {
    fn checked(field: Field, pixels: Vec<u8>, origin: Origin) -> Result<Self, Error> {
        if pixels.len() != CELLS {
            return Err(Error::Dimensions);
        }
        let sha256 = Fingerprint::of(&pixels);
        Ok(Self { field, pixels, origin, sha256 })
    }
    pub fn field(&self) -> Field {
        self.field
    }
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
    pub fn origin(&self) -> &Origin {
        &self.origin
    }
    pub fn fingerprint(&self) -> Fingerprint {
        self.sha256
    }
    pub fn synthetic(preset: Preset, field: Field) -> Self {
        let pixels = (0..CELLS).map(|i| synthetic_value(preset, field, i % SIDE, i / SIDE)).collect::<Vec<_>>();
        let sha256 = Fingerprint::of(&pixels);
        Self { field, pixels, origin: Origin::Synthetic { preset }, sha256 }
    }
    /// A PNG is a declared numerical field, not an arbitrary color
    /// photo. Its raw 8-bit codes have numerical meaning; no tone
    /// conversion, alpha compositing, resizing or axis interpolation.
    pub fn declared_png(field: Field, bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > MAX_FILE_BYTES {
            return Err(Error::Budget);
        }
        let word = |at: usize| bytes.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes);
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || word(8) != Some(13) || bytes.get(12..16) != Some(b"IHDR") {
            return Err(Error::Encoding);
        }
        if word(16) != Some(SIDE as u32) || word(20) != Some(SIDE as u32) {
            return Err(Error::Dimensions);
        }
        if bytes.get(24) != Some(&8) || !matches!(bytes.get(25), Some(0 | 2 | 4 | 6)) {
            return Err(Error::Encoding);
        }
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_limits(png::Limits { bytes: 4 * 1024 * 1024 });
        decoder.set_ignore_text_chunk(true);
        decoder.set_ignore_iccp_chunk(true);
        // Expand tRNS if present so transparent numeric pixels are
        // explicitly rejected. No STRIP_16 / gamma / palette coercion.
        decoder.set_transformations(png::Transformations::EXPAND);
        let mut reader = decoder.read_info().map_err(|_| Error::Encoding)?;
        if reader.info().animation_control.is_some() || reader.info().frame_control.is_some() {
            return Err(Error::Encoding);
        }
        let n = reader.output_buffer_size().filter(|n| *n <= CELLS * 4).ok_or(Error::Budget)?;
        let mut decoded = vec![0; n];
        let out = reader.next_frame(&mut decoded).map_err(|_| Error::Encoding)?;
        if out.width != SIDE as u32 || out.height != SIDE as u32 || out.bit_depth != png::BitDepth::Eight {
            return Err(Error::Dimensions);
        }
        let data = decoded.get(..out.buffer_size()).ok_or(Error::Encoding)?;
        let mut pixels = Vec::with_capacity(CELLS);
        for px in data.chunks_exact(out.color_type.samples()) {
            let sample = match (out.color_type, px) {
                (png::ColorType::Grayscale, [g]) => *g,
                (png::ColorType::GrayscaleAlpha, [g, a]) => {
                    if *a != 255 {
                        return Err(Error::Alpha);
                    }
                    *g
                }
                (png::ColorType::Rgb, [r, g, b]) => {
                    if r != g || g != b {
                        return Err(Error::Color);
                    }
                    *r
                }
                (png::ColorType::Rgba, [r, g, b, a]) => {
                    if *a != 255 {
                        return Err(Error::Alpha);
                    }
                    if r != g || g != b {
                        return Err(Error::Color);
                    }
                    *r
                }
                _ => return Err(Error::Encoding),
            };
            pixels.push(sample);
        }
        if data.len() != CELLS * out.color_type.samples() {
            return Err(Error::Encoding);
        }
        reader.finish().map_err(|_| Error::Encoding)?;
        Self::checked(
            field,
            pixels,
            Origin::DeclaredPng { file_sha256: Fingerprint::of(bytes), file_bytes: bytes.len() },
        )
    }
    pub fn read_declared_png(field: Field, path: &Path) -> Result<Self, Error> {
        let f = std::fs::File::open(path)?;
        let meta = f.metadata()?;
        if !meta.is_file() || meta.len() > MAX_FILE_BYTES as u64 {
            return Err(Error::Budget);
        }
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        f.take((MAX_FILE_BYTES + 1) as u64).read_to_end(&mut bytes)?;
        Self::declared_png(field, &bytes)
    }
    fn native_height(tile: &[u8], picture_derived: bool) -> Result<Self, Error> {
        // The current app's exact 256² tile, retained 2×2 area means
        // on the common 128² study grid. Digest the original tile,
        // not a colorized screenshot or the downsampled output.
        if NATIVE_SIDE != 2 * SIDE || tile.len() != NATIVE_SIDE * NATIVE_SIDE {
            return Err(Error::Dimensions);
        }
        let mut pixels = Vec::with_capacity(CELLS);
        for rows in tile.as_chunks::<{ NATIVE_SIDE * 2 }>().0 {
            let (a, b) = rows.split_at(NATIVE_SIDE);
            for (&[x, y], &[z, w]) in a.as_chunks::<2>().0.iter().zip(b.as_chunks::<2>().0) {
                let sum = u32::from(x) + u32::from(y) + u32::from(z) + u32::from(w);
                pixels.push(((sum + 2) / 4) as u8);
            }
        }
        Self::checked(
            Field::Height,
            pixels,
            Origin::NativeHeight { source_sha256: Fingerprint::of(tile), source_side: NATIVE_SIDE, picture_derived },
        )
    }
}

// Deterministic periodic integer lattice, independently seeded per
// field. These authoring choices are numerical examples, not actual
// hot-press/canvas fibers, pore sizes, measured height or absorption.
fn hash(x: usize, y: usize, seed: u32) -> u8 {
    let h = (x as u32).wrapping_mul(0x9e37_79b9) ^ (y as u32).wrapping_mul(0x85eb_ca6b) ^ seed;
    let h = (h ^ (h >> 16)).wrapping_mul(0x7feb_352d);
    let h = (h ^ (h >> 15)).wrapping_mul(0x846c_a68b);
    ((h ^ (h >> 16)) >> 24) as u8
}
fn lerp(a: u32, b: u32, t: u32) -> u32 {
    (a * (256 - t) + b * t + 128) / 256
}
fn noise(x: usize, y: usize, cell: usize, seed: u32) -> u32 {
    let n = SIDE / cell;
    let gx = (x / cell) % n;
    let gy = (y / cell) % n;
    let (tx, ty) = (((x % cell) * 256 / cell) as u32, ((y % cell) * 256 / cell) as u32);
    let ease = |t: u32| (t * t * (768 - 2 * t) + 32768) / 65536;
    let (tx, ty) = (ease(tx).min(256), ease(ty).min(256));
    let top = lerp(u32::from(hash(gx, gy, seed)), u32::from(hash((gx + 1) % n, gy, seed)), tx);
    let bottom = lerp(u32::from(hash(gx, (gy + 1) % n, seed)), u32::from(hash((gx + 1) % n, (gy + 1) % n, seed)), tx);
    lerp(top, bottom, ty)
}
fn synthetic_value(p: Preset, f: Field, x: usize, y: usize) -> u8 {
    let byte = |v: i32| v.clamp(0, 255) as u8;
    let tri = |v: usize| 7 - (v % 16).abs_diff(7).min(7);
    match (p, f) {
        (Preset::Uniform, Field::Height) | (Preset::Uniform, Field::Absorption) => 128,
        (Preset::Uniform, Field::Fiber) => 0,
        (Preset::Fine, Field::Height) => byte(
            160 + (noise(x, y, 4, 0x193a_5e13) as i32 - 128) / 3
                + (i32::from(hash(x % SIDE, y % SIDE, 0x835a_225b)) - 128) / 8,
        ),
        (Preset::Fine, Field::Absorption) => byte(70 + (noise(x, y, 16, 0xcb74_a143) * 130 / 255) as i32),
        (Preset::Fine, Field::Fiber) => (232 + noise(x, y, 16, 0x4aa0_1711) / 5) as u8,
        (Preset::Granular, Field::Height) => {
            byte((noise(x, y, 16, 0xab74_ba13) * 3 / 4 + noise(x, y, 4, 0xe2d1_307a) / 4) as i32)
        }
        (Preset::Granular, Field::Absorption) => {
            byte((noise(x, y, 8, 0xde71_831b) * 3 / 4 + noise(x, y, 32, 0x9376_21f9) / 4) as i32)
        }
        (Preset::Granular, Field::Fiber) => noise(x, y, 16, 0x996b_252d) as u8,
        (Preset::Woven, Field::Height) => {
            let ridge = if ((x / 16) + (y / 16)).is_multiple_of(2) { tri(x) } else { tri(y) };
            byte(40 + ridge as i32 * 26 + (noise(x, y, 4, 0xa6f2_1e34) as i32 - 128) / 7)
        }
        (Preset::Woven, Field::Absorption) => byte(50 + (noise(x, y, 32, 0x76c2_33de) * 170 / 255) as i32),
        (Preset::Woven, Field::Fiber) => {
            if ((x / 16) + (y / 16)).is_multiple_of(2) {
                128
            } else {
                0
            }
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Maps {
    height: Map,
    absorption: Map,
    fiber: Map,
}
impl Default for Maps {
    fn default() -> Self {
        Self::synthetic(Preset::default())
    }
}
impl Maps {
    pub fn synthetic(preset: Preset) -> Self {
        Self {
            height: Map::synthetic(preset, Field::Height),
            absorption: Map::synthetic(preset, Field::Absorption),
            fiber: Map::synthetic(preset, Field::Fiber),
        }
    }
    pub fn get(&self, f: Field) -> &Map {
        match f {
            Field::Height => &self.height,
            Field::Absorption => &self.absorption,
            Field::Fiber => &self.fiber,
        }
    }
    pub fn replace(&mut self, f: Field, map: Map) -> Result<(), Error> {
        if f != map.field {
            return Err(Error::Field);
        }
        match f {
            Field::Height => self.height = map,
            Field::Absorption => self.absorption = map,
            Field::Fiber => self.fiber = map,
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativePaperReceipt {
    pub original_tile: Fingerprint,
    pub source_side: usize,
    pub picture_derived: bool,
    pub strength: f32,
    pub scale: f32,
    pub depth: f32,
    pub tooth: f32,
    pub ground_rgb: u32,
    pub ground_from_paper: bool,
    pub canvas_background_visible: bool,
    pub profile: String,
}
#[derive(Clone, Debug, PartialEq)]
pub struct NativePaper {
    pub height: Map,
    pub receipt: NativePaperReceipt,
}
pub(crate) fn rgb(c: [f32; 3]) -> Option<u32> {
    if c.into_iter().any(|v| !v.is_finite() || !(0.0..=1.0).contains(&v)) {
        return None;
    }
    let [r, g, b] = c.map(|v| (v * 255.).round() as u32);
    Some((r << 16) | (g << 8) | b)
}
pub(crate) fn bounded_label(s: &str) -> String {
    s.chars().take(96).collect()
}
impl CanvasSession {
    /// Explicit read-only snapshot of the real current native paper,
    /// not plugin activation or a rendered canvas read. Absorption and
    /// fiber remain entirely independent study inputs.
    pub fn capture_tooth_paper(&self) -> Result<NativePaper, Error> {
        let (tile, receipt) = {
            let st = self.shared.lock();
            let paper = st.plugin_paper.as_ref().ok_or(Error::NoPaper)?;
            if paper.tile.len() != NATIVE_SIDE * NATIVE_SIDE || NATIVE_SIDE != 2 * SIDE {
                return Err(Error::Dimensions);
            }
            if ![paper.strength, paper.depth, paper.tooth]
                .into_iter()
                .all(|v| v.is_finite() && (0.0..=1.0).contains(&v))
                || !paper.scale.is_finite()
                || !(0.25..=16.0).contains(&paper.scale)
            {
                return Err(Error::Controls);
            }
            let ground_rgb = rgb(paper.colour.unwrap_or(st.doc.background)).ok_or(Error::Controls)?;
            let tile = paper.tile.clone();
            let receipt = NativePaperReceipt {
                original_tile: Fingerprint::of(&tile),
                source_side: NATIVE_SIDE,
                picture_derived: st.paper_picture.is_some(),
                strength: paper.strength,
                scale: paper.scale,
                depth: paper.depth,
                tooth: paper.tooth,
                ground_rgb,
                ground_from_paper: paper.colour.is_some(),
                canvas_background_visible: st.doc.background_visible,
                profile: bounded_label(&st.doc.profile_name()),
            };
            (tile, receipt)
        };
        let height = Map::native_height(&tile, receipt.picture_derived)?;
        Ok(NativePaper { height, receipt })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct BrushReceipt {
    pub id: u64,
    pub name: String,
    pub profile: String,
    pub stored_rgb: u32,
    pub opacity_slider: f32,
    pub pressure_slider: f32,
    pub diameter: f32,
}
#[derive(Clone, Debug, PartialEq)]
pub struct BrushStamp {
    mask: Vec<u8>,
    receipt: Option<BrushReceipt>,
    sha256: Fingerprint,
    paint_rgb: u32,
}
impl BrushStamp {
    pub fn synthetic() -> Self {
        let r = SIDE as f32 * 0.40;
        let mask = (0..CELLS)
            .map(|i| {
                let x = i % SIDE;
                let y = i / SIDE;
                let d = (x as f32 + 0.5 - SIDE as f32 / 2.).hypot(y as f32 + 0.5 - SIDE as f32 / 2.);
                ((r - d + 0.5).clamp(0., 1.) * 255.).round() as u8
            })
            .collect::<Vec<_>>();
        let sha256 = Fingerprint::of(&mask);
        Self { mask, receipt: None, sha256, paint_rgb: 0x314d6e }
    }
    pub(crate) fn admitted(mask: Vec<u8>, receipt: BrushReceipt) -> Result<Self, Error> {
        if mask.len() != CELLS {
            return Err(Error::Dimensions);
        }
        if receipt.stored_rgb > 0xffffff
            || !receipt.opacity_slider.is_finite()
            || !(0.0..=1.0).contains(&receipt.opacity_slider)
            || !receipt.pressure_slider.is_finite()
            || !(0.0..=1.0).contains(&receipt.pressure_slider)
            || !receipt.diameter.is_finite()
            || receipt.diameter <= 0.
        {
            return Err(Error::Controls);
        }
        let sha256 = Fingerprint::of(&mask);
        let paint_rgb = receipt.stored_rgb;
        Ok(Self { mask, receipt: Some(receipt), sha256, paint_rgb })
    }
    pub fn mask(&self) -> &[u8] {
        &self.mask
    }
    pub fn receipt(&self) -> Option<&BrushReceipt> {
        self.receipt.as_ref()
    }
    pub fn fingerprint(&self) -> Fingerprint {
        self.sha256
    }
    pub fn paint_rgb(&self) -> u32 {
        self.paint_rgb
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub pressure: u8,
    pub coverage: u8,
    pub tooth: u8,
    pub absorption: u8,
    pub fiber_strength: u8,
    pub axis_degrees: u16,
}
impl Default for Settings {
    fn default() -> Self {
        Self { pressure: 40, coverage: 80, tooth: 85, absorption: 45, fiber_strength: 25, axis_degrees: 0 }
    }
}
impl Settings {
    fn admitted(self) -> bool {
        [self.pressure, self.coverage, self.tooth, self.absorption, self.fiber_strength].into_iter().all(|v| v <= 100)
            && self.axis_degrees < 180
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub offered: u64,
    pub contact: u64,
    pub delivered: u64,
    pub absorbed: u64,
    pub surface: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub contact: Vec<u8>,
    pub delivered: Vec<u8>,
    pub absorbed: Vec<u8>,
    pub surface: Vec<u8>,
    pub totals: Totals,
}
fn mul255(a: u8, b: u8) -> u8 {
    ((u32::from(a) * u32::from(b) + 127) / 255) as u8
}
fn mix_gate(v: u8, strength: u8) -> u8 {
    (((255 * u32::from(100 - strength)) + u32::from(v) * u32::from(strength) + 50) / 100) as u8
}
/// Axial (not directed vector) alignment: 0 encodes horizontal and
/// 128 vertical; 255 approaches 180°, the same axis as 0°.
pub fn axis_degrees(code: u8) -> f64 {
    f64::from(code) * 180. / 256.
}
fn direction_gate(code: u8, angle: u16) -> u8 {
    let delta = (axis_degrees(code) - f64::from(angle)).to_radians();
    (delta.cos().powi(2) * 255.).round().clamp(0., 255.) as u8
}
/// An original integer contact and allocation exercise. Coverage and
/// normalized effort gate the real/synthetic stamp. Height contact
/// increases monotonically as nominal pressure reaches deeper hollows;
/// the separate fiber field only limits directional delivery. The
/// absorption index independently splits delivered byte units.
/// At every cell: offered >= contact >= delivered = surface + absorbed.
/// These are abstract dose/coverage proxy units, not actual mass or
/// retained wet paint, and no lateral flow, time or gravity is modeled.
pub fn response(maps: &Maps, stamp: &BrushStamp, s: Settings) -> Result<Response, Error> {
    if !s.admitted() {
        return Err(Error::Controls);
    }
    let mut out = Response {
        contact: Vec::with_capacity(CELLS),
        delivered: Vec::with_capacity(CELLS),
        absorbed: Vec::with_capacity(CELLS),
        surface: Vec::with_capacity(CELLS),
        totals: Totals::default(),
    };
    let pbyte = (u32::from(s.pressure) * 255 + 50) / 100;
    let dir: [u8; 256] = std::array::from_fn(|i| mix_gate(direction_gate(i as u8, s.axis_degrees), s.fiber_strength));
    let rows = stamp
        .mask()
        .iter()
        .zip(maps.get(Field::Height).pixels())
        .zip(maps.get(Field::Absorption).pixels())
        .zip(maps.get(Field::Fiber).pixels());
    for (((&shape, &height), &absorption), &fiber) in rows {
        let offered = ((u32::from(shape) * u32::from(s.pressure) * u32::from(s.coverage) + 5000) / 10000) as u8;
        // Soft 64-code reach into valleys; pressure 100 fills every
        // height gate. Zero effort remains exactly zero offered.
        let reach = (i32::from(height) + pbyte as i32 - 191).clamp(0, 64);
        let h = ((reach as u32 * 255 + 32) / 64) as u8;
        let contact = mul255(offered, mix_gate(h, s.tooth));
        let delivered = mul255(contact, dir.get(usize::from(fiber)).copied().ok_or(Error::Controls)?);
        let fraction = ((u32::from(absorption) * u32::from(s.absorption) + 50) / 100) as u8;
        let absorbed = mul255(delivered, fraction);
        let surface = delivered - absorbed;
        out.contact.push(contact);
        out.delivered.push(delivered);
        out.absorbed.push(absorbed);
        out.surface.push(surface);
        let t = &mut out.totals;
        t.offered += u64::from(offered);
        t.contact += u64::from(contact);
        t.delivered += u64::from(delivered);
        t.absorbed += u64::from(absorbed);
        t.surface += u64::from(surface);
    }
    if out.surface.len() != CELLS {
        return Err(Error::Dimensions);
    }
    Ok(out)
}
/// Native preview of abstract surface byte coverage as an opaque
/// linear-light sRGB study swatch over a declared backing. Not a
/// render of the actual painting engine, ICC profile or pigments.
pub fn swatch_rgba(coverage: &[u8], paint: u32, ground: u32) -> Result<Vec<u8>, Error> {
    if coverage.len() != CELLS {
        return Err(Error::Dimensions);
    }
    if paint > 0xffffff || ground > 0xffffff {
        return Err(Error::Controls);
    }
    let a = [16, 8, 0].map(|s| decode(f64::from((paint >> s) & 255) / 255.));
    let b = [16, 8, 0].map(|s| decode(f64::from((ground >> s) & 255) / 255.));
    let table: [[u8; 4]; 256] = std::array::from_fn(|i| {
        let f = i as f64 / 255.;
        let [r, g, b] = std::array::from_fn(|n| {
            let x = a.get(n).copied().unwrap_or(0.) * f + b.get(n).copied().unwrap_or(0.) * (1. - f);
            (255. * encode(x.clamp(0., 1.)).clamp(0., 1.)).round() as u8
        });
        [r, g, b, 255]
    });
    let mut out = Vec::with_capacity(CELLS * 4);
    for &v in coverage {
        out.extend_from_slice(table.get(usize::from(v)).ok_or(Error::Controls)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn constant(field: Field, code: u8) -> Map {
        Map::checked(field, vec![code; CELLS], Origin::Synthetic { preset: Preset::Uniform }).unwrap()
    }
    fn solid_stamp() -> BrushStamp {
        let mask = vec![255; CELLS];
        let sha256 = Fingerprint::of(&mask);
        BrushStamp { mask, receipt: None, sha256, paint_rgb: 0 }
    }
    fn png(w: u32, h: u32, color: png::ColorType, depth: png::BitDepth, data: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut bytes, w, h);
            enc.set_color(color);
            enc.set_depth(depth);
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(data).unwrap();
            writer.finish().unwrap();
        }
        bytes
    }
    #[test]
    fn paper_tooth_declared_numeric_png_exact_bounds_alpha_and_independent_replacement() {
        let raw = (0..CELLS).map(|i| (i % 256) as u8).collect::<Vec<_>>();
        let file = png(SIDE as u32, SIDE as u32, png::ColorType::Grayscale, png::BitDepth::Eight, &raw);
        let height = Map::declared_png(Field::Height, &file).unwrap();
        assert_eq!(height.pixels(), raw);
        assert_eq!(height.fingerprint(), Fingerprint::of(&raw));
        assert_eq!(
            height.origin(),
            &Origin::DeclaredPng { file_sha256: Fingerprint::of(&file), file_bytes: file.len() }
        );
        let rgba = raw.iter().flat_map(|&g| [g, g, g, 255]).collect::<Vec<_>>();
        let file2 = png(SIDE as u32, SIDE as u32, png::ColorType::Rgba, png::BitDepth::Eight, &rgba);
        let absorption = Map::declared_png(Field::Absorption, &file2).unwrap();
        assert_eq!(absorption.pixels(), raw);
        assert_ne!(height.origin(), absorption.origin(), "different actual source bytes retain different receipts");
        let mut alpha = rgba.clone();
        alpha[3] = 0;
        let bad = png(SIDE as u32, SIDE as u32, png::ColorType::Rgba, png::BitDepth::Eight, &alpha);
        assert!(matches!(Map::declared_png(Field::Height, &bad), Err(Error::Alpha)));
        let mut colored = rgba.clone();
        colored[0] = 3;
        let bad = png(SIDE as u32, SIDE as u32, png::ColorType::Rgba, png::BitDepth::Eight, &colored);
        assert!(matches!(Map::declared_png(Field::Fiber, &bad), Err(Error::Color)));
        let small = png(16, 16, png::ColorType::Grayscale, png::BitDepth::Eight, &[12; 256]);
        assert!(matches!(Map::declared_png(Field::Height, &small), Err(Error::Dimensions)));
        let deep =
            png(SIDE as u32, SIDE as u32, png::ColorType::Grayscale, png::BitDepth::Sixteen, &vec![12; CELLS * 2]);
        assert!(matches!(Map::declared_png(Field::Fiber, &deep), Err(Error::Encoding)));
        assert!(Map::declared_png(Field::Height, &file[..file.len() - 8]).is_err());
        assert!(matches!(Map::declared_png(Field::Height, &vec![0; MAX_FILE_BYTES + 1]), Err(Error::Budget)));
        let mut animated = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut animated, SIDE as u32, SIDE as u32);
            enc.set_color(png::ColorType::Grayscale);
            enc.set_depth(png::BitDepth::Eight);
            enc.set_animated(2, 0).unwrap();
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&raw).unwrap();
            w.write_image_data(&raw).unwrap();
            w.finish().unwrap();
        }
        assert!(matches!(Map::declared_png(Field::Height, &animated), Err(Error::Encoding)));
        let mut maps = Maps::synthetic(Preset::Granular);
        let before = maps.clone();
        assert!(matches!(maps.replace(Field::Fiber, height.clone()), Err(Error::Field)));
        assert_eq!(maps, before);
        maps.replace(Field::Height, height).unwrap();
        assert_ne!(maps.get(Field::Height), before.get(Field::Height));
        assert_eq!(maps.get(Field::Absorption), before.get(Field::Absorption));
        assert_eq!(maps.get(Field::Fiber), before.get(Field::Fiber));
        maps.replace(Field::Absorption, absorption).unwrap();
        assert_eq!(maps.get(Field::Fiber), before.get(Field::Fiber));
    }
    #[test]
    fn paper_tooth_native_height_exact_mean_and_all_synthetic_periodic_fields() {
        assert_eq!(NATIVE_SIDE, 256);
        let source = (0..NATIVE_SIDE * NATIVE_SIDE)
            .map(|i| ((i % NATIVE_SIDE + 3 * (i / NATIVE_SIDE)) % 256) as u8)
            .collect::<Vec<_>>();
        let map = Map::native_height(&source, true).unwrap();
        assert_eq!(
            map.origin(),
            &Origin::NativeHeight {
                source_sha256: Fingerprint::of(&source),
                source_side: NATIVE_SIDE,
                picture_derived: true
            }
        );
        for y in 0..SIDE {
            for x in 0..SIDE {
                let i = 2 * y * NATIVE_SIDE + 2 * x;
                let n = u32::from(source[i])
                    + u32::from(source[i + 1])
                    + u32::from(source[i + NATIVE_SIDE])
                    + u32::from(source[i + NATIVE_SIDE + 1]);
                assert_eq!(map.pixels()[y * SIDE + x], ((n + 2) / 4) as u8);
            }
        }
        assert!(Map::native_height(&source[..source.len() - 1], false).is_err());
        for p in Preset::ALL {
            for f in Field::ALL {
                let a = Map::synthetic(p, f);
                let b = Map::synthetic(p, f);
                assert_eq!(a, b);
                assert_eq!(a.pixels().len(), CELLS);
                for (x, y) in [(0, 0), (17, 51), (127, 127), (32, 7)] {
                    assert_eq!(synthetic_value(p, f, x, y), synthetic_value(p, f, x + SIDE, y + SIDE));
                }
            }
        }
        let fine = Maps::synthetic(Preset::Fine);
        let granular = Maps::synthetic(Preset::Granular);
        for f in Field::ALL {
            assert_ne!(fine.get(f).fingerprint(), granular.get(f).fingerprint());
        }
        assert_ne!(fine.get(Field::Height).fingerprint(), fine.get(Field::Absorption).fingerprint());
        assert_ne!(fine.get(Field::Absorption).fingerprint(), fine.get(Field::Fiber).fingerprint());
    }
    #[test]
    fn paper_tooth_pressure_height_absorption_fiber_independent_conserved_controls() {
        let stamp = solid_stamp();
        let mut maps = Maps::synthetic(Preset::Uniform);
        maps.replace(Field::Height, constant(Field::Height, 0)).unwrap();
        maps.replace(Field::Absorption, constant(Field::Absorption, 0)).unwrap();
        let mut s =
            Settings { pressure: 40, coverage: 100, tooth: 100, absorption: 100, fiber_strength: 0, axis_degrees: 0 };
        let valley = response(&maps, &stamp, s).unwrap();
        assert_eq!(valley.totals.contact, 0);
        maps.replace(Field::Height, constant(Field::Height, 255)).unwrap();
        let peak = response(&maps, &stamp, s).unwrap();
        assert_eq!(peak.totals.contact, 102 * CELLS as u64);
        assert_eq!(peak.totals.surface, peak.totals.contact);
        maps.replace(Field::Absorption, constant(Field::Absorption, 255)).unwrap();
        let sink = response(&maps, &stamp, s).unwrap();
        assert_eq!(sink.contact, peak.contact);
        assert_eq!(sink.delivered, peak.delivered);
        assert_eq!(sink.totals.absorbed, sink.totals.delivered);
        assert_eq!(sink.totals.surface, 0);
        s.absorption = 0;
        let no_abs = response(&maps, &stamp, s).unwrap();
        assert_eq!(no_abs.surface, peak.surface);
        maps.replace(Field::Fiber, constant(Field::Fiber, 128)).unwrap();
        s.fiber_strength = 100;
        let crossed = response(&maps, &stamp, s).unwrap();
        assert_eq!(crossed.contact, peak.contact);
        assert_eq!(crossed.totals.delivered, 0);
        s.axis_degrees = 90;
        let parallel = response(&maps, &stamp, s).unwrap();
        assert_eq!(parallel.delivered, peak.delivered);
        maps.replace(Field::Fiber, constant(Field::Fiber, 255)).unwrap();
        s.axis_degrees = 0;
        let axial = response(&maps, &stamp, s).unwrap();
        assert_eq!(axial.delivered, peak.delivered);
        // Flat contact is independent from height when tooth is off.
        s.tooth = 0;
        let flat = response(&maps, &stamp, s).unwrap();
        maps.replace(Field::Height, constant(Field::Height, 0)).unwrap();
        assert_eq!(response(&maps, &stamp, s).unwrap().contact, flat.contact);
        for p in Preset::ALL {
            let maps = Maps::synthetic(p);
            let mut prev = 0;
            for pressure in [0, 10, 25, 50, 75, 100] {
                let s = Settings {
                    pressure,
                    coverage: 75,
                    tooth: 100,
                    absorption: 100,
                    fiber_strength: 40,
                    axis_degrees: 37,
                };
                let out = response(&maps, &stamp, s).unwrap();
                assert!(out.totals.contact >= prev);
                prev = out.totals.contact;
                assert!(out.totals.offered >= out.totals.contact && out.totals.contact >= out.totals.delivered);
                assert_eq!(out.totals.delivered, out.totals.absorbed + out.totals.surface);
                for i in 0..CELLS {
                    assert!(out.contact[i] >= out.delivered[i]);
                    assert_eq!(u16::from(out.absorbed[i]) + u16::from(out.surface[i]), u16::from(out.delivered[i]));
                }
                if pressure == 0 {
                    assert_eq!(out.totals, Totals::default());
                }
                if pressure == 100 {
                    assert_eq!(out.totals.offered, out.totals.contact);
                }
            }
        }
        assert_eq!(response(&maps, &stamp, Settings { coverage: 0, ..s }).unwrap().totals, Totals::default());
        assert!(matches!(response(&maps, &stamp, Settings { axis_degrees: 180, ..s }), Err(Error::Controls)));
        assert!(matches!(response(&maps, &stamp, Settings { pressure: 101, ..s }), Err(Error::Controls)));
    }
    #[test]
    fn paper_tooth_swatch_exact_endpoints_and_old_paint_session_capture() {
        let mut mask = vec![0; CELLS];
        mask[1] = 255;
        mask[2] = 128;
        let rgba = swatch_rgba(&mask, 0, 0xffffff).unwrap();
        assert_eq!(&rgba[..12], &[255, 255, 255, 255, 0, 0, 0, 255, 187, 187, 187, 255]);
        assert!(swatch_rgba(&mask[..12], 0, 0).is_err());
        let s = CanvasSession::new(64, 64);
        assert!(matches!(s.capture_tooth_paper(), Err(Error::NoPaper)));
        s.set_color(0.2, 0.4, 0.6);
        s.set_brush_opacity(0.37);
        s.set_brush_pressure(0.62);
        let info = s.info();
        let brush = s.current_brush();
        let color = s.color();
        let layers = s.layers();
        let captured = s.capture_tooth_brush().unwrap();
        assert_eq!(captured.mask(), s.brush_stamp(SIDE as u32));
        let receipt = captured.receipt().unwrap();
        assert_eq!(
            (receipt.id, receipt.stored_rgb, receipt.opacity_slider, receipt.pressure_slider),
            (brush.id, 0x336699, 0.37, 0.62)
        );
        assert_eq!(captured.fingerprint(), Fingerprint::of(captured.mask()));
        let after = s.info();
        assert_eq!(
            (after.revision, after.opacity, after.can_undo, after.can_redo),
            (info.revision, info.opacity, info.can_undo, info.can_redo)
        );
        assert_eq!(s.current_brush(), brush);
        assert_eq!(s.color(), color);
        assert_eq!(s.layers(), layers);
        s.set_tool(crate::ToolKind::Erase);
        assert!(matches!(s.capture_tooth_brush(), Err(Error::NoBrush)));
    }
}
