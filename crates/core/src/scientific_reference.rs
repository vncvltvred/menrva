//! Bounded, session-only scientific reference tools. Original-file receipt is not
//! calibration, an ICC transform, a camera sensor measurement or proof of a future file.
//! Edge coordinates (0..width, 0..height inclusive) distinguish a pixel's center
//! (x+.5,y+.5) from an image edge. Nothing here writes, paints or resamples artwork.
use std::io::{Cursor, Read};
use std::path::Path;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder as _, ImageReader};
use sha2::{Digest, Sha256};

pub mod capsule;

pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_IMAGE_SIDE: u32 = 16384;
pub const MAX_PIXELS: u64 = 24 * 1024 * 1024;
pub const MAX_DECODED_BYTES: u64 = 128 * 1024 * 1024;
const MAX_METADATA_BYTES: usize = 4 * 1024 * 1024;
// image's allocation limit is best-effort; explicit file/header/output bounds
// are the hard admission gates here, not a promise about total decoder RSS.
const DECODER_ALLOC: u64 = 192 * 1024 * 1024;
pub const MAX_LANDMARKS: usize = 64;
const MAX_COORD: f64 = 1e9;

#[derive(Debug, thiserror::Error)]
pub enum ReferenceError {
    #[error("cannot read the original reference: {0}")]
    Io(#[from] std::io::Error),
    #[error("cannot decode the original reference: {0}")]
    Image(#[from] image::ImageError),
    #[error("scientific capture admits still PNG or JPEG only")]
    Unsupported,
    #[error("the original reference exceeds the scientific capture limit")]
    Budget,
    #[error("the original reference header is invalid or inconsistent")]
    Header,
    #[error("the reference dimensions do not match the retained full-picture proxy")]
    Proxy,
    #[error("too few or too many landmarks")]
    Landmarks,
    #[error("landmark coordinates are invalid")]
    Coordinates,
    #[error("the requested registration is singular, ill-conditioned or reflected")]
    Degenerate,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Dimensions {
    pub width: u32,
    pub height: u32,
}
impl Dimensions {
    fn admitted(self) -> bool {
        self.width > 0
            && self.height > 0
            && self.width <= MAX_IMAGE_SIDE
            && self.height <= MAX_IMAGE_SIDE
            && u64::from(self.width) * u64::from(self.height) <= MAX_PIXELS
    }
    fn swapped(self) -> Self {
        Self { width: self.height, height: self.width }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureFormat {
    Png,
    Jpeg,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Fingerprint {
    pub bytes: u64,
    pub sha256: [u8; 32],
}
impl Fingerprint {
    fn of(bytes: &[u8]) -> Self {
        Self { bytes: bytes.len() as u64, sha256: Sha256::digest(bytes).into() }
    }
    pub fn hex(self) -> String {
        use std::fmt::Write as _;
        let mut s = String::with_capacity(64);
        for byte in self.sha256 {
            let _ = write!(s, "{byte:02x}");
        }
        s
    }
}

/// Only decoder-exposed ICC/EXIF bytes are fingerprinted, not an assertion that
/// the profile is valid or that its metadata accurately describes a device.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CaptureReceipt {
    fingerprint: Fingerprint,
    file_dimensions: Dimensions,
    upright_dimensions: Dimensions,
    format: CaptureFormat,
    encoded_bits: u8,
    encoded_components: u8,
    decoded_bits: u16,
    icc: Option<Fingerprint>,
    exif: Option<Fingerprint>,
    orientation: Option<u8>,
    applied_orientation: u8,
}
impl CaptureReceipt {
    pub fn fingerprint(self) -> Fingerprint {
        self.fingerprint
    }
    pub fn file_dimensions(self) -> Dimensions {
        self.file_dimensions
    }
    pub fn upright_dimensions(self) -> Dimensions {
        self.upright_dimensions
    }
    pub fn format(self) -> CaptureFormat {
        self.format
    }
    /// Precision reported by the PNG IHDR or JPEG frame, not sensor bit depth.
    /// For indexed PNG this is index precision, not palette-entry precision.
    pub fn encoded_bits_per_component(self) -> u8 {
        self.encoded_bits
    }
    /// Stored sample channels (palette-index PNG is one).
    pub fn encoded_components(self) -> u8 {
        self.encoded_components
    }
    pub fn decoded_bits_per_pixel(self) -> u16 {
        self.decoded_bits
    }
    pub fn icc(self) -> Option<Fingerprint> {
        self.icc
    }
    pub fn exif(self) -> Option<Fingerprint> {
        self.exif
    }
    /// EXIF orientation, only when actually parsed from decoder-exposed metadata.
    pub fn orientation(self) -> Option<u8> {
        self.orientation
    }
    /// Orientation actually applied to the returned image (1 if no transform).
    pub fn applied_orientation(self) -> u8 {
        self.applied_orientation
    }
    pub fn matches_bytes(self, bytes: &[u8]) -> bool {
        bytes.len() as u64 == self.fingerprint.bytes
            && (bytes.len() as u64) <= MAX_FILE_BYTES
            && Fingerprint::of(bytes) == self.fingerprint
    }
    pub fn matches_original(self, path: &Path) -> Result<bool, ReferenceError> {
        Ok(self.matches_bytes(&read_original(path)?))
    }
    /// Geometric map for the exact normal full-picture reference proxy size.
    /// The caller must keep the actual captured picture and this receipt paired;
    /// matching dimensions alone do not establish a proxy's pixel identity.
    pub fn proxy(self, width: u32, height: u32) -> Result<PixelMap, ReferenceError> {
        let expected = crate::reference_picture_size(self.upright_dimensions.width, self.upright_dimensions.height);
        if (width, height) != (expected.width, expected.height) {
            return Err(ReferenceError::Proxy);
        }
        let mut map = PixelMap::proxy_only(width, height)?;
        map.source = Some(SourceGeometry {
            file: self.file_dimensions,
            upright: self.upright_dimensions,
            orientation: self.applied_orientation,
        });
        Ok(map)
    }
}

fn admit_original(info: &std::fs::Metadata, limit: u64) -> Result<(), ReferenceError> {
    if !info.is_file() || info.len() > limit {
        return Err(ReferenceError::Budget);
    }
    Ok(())
}

// Unix identity and change stamps are taken from the resolved regular file, not
// the symlink itself: existing references through a stable symlink remain valid.
// Elsewhere keep the ordinary native open and available metadata comparison;
// do not claim that portable timestamps are an exact Windows file identity.
fn same_original(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    if !a.is_file() || !b.is_file() || a.len() != b.len() || a.modified().ok() != b.modified().ok() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (a.dev(), a.ino(), a.ctime(), a.ctime_nsec()) == (b.dev(), b.ino(), b.ctime(), b.ctime_nsec())
    }
    #[cfg(not(unix))]
    {
        a.created().ok() == b.created().ok()
    }
}

fn original_changed() -> ReferenceError {
    std::io::Error::new(std::io::ErrorKind::InvalidData, "original reference changed during admission").into()
}

fn read_original(path: &Path) -> Result<Vec<u8>, ReferenceError> {
    read_bounded_original(path, MAX_FILE_BYTES)
}

fn read_bounded_original(path: &Path, limit: u64) -> Result<Vec<u8>, ReferenceError> {
    let initial = std::fs::metadata(path)?;
    admit_original(&initial, limit)?;
    read_admitted_original(path, &initial, limit)
}

fn read_admitted_original(path: &Path, initial: &std::fs::Metadata, limit: u64) -> Result<Vec<u8>, ReferenceError> {
    // A preflight regular-file stat alone cannot make a blocking open safe:
    // the pathname may have become a writerless FIFO since the stat. Match
    // the existing spectral importer: nonblocking open, then inspect the fd
    // before attempting any read. Do not add NOFOLLOW; stable regular-file
    // symlinks were admitted by the existing owner.
    #[cfg(unix)]
    let file = std::fs::File::from(
        rustix::fs::open(
            path,
            rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NONBLOCK | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        )
        .map_err(std::io::Error::from)?,
    );
    #[cfg(not(unix))]
    let file = std::fs::File::open(path)?;
    let opened = file.metadata()?;
    admit_original(&opened, limit)?;
    if !same_original(initial, &opened) {
        return Err(original_changed());
    }
    read_opened_original(path, file, &opened, limit)
}

fn read_opened_original(
    path: &Path,
    mut file: std::fs::File,
    opened: &std::fs::Metadata,
    limit: u64,
) -> Result<Vec<u8>, ReferenceError> {
    let mut bytes = Vec::new();
    (&mut file).take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(ReferenceError::Budget);
    }
    // A truncation/replacement must not yield a successful partial capture
    // or be presented as the original selected source. This is a best-effort
    // stable snapshot check, not locking the path against hostile writers.
    let after = file.metadata()?;
    admit_original(&after, limit)?;
    let current = std::fs::metadata(path)?;
    admit_original(&current, limit)?;
    if bytes.len() as u64 != opened.len() || !same_original(opened, &after) || !same_original(&after, &current) {
        return Err(original_changed());
    }
    Ok(bytes)
}

#[derive(Clone, Copy)]
struct EncodedHeader {
    format: CaptureFormat,
    dimensions: Dimensions,
    bits: u8,
    components: u8,
}
fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let end = at.checked_add(2)?;
    Some(u16::from_be_bytes(bytes.get(at..end)?.try_into().ok()?))
}
fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    Some(u32::from_be_bytes(bytes.get(at..end)?.try_into().ok()?))
}
fn png_header(bytes: &[u8]) -> Result<EncodedHeader, ReferenceError> {
    // Check actual IHDR sample precision (image's decoding can expand low bits
    // or indexed color). Reject APNG rather than mislabel a frame as the source.
    if u32_at(bytes, 8) != Some(13) || bytes.get(12..16) != Some(b"IHDR".as_slice()) {
        return Err(ReferenceError::Header);
    }
    let dimensions = Dimensions {
        width: u32_at(bytes, 16).ok_or(ReferenceError::Header)?,
        height: u32_at(bytes, 20).ok_or(ReferenceError::Header)?,
    };
    let bits = *bytes.get(24).ok_or(ReferenceError::Header)?;
    let color = *bytes.get(25).ok_or(ReferenceError::Header)?;
    let components = match (color, bits) {
        (0, 1 | 2 | 4 | 8 | 16) => 1,
        (2, 8 | 16) => 3,
        (3, 1 | 2 | 4 | 8) => 1,
        (4, 8 | 16) => 2,
        (6, 8 | 16) => 4,
        _ => return Err(ReferenceError::Header),
    };
    let mut at = 8usize;
    for _ in 0..65536 {
        let n = u32_at(bytes, at).ok_or(ReferenceError::Header)? as usize;
        let name = bytes.get(at + 4..at + 8).ok_or(ReferenceError::Header)?;
        let next = at.checked_add(12).and_then(|v| v.checked_add(n)).ok_or(ReferenceError::Header)?;
        if next > bytes.len() {
            return Err(ReferenceError::Header);
        }
        if name == b"acTL" || name == b"fcTL" || name == b"fdAT" {
            return Err(ReferenceError::Unsupported);
        }
        if name == b"IEND" && n == 0 {
            return Ok(EncodedHeader { format: CaptureFormat::Png, dimensions, bits, components });
        }
        at = next;
    }
    Err(ReferenceError::Budget)
}
fn jpeg_header(bytes: &[u8]) -> Result<EncodedHeader, ReferenceError> {
    // Walk bounded pre-scan marker segments; their lengths include the length
    // field. Frame precision/components are not decoder color-space inference.
    let mut at = 2usize;
    for _ in 0..8192 {
        if bytes.get(at) != Some(&0xff) {
            return Err(ReferenceError::Header);
        }
        while bytes.get(at) == Some(&0xff) {
            at += 1;
        }
        let marker = *bytes.get(at).ok_or(ReferenceError::Header)?;
        at += 1;
        if matches!(marker, 0x00 | 0xd8 | 0xd9 | 0xda | 0xd0..=0xd7) {
            return Err(ReferenceError::Header);
        }
        if marker == 0x01 {
            continue;
        }
        let n = usize::from(u16_at(bytes, at).ok_or(ReferenceError::Header)?);
        let end = at.checked_add(n).ok_or(ReferenceError::Header)?;
        if n < 2 || end > bytes.len() {
            return Err(ReferenceError::Header);
        }
        if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
            if n < 8 {
                return Err(ReferenceError::Header);
            }
            let bits = *bytes.get(at + 2).ok_or(ReferenceError::Header)?;
            let dimensions = Dimensions {
                width: u32::from(u16_at(bytes, at + 5).ok_or(ReferenceError::Header)?),
                height: u32::from(u16_at(bytes, at + 3).ok_or(ReferenceError::Header)?),
            };
            let components = *bytes.get(at + 7).ok_or(ReferenceError::Header)?;
            if !matches!(bits, 8 | 12 | 16) || !(1..=4).contains(&components) || n != 8 + 3 * usize::from(components) {
                return Err(ReferenceError::Header);
            }
            return Ok(EncodedHeader { format: CaptureFormat::Jpeg, dimensions, bits, components });
        }
        at = end;
    }
    Err(ReferenceError::Budget)
}
fn encoded_header(bytes: &[u8]) -> Result<EncodedHeader, ReferenceError> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        png_header(bytes)
    } else if bytes.starts_with(&[0xff, 0xd8]) {
        jpeg_header(bytes)
    } else {
        Err(ReferenceError::Unsupported)
    }
}
fn metadata_fingerprint(bytes: Option<&[u8]>) -> Result<Option<Fingerprint>, ReferenceError> {
    match bytes {
        Some(b) if b.len() > MAX_METADATA_BYTES => Err(ReferenceError::Budget),
        Some(b) if !b.is_empty() => Ok(Some(Fingerprint::of(b))),
        _ => Ok(None),
    }
}

/// Read the same bounded original byte snapshot used for metadata and pixels.
/// Does not replace or alter the traditional reference importer.
pub fn capture(path: &Path) -> Result<(CaptureReceipt, DynamicImage), ReferenceError> {
    capture_bytes(&read_original(path)?)
}
pub fn capture_bytes(bytes: &[u8]) -> Result<(CaptureReceipt, DynamicImage), ReferenceError> {
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(ReferenceError::Budget);
    }
    let head = encoded_header(bytes)?;
    if !head.dimensions.admitted() {
        return Err(ReferenceError::Budget);
    }
    let fingerprint = Fingerprint::of(bytes);
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    limits.max_alloc = Some(DECODER_ALLOC);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let (w, h) = decoder.dimensions();
    if (Dimensions { width: w, height: h }) != head.dimensions {
        return Err(ReferenceError::Header);
    }
    if decoder.total_bytes() > MAX_DECODED_BYTES {
        return Err(ReferenceError::Budget);
    }
    let decoded_bits = decoder.color_type().bits_per_pixel();
    let icc = metadata_fingerprint(decoder.icc_profile()?.as_deref())?;
    let raw_exif = decoder.exif_metadata()?;
    let exif = metadata_fingerprint(raw_exif.as_deref())?;
    let orientation = raw_exif.as_deref().and_then(Orientation::from_exif_chunk).map(Orientation::to_exif);
    drop(raw_exif);
    let turn = decoder.orientation()?;
    let applied_orientation = turn.to_exif();
    let upright_dimensions =
        if (5..=8).contains(&applied_orientation) { head.dimensions.swapped() } else { head.dimensions };
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(turn);
    if (picture.width(), picture.height()) != (upright_dimensions.width, upright_dimensions.height) {
        return Err(ReferenceError::Header);
    }
    Ok((
        CaptureReceipt {
            fingerprint,
            file_dimensions: head.dimensions,
            upright_dimensions,
            format: head.format,
            encoded_bits: head.bits,
            encoded_components: head.components,
            decoded_bits,
            icc,
            exif,
            orientation,
            applied_orientation,
        },
        picture,
    ))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}
impl Point {
    fn valid(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.x.abs() <= MAX_COORD && self.y.abs() <= MAX_COORD
    }
    fn unit(self) -> bool {
        self.valid() && (0.0..=1.0).contains(&self.x) && (0.0..=1.0).contains(&self.y)
    }
    fn in_bounds(self, dim: Dimensions) -> bool {
        self.valid()
            && self.x >= 0.0
            && self.y >= 0.0
            && self.x <= f64::from(dim.width)
            && self.y <= f64::from(dim.height)
    }
    fn scaled(self, dim: Dimensions) -> Self {
        Self { x: self.x * f64::from(dim.width), y: self.y * f64::from(dim.height) }
    }
    fn normalized(self, dim: Dimensions) -> Self {
        Self { x: self.x / f64::from(dim.width), y: self.y / f64::from(dim.height) }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct SourceGeometry {
    file: Dimensions,
    upright: Dimensions,
    orientation: u8,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelMap {
    proxy: Dimensions,
    source: Option<SourceGeometry>,
}
impl PixelMap {
    /// Existing saved references know only actual proxy dimensions. They have
    /// no original-pixel scale, orientation, profile or capture receipt.
    pub fn proxy_only(width: u32, height: u32) -> Result<Self, ReferenceError> {
        let proxy = Dimensions { width, height };
        if !proxy.admitted() {
            return Err(ReferenceError::Proxy);
        }
        Ok(Self { proxy, source: None })
    }
    pub fn is_proxy_only(self) -> bool {
        self.source.is_none()
    }
    pub fn dimensions(self) -> Dimensions {
        self.proxy
    }
    pub fn proxy_to_normalized(self, p: Point) -> Option<Point> {
        p.in_bounds(self.proxy).then(|| p.normalized(self.proxy))
    }
    pub fn normalized_to_proxy(self, p: Point) -> Option<Point> {
        p.unit().then(|| p.scaled(self.proxy))
    }
    pub fn proxy_to_upright(self, p: Point) -> Option<Point> {
        Some(self.proxy_to_normalized(p)?.scaled(self.source?.upright))
    }
    pub fn proxy_to_file(self, p: Point) -> Option<Point> {
        let source = self.source?;
        Some(orient(self.proxy_to_normalized(p)?, source.orientation, true)?.scaled(source.file))
    }
    pub fn file_to_proxy(self, p: Point) -> Option<Point> {
        let source = self.source?;
        if !p.in_bounds(source.file) {
            return None;
        }
        self.normalized_to_proxy(orient(p.normalized(source.file), source.orientation, false)?)
    }
    pub fn proxy_roi(self, roi: NormalizedRoi) -> PixelRoi {
        enclosing(roi.min.scaled(self.proxy), roi.max.scaled(self.proxy), self.proxy)
    }
    pub fn file_roi(self, roi: NormalizedRoi) -> Option<PixelRoi> {
        let s = self.source?;
        // Every supported EXIF transform is an axis permutation/reflection:
        // opposite corners still bound the mapped rectangular ROI.
        let a = orient(roi.min, s.orientation, true)?.scaled(s.file);
        let b = orient(roi.max, s.orientation, true)?.scaled(s.file);
        Some(enclosing(a, b, s.file))
    }
}
// Forward normalized encoded-file edge to upright edge, or inverse.
// 6 and 8 invert one another; the remaining six are self-inverse.
fn orient(p: Point, orientation: u8, inverse: bool) -> Option<Point> {
    let Point { x, y } = p;
    let code = if inverse {
        match orientation {
            6 => 8,
            8 => 6,
            other => other,
        }
    } else {
        orientation
    };
    let (x, y) = match code {
        1 => (x, y),
        2 => (1.0 - x, y),
        3 => (1.0 - x, 1.0 - y),
        4 => (x, 1.0 - y),
        5 => (y, x),
        6 => (1.0 - y, x),
        7 => (1.0 - y, 1.0 - x),
        8 => (y, 1.0 - x),
        _ => return None,
    };
    Some(Point { x, y })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NormalizedRoi {
    min: Point,
    max: Point,
}
impl NormalizedRoi {
    pub fn new(a: Point, b: Point) -> Option<Self> {
        if !a.unit() || !b.unit() || a.x == b.x || a.y == b.y {
            return None;
        }
        Some(Self { min: Point { x: a.x.min(b.x), y: a.y.min(b.y) }, max: Point { x: a.x.max(b.x), y: a.y.max(b.y) } })
    }
    pub fn corners(self) -> (Point, Point) {
        (self.min, self.max)
    }
}
/// Half-open enclosing rectangle of source pixels; not an assertion of exact
/// prefilter sampling or a resampled image.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PixelRoi {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}
fn enclosing(a: Point, b: Point, dim: Dimensions) -> PixelRoi {
    let lo = |x: f64, y: f64, limit: u32| x.min(y).floor().clamp(0.0, f64::from(limit)) as u32;
    let hi = |x: f64, y: f64, limit: u32| x.max(y).ceil().clamp(0.0, f64::from(limit)) as u32;
    PixelRoi {
        left: lo(a.x, b.x, dim.width),
        top: lo(a.y, b.y, dim.height),
        right: hi(a.x, b.x, dim.width),
        bottom: hi(a.y, b.y, dim.height),
    }
}

/// These are measurement primitives for explicit same-plane coordinates.
/// Unequal pixel axes or perspective projection require an explicit map first.
pub fn distance(a: Point, b: Point) -> Option<f64> {
    (a.valid() && b.valid()).then(|| (a.x - b.x).hypot(a.y - b.y))
}
pub fn angle_degrees(vertex: Point, a: Point, b: Point) -> Option<f64> {
    if !vertex.valid() || !a.valid() || !b.valid() {
        return None;
    }
    let (ax, ay, bx, by) = (a.x - vertex.x, a.y - vertex.y, b.x - vertex.x, b.y - vertex.y);
    if ax.hypot(ay) <= 1e-12 || bx.hypot(by) <= 1e-12 {
        return None;
    }
    Some((ax * by - ay * bx).abs().atan2(ax * bx + ay * by).to_degrees())
}
pub fn length_ratio(a: Point, b: Point, c: Point, d: Point) -> Option<f64> {
    let denominator = distance(c, d)?;
    if denominator <= 1e-12 {
        return None;
    }
    Some(distance(a, b)? / denominator)
}
fn cross(a: Point, b: Point, c: Point) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}
/// Simple polygon only. Reject degenerate edges, near-touching/intersecting
/// nonadjacent edges, and backtracking; do not report a misleading bow-tie area.
pub fn polygon_area(points: &[Point]) -> Option<f64> {
    let n = points.len();
    if !(3..=MAX_LANDMARKS).contains(&n) || points.iter().any(|p| !p.valid()) {
        return None;
    }
    let origin = *points.first()?;
    let span = points.iter().fold(1.0f64, |s, p| s.max((p.x - origin.x).abs()).max((p.y - origin.y).abs()));
    let linear_eps = span * 1e-10;
    let eps = span * span * 1e-10;
    let edges: Vec<_> = points.iter().copied().zip(points.iter().copied().cycle().skip(1)).collect();
    let mut twice = 0.0;
    for (i, &(a, b)) in edges.iter().enumerate() {
        if distance(a, b)? <= linear_eps {
            return None;
        }
        let c = *points.get((i + 2) % n)?;
        if cross(a, b, c).abs() <= eps && (a.x - b.x) * (c.x - b.x) + (a.y - b.y) * (c.y - b.y) > eps {
            return None;
        }
        twice += cross(origin, a, b);
        for (j, &(c, d)) in edges.iter().enumerate().skip(i + 2) {
            if i == 0 && j + 1 == n {
                continue;
            }
            if a.x.min(b.x) > c.x.max(d.x) + linear_eps
                || c.x.min(d.x) > a.x.max(b.x) + linear_eps
                || a.y.min(b.y) > c.y.max(d.y) + linear_eps
                || c.y.min(d.y) > a.y.max(b.y) + linear_eps
            {
                continue;
            }
            let s1 = cross(a, b, c);
            let s2 = cross(a, b, d);
            let s3 = cross(c, d, a);
            let s4 = cross(c, d, b);
            let separate = |x: f64, y: f64| (x > eps && y > eps) || (x < -eps && y < -eps);
            if !separate(s1, s2) && !separate(s3, s4) {
                return None;
            }
        }
    }
    (twice.abs() > eps).then_some(twice.abs() / 2.0)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransformKind {
    Similarity,
    Affine,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landmark {
    pub source: Point,
    pub target: Point,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Registration {
    // Orientation-preserving map [a b; c d] * source + translation.
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
    kind: TransformKind,
    rms: f64,
    max_error: f64,
    count: usize,
}
impl Registration {
    pub fn kind(self) -> TransformKind {
        self.kind
    }
    /// Error in the supplied target coordinate units (pixels if landmarks
    /// were target pixels); this is residual, not calibration confidence.
    pub fn rms(self) -> f64 {
        self.rms
    }
    pub fn max_error(self) -> f64 {
        self.max_error
    }
    pub fn point_count(self) -> usize {
        self.count
    }
    pub fn apply(self, p: Point) -> Option<Point> {
        if !p.valid() {
            return None;
        }
        let q = Point { x: self.a * p.x + self.b * p.y + self.tx, y: self.c * p.x + self.d * p.y + self.ty };
        q.valid().then_some(q)
    }
    pub fn invert(self, p: Point) -> Option<Point> {
        if !p.valid() {
            return None;
        }
        let (x, y) = (p.x - self.tx, p.y - self.ty);
        let det = self.a * self.d - self.b * self.c;
        let q = Point { x: (self.d * x - self.b * y) / det, y: (self.a * y - self.c * x) / det };
        q.valid().then_some(q)
    }
}
/// Manual least-squares planar registration, not lens calibration or a
/// perspective reconstruction. Similarity uses rotation and uniform scale;
/// affine also permits shear and unequal axes. No mirror is silently selected.
pub fn fit(kind: TransformKind, landmarks: &[Landmark]) -> Result<Registration, ReferenceError> {
    let minimum = if kind == TransformKind::Similarity { 2 } else { 3 };
    if !(minimum..=MAX_LANDMARKS).contains(&landmarks.len()) {
        return Err(ReferenceError::Landmarks);
    }
    if landmarks.iter().any(|m| !m.source.valid() || !m.target.valid()) {
        return Err(ReferenceError::Coordinates);
    }
    let n = landmarks.len() as f64;
    let of = |source: bool| {
        landmarks.iter().fold(Point { x: 0.0, y: 0.0 }, |a, m| {
            let p = if source { m.source } else { m.target };
            Point { x: a.x + p.x / n, y: a.y + p.y / n }
        })
    };
    let mean = of(true);
    let target = of(false);
    let (mut xx, mut xy, mut yy, mut xu, mut yu, mut xv, mut yv) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for m in landmarks {
        let (x, y, u, v) = (m.source.x - mean.x, m.source.y - mean.y, m.target.x - target.x, m.target.y - target.y);
        xx += x * x;
        xy += x * y;
        yy += y * y;
        xu += x * u;
        yu += y * u;
        xv += x * v;
        yv += y * v;
    }
    let trace = xx + yy;
    if !trace.is_finite() || trace <= 1e-12 {
        return Err(ReferenceError::Degenerate);
    }
    let (a, b, c, d) = match kind {
        TransformKind::Similarity => {
            let a = (xu + yv) / trace;
            let c = (xv - yu) / trace;
            (a, -c, c, a)
        }
        TransformKind::Affine => {
            let gram = xx * yy - xy * xy;
            if gram <= trace * trace * 1e-8 {
                return Err(ReferenceError::Degenerate);
            }
            (
                (xu * yy - yu * xy) / gram,
                (yu * xx - xu * xy) / gram,
                (xv * yy - yv * xy) / gram,
                (yv * xx - xv * xy) / gram,
            )
        }
    };
    let size = a * a + b * b + c * c + d * d;
    let det = a * d - b * c;
    if !size.is_finite() || !(1e-12..=1e12).contains(&size) || det <= size * 1e-8 {
        return Err(ReferenceError::Degenerate);
    }
    let mut r = Registration {
        a,
        b,
        c,
        d,
        tx: target.x - a * mean.x - b * mean.y,
        ty: target.y - c * mean.x - d * mean.y,
        kind,
        rms: 0.0,
        max_error: 0.0,
        count: landmarks.len(),
    };
    for m in landmarks {
        let p = r.apply(m.source).ok_or(ReferenceError::Coordinates)?;
        let err = distance(p, m.target).ok_or(ReferenceError::Coordinates)?;
        r.rms += err * err / n;
        r.max_error = r.max_error.max(err);
    }
    r.rms = r.rms.sqrt();
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ColorType, ImageEncoder as _};
    fn p(x: f64, y: f64) -> Point {
        Point { x, y }
    }
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-8, "{a} vs {b}");
    }
    fn near_point(a: Point, b: Point) {
        near(a.x, b.x);
        near(a.y, b.y);
    }
    fn png16() -> Vec<u8> {
        let mut bytes = Vec::new();
        let samples = [0u16, 12345, 23456, 34567, 45678, 65535];
        let raw: Vec<u8> = samples.into_iter().flat_map(u16::to_ne_bytes).collect();
        image::codecs::png::PngEncoder::new(&mut bytes).write_image(&raw, 3, 2, ColorType::L16.into()).unwrap();
        bytes
    }
    struct OriginalFixture(std::path::PathBuf);
    impl OriginalFixture {
        fn new() -> Self {
            let root =
                std::env::temp_dir().join(format!("menrva-scientific-original-{}", crate::gallery::fresh_name()));
            std::fs::create_dir(&root).unwrap();
            Self(root)
        }
        fn path(&self, name: &str) -> std::path::PathBuf {
            self.0.join(name)
        }
    }
    impl Drop for OriginalFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn selected_original_read_preserves_exact_readonly_bytes_and_capture_receipt() {
        let fixture = OriginalFixture::new();
        let selected = fixture.path("original.png");
        let bytes = png16();
        std::fs::write(&selected, &bytes).unwrap();
        let permissions = std::fs::metadata(&selected).unwrap().permissions();
        let mut readonly = permissions.clone();
        readonly.set_readonly(true);
        std::fs::set_permissions(&selected, readonly).unwrap();
        let result = read_original(&selected);
        let captured = capture(&selected);
        // Test cleanup only; production never changes a source's permissions.
        std::fs::set_permissions(&selected, permissions).unwrap();
        assert_eq!(result.unwrap(), bytes);
        let (receipt, picture) = captured.unwrap();
        assert!(receipt.matches_original(&selected).unwrap());
        assert_eq!(receipt.fingerprint(), Fingerprint::of(&bytes));
        assert_eq!(picture.as_luma16().unwrap().get_pixel(1, 0).0, [12345]);
    }

    #[cfg(unix)]
    #[test]
    fn stable_regular_symlink_is_admitted_but_changed_target_is_refused() {
        use std::os::unix::fs::symlink;
        let fixture = OriginalFixture::new();
        let first = fixture.path("first.png");
        let second = fixture.path("second.png");
        let selected = fixture.path("selected.png");
        let bytes = png16();
        let mut other = bytes.clone();
        other[20] ^= 1;
        std::fs::write(&first, &bytes).unwrap();
        std::fs::write(&second, &other).unwrap();
        symlink(&first, &selected).unwrap();
        let (receipt, _) = capture(&selected).unwrap();
        assert!(receipt.matches_original(&selected).unwrap());
        let initial = std::fs::metadata(&selected).unwrap();
        // Deterministically put a same-length different regular file behind
        // the alias between the real preflight and the real opened-file gate.
        std::fs::remove_file(&selected).unwrap();
        symlink(&second, &selected).unwrap();
        assert!(matches!(read_admitted_original(&selected, &initial, MAX_FILE_BYTES), Err(ReferenceError::Io(_))));
        assert!(!receipt.matches_original(&selected).unwrap());
        assert_eq!(std::fs::read(&first).unwrap(), bytes);
        assert_eq!(std::fs::read(&second).unwrap(), other);
    }

    #[test]
    fn original_read_rejects_shortened_bytes_after_opened_handle_admission() {
        let fixture = OriginalFixture::new();
        let selected = fixture.path("original.png");
        let bytes = png16();
        std::fs::write(&selected, &bytes).unwrap();
        let file = std::fs::File::open(&selected).unwrap();
        let opened = file.metadata().unwrap();
        admit_original(&opened, MAX_FILE_BYTES).unwrap();
        // The descriptor really referred to an admissible regular original;
        // truncate it before the actual bounded read, not a mocked reader.
        std::fs::OpenOptions::new().write(true).open(&selected).unwrap().set_len(7).unwrap();
        assert!(matches!(read_opened_original(&selected, file, &opened, MAX_FILE_BYTES), Err(ReferenceError::Io(_))));
        assert_eq!(std::fs::read(&selected).unwrap(), &bytes[..7]);
        // A later explicit valid read succeeds and exactly matches its bytes.
        std::fs::write(&selected, &bytes).unwrap();
        assert_eq!(read_original(&selected).unwrap(), bytes);
    }

    // rustix's mkfifoat is not exposed on every Unix (e.g. some Apple
    // targets). Linux has the pinned safe API; the regular symlink and byte
    // fixtures remain shared on their respective supported targets.
    #[cfg(target_os = "linux")]
    #[test]
    fn substituted_writerless_fifo_cannot_block_scientific_original_admission() {
        use rustix::fs::{CWD, Mode, OFlags, mkfifoat, open};
        use std::time::Duration;
        let fixture = OriginalFixture::new();
        let selected = fixture.path("selected.png");
        let original = fixture.path("original.png");
        let bytes = png16();
        std::fs::write(&selected, &bytes).unwrap();
        let initial = std::fs::metadata(&selected).unwrap();
        std::fs::rename(&selected, &original).unwrap();
        mkfifoat(CWD, &selected, Mode::RUSR | Mode::WUSR).unwrap();
        assert!(matches!(read_original(&selected), Err(ReferenceError::Budget)));
        let worker_path = selected.clone();
        let (send, recv) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let result = read_admitted_original(&worker_path, &initial, MAX_FILE_BYTES);
            let _ = send.send(result);
        });
        match recv.recv_timeout(Duration::from_secs(5)) {
            Ok(result) => {
                assert!(matches!(result, Err(ReferenceError::Budget)));
                worker.join().unwrap();
            }
            Err(_) => {
                // A regression to blocking open must fail, not wedge a test
                // runner. Linux RDWR|NONBLOCK provides the controlled writer
                // for this synthetic FIFO only, allowing a blocked open to end.
                let rescue = open(&selected, OFlags::RDWR | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty()).unwrap();
                if recv.recv_timeout(Duration::from_secs(5)).is_ok() {
                    worker.join().unwrap();
                }
                drop(rescue);
                panic!("scientific original admission blocked on a substituted FIFO");
            }
        }
        assert_eq!(std::fs::read(&original).unwrap(), bytes);
        std::fs::remove_file(&selected).unwrap();
        std::fs::rename(&original, &selected).unwrap();
        assert_eq!(read_original(&selected).unwrap(), bytes);
    }

    #[test]
    fn original_png_identity_samples_and_no_assumed_profile() {
        let bytes = png16();
        let (receipt, picture) = capture_bytes(&bytes).unwrap();
        assert_eq!(receipt.file_dimensions(), Dimensions { width: 3, height: 2 });
        assert_eq!(receipt.upright_dimensions(), receipt.file_dimensions());
        assert_eq!(receipt.format(), CaptureFormat::Png);
        assert_eq!(receipt.encoded_bits_per_component(), 16);
        assert_eq!(receipt.encoded_components(), 1);
        assert_eq!(receipt.decoded_bits_per_pixel(), 16);
        assert_eq!(receipt.icc(), None);
        assert_eq!(receipt.exif(), None);
        assert_eq!(receipt.orientation(), None);
        assert_eq!(receipt.applied_orientation(), 1);
        assert_eq!(picture.as_luma16().unwrap().get_pixel(1, 0).0, [12345]);
        assert_eq!(receipt.fingerprint().hex().len(), 64);
        assert_eq!(Fingerprint::of(b"abc").hex(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(receipt.matches_bytes(&bytes));
        let mut changed = bytes.clone();
        changed[20] ^= 1;
        assert!(!receipt.matches_bytes(&changed));
        assert!(capture_bytes(&changed).is_err());
        assert!(receipt.proxy(2, 2).is_err());
    }
    #[test]
    fn distinct_actual_embedded_profiles_same_encoded_pixel_values() {
        use menrva_engine::{icc::icc, profile::Profile};
        fn tagged(profile: &[u8]) -> Vec<u8> {
            let mut bytes = Vec::new();
            let mut info = png::Info::with_size(2, 1);
            info.color_type = png::ColorType::Rgba;
            info.bit_depth = png::BitDepth::Eight;
            info.icc_profile = Some(std::borrow::Cow::Borrowed(profile));
            {
                let mut writer = png::Encoder::with_info(&mut bytes, info).unwrap().write_header().unwrap();
                writer.write_image_data(&[128, 44, 195, 255, 235, 16, 55, 0]).unwrap();
                writer.finish().unwrap();
            }
            bytes
        }
        let s = icc(Profile::Srgb);
        let wide = icc(Profile::DisplayP3);
        assert_ne!(s, wide);
        let (a, _) = capture_bytes(&tagged(&s)).unwrap();
        let (b, _) = capture_bytes(&tagged(&wide)).unwrap();
        assert_eq!(a.icc(), Some(Fingerprint::of(&s)));
        assert_eq!(b.icc(), Some(Fingerprint::of(&wide)));
        assert_ne!(a.icc(), b.icc());
        assert_ne!(a.fingerprint(), b.fingerprint());
        // This is provenance only: neither receipt interprets raw RGBA as
        // calibrated display colors or validates the ICC transfer/primaries.
    }
    fn jpeg(orientation: u8) -> Vec<u8> {
        let picture = image::RgbImage::from_fn(9, 5, |x, y| image::Rgb([x as u8 * 20, y as u8 * 40, 100]));
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 100).encode_image(&picture).unwrap();
        // Actual TIFF orientation field in JPEG APP1 / EXIF; independent known dimensions.
        let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
        exif.extend([orientation, 0, 0, 0, 0, 0, 0]);
        let mut with = bytes[..2].to_vec();
        with.extend([0xff, 0xe1]);
        with.extend(((exif.len() + 2) as u16).to_be_bytes());
        with.extend(exif);
        with.extend_from_slice(&bytes[2..]);
        with
    }
    #[test]
    fn all_exif_orientations_match_actual_returned_pixels_and_edge_map() {
        // Compare to the same JPEG with explicit orientation 1; the only
        // difference is metadata, so lossy decoding is exactly the same.
        let (_, original) = capture_bytes(&jpeg(1)).unwrap();
        let original = original.to_rgb8();
        for code in 1..=8 {
            let (receipt, oriented) = capture_bytes(&jpeg(code)).unwrap();
            assert_eq!(receipt.format(), CaptureFormat::Jpeg);
            assert_eq!(receipt.encoded_bits_per_component(), 8);
            assert_eq!(receipt.encoded_components(), 3);
            assert_eq!(receipt.orientation(), Some(code));
            assert_eq!(receipt.applied_orientation(), code);
            assert!(receipt.exif().is_some());
            let dim = receipt.upright_dimensions();
            assert_eq!((dim.width, dim.height), if code >= 5 { (5, 9) } else { (9, 5) });
            let map = receipt.proxy(dim.width, dim.height).unwrap();
            let oriented = oriented.to_rgb8();
            for (x, y, pixel) in original.enumerate_pixels() {
                let at = p(f64::from(x) + 0.5, f64::from(y) + 0.5);
                let to = map.file_to_proxy(at).unwrap();
                near_point(map.proxy_to_file(to).unwrap(), at);
                assert_eq!(oriented.get_pixel(to.x.floor() as u32, to.y.floor() as u32), pixel, "orientation {code}");
            }
        }
    }
    #[test]
    fn exact_proxy_rounding_roi_and_unknown_old_proxy() {
        let old = PixelMap::proxy_only(2048, 683).unwrap();
        assert!(old.is_proxy_only());
        assert_eq!(old.proxy_to_file(p(2.0, 3.0)), None);
        assert_eq!(old.proxy_to_upright(p(2.0, 3.0)), None);
        let roi = NormalizedRoi::new(p(0.25, 0.25), p(0.75, 0.75)).unwrap();
        assert_eq!(old.proxy_roi(roi), PixelRoi { left: 512, top: 170, right: 1536, bottom: 513 });
        assert_eq!(old.file_roi(roi), None);
        assert!(old.proxy_to_normalized(p(-0.01, 0.0)).is_none());
        assert!(old.normalized_to_proxy(p(f64::NAN, 0.0)).is_none());
        // Pure map fixture, not a capture receipt, with independently rounded axes.
        let map = PixelMap {
            proxy: Dimensions { width: 2048, height: 683 },
            source: Some(SourceGeometry {
                file: Dimensions { width: 3001, height: 1001 },
                upright: Dimensions { width: 3001, height: 1001 },
                orientation: 1,
            }),
        };
        near_point(map.proxy_to_file(p(1024.0, 341.5)).unwrap(), p(1500.5, 500.5));
        assert_eq!(map.file_roi(roi).unwrap(), PixelRoi { left: 750, top: 250, right: 2251, bottom: 751 });
        assert_eq!(map.file_to_proxy(p(3001.0, 1001.0)), Some(p(2048.0, 683.0)));
    }
    #[test]
    fn format_and_budget_refusals_predecode() {
        assert!(matches!(capture_bytes(b"not an image"), Err(ReferenceError::Unsupported)));
        let mut bytes = png16();
        bytes[16..20].copy_from_slice(&(MAX_IMAGE_SIDE + 1).to_be_bytes());
        assert!(matches!(capture_bytes(&bytes), Err(ReferenceError::Budget)));
        let mut truncated = png16();
        truncated.truncate(31);
        assert!(matches!(capture_bytes(&truncated), Err(ReferenceError::Header)));
        assert!(metadata_fingerprint(Some(&vec![0; MAX_METADATA_BYTES + 1])).is_err());
    }
    #[test]
    fn same_plane_measurements_and_degenerate_shapes() {
        near(distance(p(0.0, 0.0), p(3.0, 4.0)).unwrap(), 5.0);
        near(angle_degrees(p(0.0, 0.0), p(10.0, 0.0), p(0.0, 9.0)).unwrap(), 90.0);
        near(length_ratio(p(0.0, 0.0), p(3.0, 4.0), p(0.0, 0.0), p(0.0, 2.0)).unwrap(), 2.5);
        assert!(length_ratio(p(0.0, 0.0), p(3.0, 4.0), p(0.0, 0.0), p(0.0, 0.0)).is_none());
        let polygon = [p(0.0, 0.0), p(4.0, 0.0), p(4.0, 3.0), p(2.0, 1.0), p(0.0, 3.0)];
        near(polygon_area(&polygon).unwrap(), 8.0);
        let bow_tie = [p(0.0, 0.0), p(4.0, 3.0), p(4.0, 0.0), p(0.0, 3.0)];
        assert!(polygon_area(&bow_tie).is_none());
        assert!(polygon_area(&[p(0.0, 0.0), p(2.0, 0.0), p(1.0, 0.0), p(1.0, 1.0)]).is_none());
    }
    #[test]
    fn registration_exact_residual_and_no_reflected_affine() {
        let points = [p(0.0, 0.0), p(4.0, 0.0), p(0.0, 3.0), p(3.0, 2.0)];
        let similarity: Vec<_> = points
            .iter()
            .map(|&source| Landmark { source, target: p(-2.0 * source.y + 15.0, 2.0 * source.x - 7.0) })
            .collect();
        let fit_s = fit(TransformKind::Similarity, &similarity).unwrap();
        near(fit_s.rms(), 0.0);
        near_point(fit_s.apply(p(2.0, 6.0)).unwrap(), p(3.0, -3.0));
        near_point(fit_s.invert(p(3.0, -3.0)).unwrap(), p(2.0, 6.0));
        let mut affine: Vec<_> = points
            .iter()
            .map(|&source| Landmark {
                source,
                target: p(2.0 * source.x + 0.5 * source.y + 10.0, -0.25 * source.x + 3.0 * source.y + 5.0),
            })
            .collect();
        let fit_a = fit(TransformKind::Affine, &affine).unwrap();
        near(fit_a.rms(), 0.0);
        near_point(fit_a.apply(p(2.0, 6.0)).unwrap(), p(17.0, 22.5));
        near_point(fit_a.invert(p(17.0, 22.5)).unwrap(), p(2.0, 6.0));
        affine[3].target.x += 0.5;
        let noisy = fit(TransformKind::Affine, &affine).unwrap();
        assert!(noisy.max_error() >= noisy.rms() && noisy.rms() > 0.0);
        let mirror: Vec<_> = points.iter().map(|&source| Landmark { source, target: p(-source.x, source.y) }).collect();
        assert!(matches!(fit(TransformKind::Affine, &mirror), Err(ReferenceError::Degenerate)));
        let line: Vec<_> =
            (0..3).map(|x| Landmark { source: p(f64::from(x), 0.0), target: p(0.0, f64::from(x)) }).collect();
        assert!(matches!(fit(TransformKind::Affine, &line), Err(ReferenceError::Degenerate)));
        assert!(fit(TransformKind::Similarity, &line[..1]).is_err());
    }
}
