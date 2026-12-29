//! Exact opaque data-plane codec and bounded ROI transaction adapter for transport.rs.
//! No canvas, PNG, GPU, color prediction, document save or chemistry owner.
//! Seven opaque RGBA8 planes per pixel, three data bytes each: 20 LE bytes
//! for [mobile_0, fixed_0, ..., mobile_4, fixed_4] u16 pairs and one reserved
//! zero. Every alpha byte is 255, including empty cells. Bytes are DATA,
//! not colors; NEVER blend, interpolate, convert profile or composite them.
//! A real host must retain its own exact layer/store revision and commit
//! raw planes, display projection, brush inventory and undo together.

use crate::oil_transport::{
    self as transport, BrushLoad, CELL_CAP, CHANNELS, Cell, Contact, Film, MAX_SIDE, Motion, ONE, PIGMENTS, Rates,
    Report, Stock,
};

pub const PLANES: usize = 7;
pub const CELL_DATA_BYTES: usize = CHANNELS * 4;
pub const MAX_CANVAS_PIXELS: u64 = 1024 * 1024;
pub const PALETTE_LAYOUT: u32 = 1;
/// Explicit authored virtual palette, stable sequence. These are material
/// identities, not measured spectral pigments and NOT inferred from RGB.
pub const PIGMENT_IDS: [&str; PIGMENTS] = ["warm-earth-v1", "deep-blue-v1", "lake-red-v1", "pale-light-v1"];
pub const BINDER_ID: &str = "virtual-binder-v1";
pub type RawPlanes = [Vec<u8>; PLANES];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Extent,
    Rect,
    Length,
    Cell,
    Layout,
    Stale,
    Revision,
    Contact,
    Wire,
    Transport(transport::Error),
}
impl From<transport::Error> for Error {
    fn from(e: transport::Error) -> Self {
        Self::Transport(e)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    width: u32,
    height: u32,
}
impl Extent {
    pub fn new(width: u32, height: u32) -> Result<Self, Error> {
        if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_CANVAS_PIXELS {
            return Err(Error::Extent);
        }
        Ok(Self { width, height })
    }
    pub fn size(self) -> (u32, u32) {
        (self.width, self.height)
    }
    pub fn pixels(self) -> usize {
        (u64::from(self.width) * u64::from(self.height)) as usize
    }
    pub fn plane_bytes(self) -> usize {
        self.pixels() * 4
    }
}

/// Compact rectangle fully inside an admitted canvas. Actual layer pixel
/// coordinates; no wrapping, clipping-by-accident, or scaling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}
impl Rect {
    pub fn new(extent: Extent, x: u32, y: u32, width: u32, height: u32) -> Result<Self, Error> {
        if width == 0
            || height == 0
            || width as usize > MAX_SIDE
            || height as usize > MAX_SIDE
            || x.checked_add(width).is_none_or(|end| end > extent.width)
            || y.checked_add(height).is_none_or(|end| end > extent.height)
        {
            return Err(Error::Rect);
        }
        Ok(Self { x, y, width, height })
    }
    pub fn xywh(self) -> (u32, u32, u32, u32) {
        (self.x, self.y, self.width, self.height)
    }
    pub fn pixels(self) -> usize {
        self.width as usize * self.height as usize
    }
    pub fn plane_bytes(self) -> usize {
        self.pixels() * 4
    }
    fn fits(self, extent: Extent) -> bool {
        Self::new(extent, self.x, self.y, self.width, self.height) == Ok(self)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Custody {
    pub mobile: [u64; CHANNELS],
    pub fixed: [u64; CHANNELS],
}
impl Custody {
    fn add(&mut self, mobile: [u32; CHANNELS], fixed: [u32; CHANNELS]) {
        for ((a, b), (m, f)) in self.mobile.iter_mut().zip(&mut self.fixed).zip(mobile.into_iter().zip(fixed)) {
            *a += u64::from(m);
            *b += u64::from(f);
        }
    }
    pub fn with_brush(self, b: BrushLoad) -> [u64; CHANNELS] {
        let mut total = b.stock().units().map(u64::from);
        for ((v, mobile), fixed) in total.iter_mut().zip(self.mobile).zip(self.fixed) {
            *v += mobile + fixed;
        }
        total
    }
}

fn check_lengths(planes: &[Vec<u8>], expected: usize) -> Result<(), Error> {
    if planes.len() != PLANES || planes.iter().any(|p| p.len() != expected) { Err(Error::Length) } else { Ok(()) }
}
fn decode_at(planes: &[Vec<u8>], at: usize) -> Result<Cell, Error> {
    // Concatenate the RGB channels in plane order; alpha has no material
    // meaning, but must be opaque to keep ordinary alpha bounds lossless.
    let mut bytes = [0u8; PLANES * 3];
    if planes.len() != PLANES {
        return Err(Error::Length);
    }
    for (rgb, plane) in bytes.as_chunks_mut::<3>().0.iter_mut().zip(planes) {
        let &[r, g, b, alpha] = plane.get(at..).and_then(|p| p.first_chunk()).ok_or(Error::Length)?;
        if alpha != 255 {
            return Err(Error::Cell);
        }
        *rgb = [r, g, b];
    }
    if bytes[CELL_DATA_BYTES] != 0 {
        return Err(Error::Cell);
    }
    let (m, f) = channel_units(&bytes);
    Cell::new(Stock::new(m).map_err(|_| Error::Cell)?, Stock::new(f).map_err(|_| Error::Cell)?).map_err(|_| Error::Cell)
}
fn channel_units(bytes: &[u8; PLANES * 3]) -> ([u32; CHANNELS], [u32; CHANNELS]) {
    let mut mobile = [0; CHANNELS];
    let mut fixed = [0; CHANNELS];
    for ((m, f), &[a, b, c, d]) in mobile.iter_mut().zip(&mut fixed).zip(bytes.as_chunks::<4>().0) {
        *m = u32::from(u16::from_le_bytes([a, b]));
        *f = u32::from(u16::from_le_bytes([c, d]));
    }
    (mobile, fixed)
}
// The single canonical material byte pack, shared by ordinary encode and
// streaming verification. Every valid Cell has exact u16 quantities.
fn cell_bytes(c: Cell) -> [u8; PLANES * 3] {
    let m = c.mobile().units();
    let f = c.fixed().units();
    debug_assert!(c.height() <= CELL_CAP);
    let mut bytes = [0u8; PLANES * 3];
    for ((mobile, fixed), word) in m.into_iter().zip(f).zip(bytes.as_chunks_mut::<4>().0) {
        let [a, b] = (mobile as u16).to_le_bytes();
        let [c, d] = (fixed as u16).to_le_bytes();
        *word = [a, b, c, d];
    }
    bytes // reserved last byte remains zero
}
fn encode_at(planes: &mut RawPlanes, at: usize, c: Cell) -> Result<(), Error> {
    let bytes = cell_bytes(c);
    for (plane, &[r, g, b]) in planes.iter_mut().zip(bytes.as_chunks::<3>().0) {
        let pixel = plane.get_mut(at..).and_then(|p| p.first_chunk_mut()).ok_or(Error::Length)?;
        *pixel = [r, g, b, 255];
    }
    Ok(())
}
/// Compare an actual pixel in complete raw planes to one independently
/// constructed canonical Cell. No quantity/alpha/reserved field skipped.
/// Equality with the canonical encoding proves validity; otherwise decode
/// the real pixel to distinguish malformed raw data from valid disagreement.
pub(crate) fn matches_cell_at(raw: &[Vec<u8>], at: usize, c: Cell) -> Result<bool, Error> {
    if raw.len() != PLANES || !at.is_multiple_of(4) {
        return Err(Error::Length);
    }
    let end = at.checked_add(4).ok_or(Error::Length)?;
    let bytes = cell_bytes(c);
    for (plane, &[r, g, b]) in raw.iter().zip(bytes.as_chunks::<3>().0) {
        let p = plane.get(at..end).ok_or(Error::Length)?;
        if p != [r, g, b, 255] {
            return Ok(decode_at(raw, at)? == c);
        }
    }
    Ok(true)
}
/// Streaming exact check for a run without any book fragments: every actual
/// RGBA8 texel must be [0,0,0,255]. Contiguous plane spans avoid one tiny Cell
/// construction per empty canvas pixel. A noncanonical/occupied run falls
/// back to the original strict decoder for ALL its pixels, even after a
/// valid mismatch, preserving earlier tile validation/error ordering.
pub(crate) fn matches_empty_span(raw: &[Vec<u8>], start: usize, pixels: usize) -> Result<bool, Error> {
    if raw.len() != PLANES || !start.is_multiple_of(4) {
        return Err(Error::Length);
    }
    let end = pixels.checked_mul(4).and_then(|n| start.checked_add(n)).ok_or(Error::Length)?;
    let mut empty = true;
    for plane in raw {
        let span = plane.get(start..end).ok_or(Error::Length)?;
        empty &= span.as_chunks::<4>().0.iter().all(|&p| p == [0, 0, 0, 255]);
    }
    if empty {
        return Ok(true);
    }
    let mut valid_empty = true;
    for at in (start..end).step_by(4) {
        valid_empty &= decode_at(raw, at)? == Cell::default();
    }
    Ok(valid_empty)
}
fn empty_planes(pixels: usize) -> RawPlanes {
    std::array::from_fn(|_| [0u8, 0, 0, 255].repeat(pixels))
}
/// Complete import/checkpoint validation. Every texel is checked before a
/// host publishes any exact material owner. No full decoded cell allocation.
pub fn validate_full(extent: Extent, planes: &[Vec<u8>]) -> Result<Custody, Error> {
    let mut out = Custody::default();
    for cell in full_cells(extent, planes)? {
        let cell = cell?;
        out.add(cell.mobile().units(), cell.fixed().units());
    }
    Ok(out)
}
/// Stream actual decoded full-plane cells without copying any tile or
/// constructing a dense Film. Lengths are admitted once and every returned
/// cell still goes through the exact canonical byte/reserved/alpha/cap
/// decoder. A complete preflight MUST consume this entire iterator before
/// claiming valid/no change; a caller cannot mistake a prior item for a
/// validation receipt for later cells.
pub(crate) fn full_cells(
    extent: Extent,
    planes: &[Vec<u8>],
) -> Result<impl Iterator<Item = Result<Cell, Error>> + '_, Error> {
    check_lengths(planes, extent.plane_bytes())?;
    Ok((0..extent.plane_bytes()).step_by(4).map(move |at| decode_at(planes, at)))
}
pub fn empty_full(extent: Extent) -> RawPlanes {
    empty_planes(extent.pixels())
}

/// Optional informative nonzero-data bounds for one RAW opaque plane,
/// skipping its canonical alpha. Existing alpha-only parking holds the
/// entire surface and is lossless (even for an all-zero stock plane).
/// Do not use these bounds to restore transparent padding: if sparse
/// packing is added later, padding must reconstruct [0,0,0,255].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DataBounds {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}
pub fn raw_bounds(extent: Extent, plane: &[u8]) -> Result<Option<DataBounds>, Error> {
    if plane.len() != extent.plane_bytes() {
        return Err(Error::Length);
    }
    let mut result = None::<DataBounds>;
    for (i, &[r, g, b, alpha]) in plane.as_chunks::<4>().0.iter().enumerate() {
        if alpha != 255 {
            return Err(Error::Cell);
        }
        if [r, g, b] == [0, 0, 0] {
            continue;
        }
        let x = (i % extent.width as usize) as u32;
        let y = (i / extent.width as usize) as u32;
        result = Some(match result {
            None => DataBounds { x0: x, y0: y, x1: x + 1, y1: y + 1 },
            Some(b) => DataBounds { x0: b.x0.min(x), y0: b.y0.min(y), x1: b.x1.max(x + 1), y1: b.y1.max(y + 1) },
        });
    }
    Ok(result)
}

/// A real row-major compact ROI in exact encoded form, suitable for an
/// admitted GPU rectangular readback. Cannot be fabricated as a successful
/// native operation by this codec. The native owner supplies the actual bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    rect: Rect,
    planes: RawPlanes,
}
impl Region {
    pub fn new(rect: Rect, planes: RawPlanes) -> Result<Self, Error> {
        check_lengths(&planes, rect.plane_bytes())?;
        for at in (0..rect.plane_bytes()).step_by(4) {
            decode_at(&planes, at)?;
        }
        Ok(Self { rect, planes })
    }
    pub fn rect(&self) -> Rect {
        self.rect
    }
    pub fn planes(&self) -> &RawPlanes {
        &self.planes
    }
    pub fn into_planes(self) -> RawPlanes {
        self.planes
    }
    pub fn film(&self) -> Result<Film, Error> {
        let cells = (0..self.rect.plane_bytes())
            .step_by(4)
            .map(|at| decode_at(&self.planes, at))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Film::from_cells(self.rect.width as usize, self.rect.height as usize, cells)?)
    }
    pub fn of_film(rect: Rect, film: &Film) -> Result<Self, Error> {
        if film.size() != (rect.width as usize, rect.height as usize) {
            return Err(Error::Rect);
        }
        let mut planes = empty_planes(rect.pixels());
        for (i, &cell) in film.cells().iter().enumerate() {
            encode_at(&mut planes, i * 4, cell)?;
        }
        Ok(Self { rect, planes })
    }
    pub fn custody(&self) -> Custody {
        // Strict Region constructor and private data fields already admitted
        // these bytes (including exact cell cap).
        let mut out = Custody::default();
        let mut planes = self.planes.each_ref().map(|p| p.as_chunks::<4>().0.iter());
        // All seven immutable planes have exactly rect.pixels() opaque texels.
        // Unpack the admitted quantities without revalidating each Cell.
        loop {
            let mut bytes = [0; PLANES * 3];
            for (rgb, plane) in bytes.as_chunks_mut::<3>().0.iter_mut().zip(&mut planes) {
                let Some(&[r, g, b, _]) = plane.next() else { return out };
                *rgb = [r, g, b];
            }
            let (mobile, fixed) = channel_units(&bytes);
            out.add(mobile, fixed);
        }
    }
}
/// A privately staged canonical sparse ROI builder. Only typed, nonempty
/// cells in strictly increasing local row-major order may overwrite the
/// exact opaque zero padding. No decoded dense Cell buffer is allocated.
/// This is not an owner, history entry or GPU write: the host still admits
/// and commits the complete final Region via its existing transaction.
pub(crate) struct SparseRegionWriter {
    rect: Rect,
    planes: RawPlanes,
    next: usize,
    refused: Option<Error>,
    #[cfg(test)]
    encoded_cells: usize,
}
impl SparseRegionWriter {
    pub(crate) fn new(rect: Rect) -> Self {
        // Rect's private constructor only admits <=256 square regions.
        Self {
            rect,
            planes: empty_planes(rect.pixels()),
            next: 0,
            refused: None,
            #[cfg(test)]
            encoded_cells: 0,
        }
    }
    pub(crate) fn push(&mut self, index: usize, cell: Cell) -> Result<(), Error> {
        if let Some(e) = self.refused {
            return Err(e);
        }
        let failure = if index < self.next || index >= self.rect.pixels() {
            Some(Error::Rect)
        } else if cell.height() == 0 || cell.height() > CELL_CAP {
            Some(Error::Cell)
        } else {
            None
        };
        if let Some(e) = failure {
            self.refused = Some(e);
            return Err(e);
        }
        encode_at(&mut self.planes, index * 4, cell).inspect_err(|&e| self.refused = Some(e))?;
        self.next = index + 1;
        #[cfg(test)]
        {
            self.encoded_cells += 1;
        }
        Ok(())
    }
    pub(crate) fn finish(self) -> Result<Region, Error> {
        if let Some(e) = self.refused {
            return Err(e);
        }
        // Every byte came from canonical empty padding or the same exact
        // typed encoder used by Region::of_film. No new wire layout.
        Ok(Region { rect: self.rect, planes: self.planes })
    }
    #[cfg(test)]
    pub(crate) fn encoded_cells(&self) -> usize {
        self.encoded_cells
    }
}
fn full_and_compact_offsets(extent: Extent, rect: Rect, row: u32) -> (usize, usize, usize) {
    let full = ((u64::from(rect.y + row) * u64::from(extent.width) + u64::from(rect.x)) * 4) as usize;
    let stride = rect.width as usize * 4;
    (full, row as usize * stride, stride)
}
/// Copy only the exact admitted rectangular rows. This checks full plane lengths
/// and the cells in the extracted ROI, *not* distant cells. Full owner must have
/// been admitted with validate_full when first loaded. No full-image copy.
pub fn extract(extent: Extent, rect: Rect, planes: &[Vec<u8>]) -> Result<Region, Error> {
    if !rect.fits(extent) {
        return Err(Error::Rect);
    }
    check_lengths(planes, extent.plane_bytes())?;
    let mut part = empty_planes(rect.pixels());
    for (src, dst) in planes.iter().zip(&mut part) {
        for row in 0..rect.height {
            let (full, local, n) = full_and_compact_offsets(extent, rect, row);
            let source = src.get(full..full + n).ok_or(Error::Length)?;
            dst.get_mut(local..local + n).ok_or(Error::Length)?.copy_from_slice(source);
        }
    }
    Region::new(rect, part)
}

/// Exact owner supplied by the real State/Canvas admission. Revision is the
/// retained material transaction generation (not assumed from visible RGB).
/// Runtime layer/selection generations remain the native host's additional
/// ephemeral stale checks. Layout 1 fixes all four material identities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
    layer: u64,
    revision: u64,
    extent: Extent,
    layout: u32,
}
impl Owner {
    pub fn new(layer: u64, revision: u64, extent: Extent, layout: u32) -> Result<Self, Error> {
        if layout != PALETTE_LAYOUT {
            return Err(Error::Layout);
        }
        Ok(Self { layer, revision, extent, layout })
    }
    pub fn layer(self) -> u64 {
        self.layer
    }
    pub fn revision(self) -> u64 {
        self.revision
    }
    pub fn extent(self) -> Extent {
        self.extent
    }
    pub fn layout(self) -> u32 {
        self.layout
    }
    pub fn advanced(self) -> Result<Self, Error> {
        Ok(Self { revision: self.revision.checked_add(1).ok_or(Error::Revision)?, ..self })
    }
}

/// The immutable staged seven-plane diff and both brush reservoirs. No native
/// authority yet. Real host revalidates all owner identities and queues the
/// entire atomic raw/display/brush/history write (or refuses everything).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    owner: Owner,
    next: Owner,
    before: Region,
    after: Region,
    brush_before: BrushLoad,
    brush_after: BrushLoad,
    report: Report,
}
impl Prepared {
    pub fn owner(&self) -> Owner {
        self.owner
    }
    pub fn next_owner(&self) -> Owner {
        self.next
    }
    pub fn before(&self) -> &Region {
        &self.before
    }
    pub fn after(&self) -> &Region {
        &self.after
    }
    pub fn brush_before(&self) -> BrushLoad {
        self.brush_before
    }
    pub fn brush_after(&self) -> BrushLoad {
        self.brush_after
    }
    pub fn report(&self) -> Report {
        self.report
    }
    pub fn changed(&self) -> bool {
        self.before != self.after || self.brush_before != self.brush_after
    }
    pub fn revalidate(&self, owner: Owner, current: &Region, brush: BrushLoad) -> Result<(), Error> {
        if self.owner != owner || &self.before != current || self.brush_before != brush {
            return Err(Error::Stale);
        }
        Ok(())
    }
    /// Exact CPU reference commit over already-valid full plane buffers; GPU
    /// hosts instead hold the actual native transaction through revalidate,
    /// then upload compact after rows and display in one committed step.
    /// Validation (including all old ROI bytes and exact brush) precedes writes.
    pub fn commit_cpu(
        self,
        current: &mut Owner,
        planes: &mut [Vec<u8>],
        brush: &mut BrushLoad,
    ) -> Result<Report, Error> {
        if *current != self.owner || *brush != self.brush_before {
            return Err(Error::Stale);
        }
        let snap = extract(current.extent, self.before.rect, planes)?;
        self.revalidate(*current, &snap, *brush)?;
        if self.changed() {
            // The extraction above has already checked every destination range.
            // Prove the same offsets and lengths for all source rows before writing.
            if self.after.rect != self.before.rect {
                return Err(Error::Rect);
            }
            check_lengths(self.after.planes(), self.after.rect.plane_bytes())?;
            for (dst, src) in planes.iter_mut().zip(self.after.planes()) {
                for row in 0..self.after.rect.height {
                    let (full, local, n) = full_and_compact_offsets(current.extent, self.after.rect, row);
                    let source = src.get(local..local + n).ok_or(Error::Length)?;
                    dst.get_mut(full..full + n).ok_or(Error::Length)?.copy_from_slice(source);
                }
            }
            *brush = self.brush_after;
            *current = self.next;
        }
        Ok(self.report)
    }
}
pub fn stage(
    owner: Owner,
    actual: Region,
    brush: BrushLoad,
    contact: Contact<'_>,
    rates: Rates,
) -> Result<Prepared, Error> {
    if !actual.rect.fits(owner.extent) {
        return Err(Error::Rect);
    }
    let mut film = actual.film()?;
    let mut next_brush = brush;
    let conserved = film.totals(&brush);
    let report = film.step(&mut next_brush, contact, rates)?;
    // Defensive check, exact integer channels; a transport implementation
    // regression cannot be silently published by the codec.
    if film.totals(&next_brush) != conserved {
        return Err(Error::Cell);
    }
    let after = Region::of_film(actual.rect, &film)?;
    let next = if actual == after && brush == next_brush { owner } else { owner.advanced()? };
    Ok(Prepared { owner, next, before: actual, after, brush_before: brush, brush_after: next_brush, report })
}

/// Exact brush receipt for a new independently versioned material owner.
/// This is not a cryptographic signature. Native archive must bind the
/// receipt to its same owner and seven plane checksums/transaction. Old layer
/// IDs/ordinary history can never be treated as this receipt.
pub const BRUSH_WIRE_SIZE: usize = 60;
const BRUSH_MAGIC: &[u8; 8] = b"PCWETB1\0";
pub fn encode_brush(owner: Owner, brush: BrushLoad) -> [u8; BRUSH_WIRE_SIZE] {
    let mut out = [0; BRUSH_WIRE_SIZE];
    out[..8].copy_from_slice(BRUSH_MAGIC);
    out[8..16].copy_from_slice(&owner.layer.to_le_bytes());
    out[16..24].copy_from_slice(&owner.revision.to_le_bytes());
    out[24..28].copy_from_slice(&owner.extent.width.to_le_bytes());
    out[28..32].copy_from_slice(&owner.extent.height.to_le_bytes());
    out[32..36].copy_from_slice(&owner.layout.to_le_bytes());
    out[36..40].copy_from_slice(&brush.capacity().to_le_bytes());
    for (word, v) in out[40..].as_chunks_mut::<4>().0.iter_mut().zip(brush.stock().units()) {
        *word = v.to_le_bytes();
    }
    out
}
pub fn decode_brush(expected: Owner, wire: &[u8]) -> Result<BrushLoad, Error> {
    if wire.len() != BRUSH_WIRE_SIZE || wire.get(..8) != Some(BRUSH_MAGIC.as_slice()) {
        return Err(Error::Wire);
    }
    fn field<const N: usize>(wire: &[u8], at: usize) -> Result<[u8; N], Error> {
        wire.get(at..).and_then(|rest| rest.first_chunk()).copied().ok_or(Error::Wire)
    }
    let read32 = |at| field(wire, at).map(u32::from_le_bytes);
    let read64 = |at| field(wire, at).map(u64::from_le_bytes);
    let owner = Owner::new(read64(8)?, read64(16)?, Extent::new(read32(24)?, read32(28)?)?, read32(32)?)?;
    if owner != expected {
        return Err(Error::Stale);
    }
    let mut units = [0; CHANNELS];
    for (i, unit) in units.iter_mut().enumerate() {
        *unit = read32(40 + i * 4)?;
    }
    let amount = Stock::new(units)?;
    Ok(BrushLoad::new(read32(36)?, amount)?)
}

/// Contact geometry explicitly taken from one real Stamp: alpha already
/// includes native pressure/flow, then stroke opacity is applied ONCE.
/// Radius/roundness/angle/flip use the real native admitted tip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dab {
    pub center: [f32; 2],
    pub radius: f32,
    pub roundness: f32,
    pub angle: f32,
    pub alpha: f32,
    pub opacity: f32,
    pub flip: [bool; 2],
}
impl Dab {
    fn valid(self) -> bool {
        self.center.iter().all(|v| v.is_finite() && v.abs() <= 16_777_216.0)
            && self.radius.is_finite()
            && self.radius > 0.0
            && self.radius <= 60.0
            && self.roundness.is_finite()
            && (0.01..=1.0).contains(&self.roundness)
            && self.angle.is_finite()
            && self.angle.abs() <= 1_000_000.0
            && self.alpha.is_finite()
            && (0.0..=1.0).contains(&self.alpha)
            && self.opacity.is_finite()
            && (0.0..=1.0).contains(&self.opacity)
    }
}
/// Physical brush square plus a one-cell face halo, clipped only at the actual
/// canvas edge. Off-canvas or no-alpha contact is explicitly none.
pub fn dab_roi(extent: Extent, dab: Dab) -> Result<Option<Rect>, Error> {
    if !dab.valid() {
        return Err(Error::Contact);
    }
    if dab.alpha == 0.0 || dab.opacity == 0.0 {
        return Ok(None);
    }
    let cx = f64::from(dab.center[0]);
    let cy = f64::from(dab.center[1]);
    let r = f64::from(dab.radius);
    let (sin, cos) = f64::from(dab.angle).sin_cos();
    let ratio = f64::from(dab.roundness);
    let rx = r * (cos.abs() + ratio * sin.abs());
    let ry = r * (sin.abs() + ratio * cos.abs());
    let x0 = (cx - rx - 1.0).floor().clamp(0.0, f64::from(extent.width)) as u32;
    let y0 = (cy - ry - 1.0).floor().clamp(0.0, f64::from(extent.height)) as u32;
    let x1 = (cx + rx + 1.0).ceil().clamp(0.0, f64::from(extent.width)) as u32;
    let y1 = (cy + ry + 1.0).ceil().clamp(0.0, f64::from(extent.height)) as u32;
    if x1 <= x0 || y1 <= y0 {
        return Ok(None);
    }
    Ok(Some(Rect::new(extent, x0, y0, x1 - x0, y1 - y0)?))
}

/// Actual native tip alpha pixels. This projection defines the precise digital
/// footprint for transport, not a claim of a calibrated bristle area or a
/// bit-identical replica of the historical smudge shader.
/// Relative geometry only; neither pressure alpha nor stock authority.
pub(crate) trait AnalyticContact {
    fn raster(&self, center: [f64; 2], radius: f64, rect: Rect) -> Result<Vec<f32>, Error>;
    /// Actual settled normalized contact load, independently of the native stamp alpha.
    /// A geometry-only source must not invent a pressure for a physical support gate.
    fn normal_load(&self) -> Option<f64> {
        None
    }
    /// Optional real final continuous-ellipse orientation. Geometry-only
    /// fixtures without that authority do not invent a directional tensor.
    fn drag_anisotropy(&self) -> Option<[f64; 2]> {
        None
    }
}
#[derive(Clone, Copy)]
pub struct Tip<'a> {
    side: usize,
    alpha: &'a [u8],
    continuous: Option<&'a dyn AnalyticContact>,
    drag_guidance: [f64; 2],
}
impl<'a> Tip<'a> {
    pub fn new(side: usize, alpha: &'a [u8]) -> Result<Self, Error> {
        if side == 0 || side > 256 || alpha.len() != side * side {
            return Err(Error::Contact);
        }
        Ok(Self { side, alpha, continuous: None, drag_guidance: [0.; 2] })
    }
    pub(crate) fn continuous(footprint: &'a dyn AnalyticContact) -> Self {
        Self { side: 0, alpha: &[], continuous: Some(footprint), drag_guidance: [0.; 2] }
    }
    /// Prepare a bounded dimensionless directional descriptor ONCE for the
    /// exact footprint. Zero retains the original no-tensor native path.
    pub(crate) fn continuous_with_drag_guidance(
        footprint: &'a dyn AnalyticContact,
        strength: u16,
    ) -> Result<Self, Error> {
        let mut tip = Self::continuous(footprint);
        if strength == 0 {
            return Ok(tip);
        }
        if strength > ONE {
            return Err(Error::Contact);
        }
        let [q, r] = footprint.drag_anisotropy().ok_or(Error::Contact)?;
        let norm = q.hypot(r);
        if !norm.is_finite() || norm > 1. + 1e-12 {
            return Err(Error::Contact);
        }
        if norm > 1e-12 {
            // I + factor * [[q,r],[r,-q]] is positive definite with
            // eigenvalues in [0.5,1.5]. The normalization below deliberately
            // keeps the original cardinal drag budget, not an extra drive.
            let factor = 0.5 * f64::from(strength) / f64::from(ONE) / norm.max(1.);
            tip.drag_guidance = [factor * q, factor * r];
        }
        Ok(tip)
    }
    pub(crate) fn drag_motion(self, delta: [f32; 2]) -> Result<Motion, Error> {
        if self.drag_guidance == [0.; 2] {
            return directional_motion(delta, ONE);
        }
        if delta.iter().any(|v| !v.is_finite()) {
            return Err(Error::Contact);
        }
        let [x, y] = delta.map(f64::from);
        let [q, r] = self.drag_guidance;
        let u = (1. + q) * x + r * y;
        let v = r * x + (1. - q) * y;
        if u == 0. && v == 0. {
            return Ok(Motion::default());
        }
        // Quantize the smaller magnitude once, assigning the complementary
        // share to the other axis. The even Q10 budget permits nearest-even
        // half ties without preferring horizontal motion; swapping the
        // exact transformed magnitudes swaps the result, even at a tie.
        // The disabled/isotropic path above deliberately keeps legacy rounding.
        let (a, b) = (u.abs(), v.abs());
        let minor = guided_minor_share(a.min(b), a.max(b));
        let major = ONE as i16 - minor;
        let (x, y) = if a <= b { (minor, major) } else { (major, minor) };
        Ok(Motion { x: if u < 0. { -x } else { x }, y: if v < 0. { -y } else { y } })
    }
    pub(crate) fn normal_load(self) -> Option<f64> {
        self.continuous.and_then(|f| f.normal_load())
    }
    fn at(self, x: i64, y: i64) -> f64 {
        if x < 0 || y < 0 || x >= self.side as i64 || y >= self.side as i64 {
            0.0
        } else {
            self.alpha.get(y as usize * self.side + x as usize).map_or(0.0, |&a| f64::from(a) / 255.0)
        }
    }
    fn sample(self, x: f64, y: f64) -> f64 {
        let u = (x + 1.0) * 0.5 * self.side as f64 - 0.5;
        let v = (y + 1.0) * 0.5 * self.side as f64 - 0.5;
        let ix = u.floor() as i64;
        let iy = v.floor() as i64;
        let a = u - u.floor();
        let b = v - v.floor();
        (self.at(ix, iy) * (1.0 - a) + self.at(ix + 1, iy) * a) * (1.0 - b)
            + (self.at(ix, iy + 1) * (1.0 - a) + self.at(ix + 1, iy + 1) * a) * b
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RasterContact {
    writable: Vec<bool>,
    touch: Vec<u16>,
    // Allocated only for the opt-in continuous load-dependent face flow.
    pressure: Option<Vec<u16>>,
    motion: Motion,
}
impl RasterContact {
    pub fn contact(&self) -> Contact<'_> {
        Contact { writable: &self.writable, touch: &self.touch, motion: self.motion }
    }
    /// Single additional admitted contact gate, not a selection or transport
    /// boundary. The existing tip alpha/opacity is already in touch.
    pub(crate) fn modulate_touch(&mut self, r: Rect, mut gate: impl FnMut(u32, u32) -> u16) -> Result<(), Error> {
        if self.touch.len() != r.pixels() || self.pressure.as_ref().is_some_and(|p| p.len() != self.touch.len()) {
            return Err(Error::Contact);
        }
        let (x, y, w, _) = r.xywh();
        for (i, v) in self.touch.iter_mut().enumerate() {
            let q = gate(x + i as u32 % w, y + i as u32 / w);
            if q > ONE {
                return Err(Error::Contact);
            }
            *v = ((u32::from(*v) * u32::from(q) + u32::from(ONE) / 2) / u32::from(ONE)) as u16;
            if let Some(pressure) = &mut self.pressure {
                let p = pressure.get_mut(i).ok_or(Error::Contact)?;
                // The SAME original support gate, once. Do not use the
                // already opacity-weighted touch as the pressure amplitude.
                *p = if *v == 0 {
                    0
                } else {
                    ((u32::from(*p) * u32::from(q) + u32::from(ONE) / 2) / u32::from(ONE)) as u16
                };
            }
        }
        Ok(())
    }
    pub(crate) fn pressure(&self) -> Option<&[u16]> {
        self.pressure.as_deref()
    }
    /// A native brush pulse exists only when admitted contact survives all
    /// opacity/shape/tooth gates and integer quantization. Keep the writable
    /// ROI distinct: a contact-bearing pulse may still level into neighbours.
    pub(crate) fn has_effective_touch(&self) -> bool {
        self.touch.iter().any(|&q| q != 0)
    }
    pub fn touch(&self) -> &[u16] {
        &self.touch
    }
    pub fn writable(&self) -> &[bool] {
        &self.writable
    }
}
/// Only a complete admitted ROI for the actual dab is accepted; clipping
/// inside a model or missing halo cannot be mistaken for an edge.
/// Selection is binary for this first pilot: host refuses a feathered mask
/// until all flux/setting boundaries have actual fractional authority.
pub fn raster_contact(
    extent: Extent,
    rect: Rect,
    dab: Dab,
    tip: Tip<'_>,
    allowed: &[bool],
    motion: Motion,
) -> Result<RasterContact, Error> {
    raster_contact_with_pressure(extent, rect, dab, tip, allowed, motion, false)
}

pub(crate) fn raster_contact_with_pressure(
    extent: Extent,
    rect: Rect,
    dab: Dab,
    tip: Tip<'_>,
    allowed: &[bool],
    motion: Motion,
    pressure_enabled: bool,
) -> Result<RasterContact, Error> {
    if dab_roi(extent, dab)? != Some(rect)
        || allowed.len() != rect.pixels()
        || u32::from(motion.x.unsigned_abs()) + u32::from(motion.y.unsigned_abs()) > u32::from(ONE)
    {
        return Err(Error::Contact);
    }
    let gain = f64::from(dab.alpha) * f64::from(dab.opacity);
    let load = if pressure_enabled {
        Some(tip.normal_load().filter(|v| v.is_finite() && (0.0..=1.0).contains(v)).ok_or(Error::Contact)?)
    } else {
        None
    };
    if let Some(footprint) = tip.continuous {
        // Already in canvas axes; do not rotate the actual contact twice.
        if (dab.roundness - 1.).abs() > 1e-6 || dab.flip != [false; 2] {
            return Err(Error::Contact);
        }
        let shape =
            footprint.raster([f64::from(dab.center[0]), f64::from(dab.center[1])], f64::from(dab.radius), rect)?;
        if shape.len() != rect.pixels() || shape.iter().any(|&v| !(0.0..=1.0).contains(&v)) {
            return Err(Error::Contact);
        }
        let touch: Vec<u16> = shape
            .iter()
            .zip(allowed)
            .map(|(&shape, &yes)| {
                if yes {
                    (f64::from(shape) * gain * f64::from(ONE)).round().clamp(0.0, f64::from(ONE)) as u16
                } else {
                    0
                }
            })
            .collect();
        // Actual settled continuous geometry × independent normalized load.
        // Alpha/opacity only admit the cell; never multiply pressure by them.
        let pressure = load.map(|load| {
            shape
                .into_iter()
                .zip(&touch)
                .map(|(shape, &touch)| {
                    if touch == 0 {
                        0
                    } else {
                        (f64::from(shape) * load * f64::from(ONE)).round().clamp(0.0, f64::from(ONE)) as u16
                    }
                })
                .collect()
        });
        return Ok(RasterContact { writable: allowed.to_vec(), touch, pressure, motion });
    }
    let (sin, cos) = f64::from(dab.angle).sin_cos();
    let radius = f64::from(dab.radius);
    let ratio = f64::from(dab.roundness);
    let mut touch = vec![0; rect.pixels()];
    for (i, (cell, &writable)) in touch.iter_mut().zip(allowed).enumerate() {
        if !writable {
            continue;
        }
        let x = f64::from(rect.x) + (i % rect.width as usize) as f64 + 0.5 - f64::from(dab.center[0]);
        let y = f64::from(rect.y) + (i / rect.width as usize) as f64 + 0.5 - f64::from(dab.center[1]);
        let mut u = (cos * x + sin * y) / radius;
        let mut v = (-sin * x + cos * y) / (radius * ratio);
        if dab.flip[0] {
            u = -u;
        }
        if dab.flip[1] {
            v = -v;
        }
        if u.abs() > 1.0 || v.abs() > 1.0 {
            continue;
        }
        *cell = (tip.sample(u, v) * gain * f64::from(ONE)).round().clamp(0.0, f64::from(ONE)) as u16;
    }
    Ok(RasterContact { writable: allowed.to_vec(), touch, pressure: None, motion })
}

/// Actual accepted subpixel displacement in canvas pixel units. Reject a
/// longer movement; do not synthesize extra paint deposits to span a gap.
pub fn exact_motion(delta: [f32; 2]) -> Result<Motion, Error> {
    if delta.iter().any(|v| !v.is_finite()) {
        return Err(Error::Contact);
    }
    let a = f64::from(delta[0]).abs();
    let b = f64::from(delta[1]).abs();
    if a + b > 1.0 {
        return Err(Error::Contact);
    }
    signed_parts(delta, a * f64::from(ONE), b * f64::from(ONE))
}
/// Optional directional transport per accepted ordinary stamp, NOT a metric
/// displacement. Caller supplies a separately explicit per-dab strength, one
/// face max; a long actual stamp spacing cannot multiply deposit or movement.
/// Consecutive input positions establish orientation only.
pub fn directional_motion(delta: [f32; 2], strength: u16) -> Result<Motion, Error> {
    if strength > ONE || delta.iter().any(|v| !v.is_finite()) {
        return Err(Error::Contact);
    }
    let a = f64::from(delta[0]).abs();
    let b = f64::from(delta[1]).abs();
    if a + b == 0.0 {
        return Ok(Motion::default());
    }
    signed_parts(delta, a * f64::from(strength) / (a + b), b * f64::from(strength) / (a + b))
}
/// Round the minor Q10 share of two represented, nonnegative transformed
/// magnitudes, nearest with even half ties. For finite f32 input directions
/// and the bounded tensor, the products below are finite. The initial
/// floating quotient only locates the neighboring integers; it cannot skip
/// a half step. Comparing the midpoint cross products avoids mistaking a
/// rounded quotient of k+1/2 for an exact tie. If product rounds coincide,
/// their correctly rounded fused residuals distinguish the actual products.
/// A tie is not widened by an arbitrary epsilon.
fn guided_minor_share(minor: f64, major: f64) -> i16 {
    let lower = (minor * f64::from(ONE) / (minor + major)).floor() as i16;
    let midpoint = f64::from(2 * lower + 1);
    let opposite = f64::from(2 * ONE) - midpoint;
    let left = minor * opposite;
    let right = major * midpoint;
    let (left, right) =
        if left == right { (minor.mul_add(opposite, -left), major.mul_add(midpoint, -right)) } else { (left, right) };
    if left > right || (left == right && lower % 2 != 0) { lower + 1 } else { lower }
}

fn signed_parts(delta: [f32; 2], a: f64, b: f64) -> Result<Motion, Error> {
    let total = (a + b).round().clamp(0.0, f64::from(ONE)) as i16;
    let x = a.round().clamp(0.0, f64::from(total)) as i16;
    let y = total - x;
    Ok(Motion { x: if delta[0] < 0.0 { -x } else { x }, y: if delta[1] < 0.0 { -y } else { y } })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(units: [u32; 5]) -> Stock {
        Stock::new(units).unwrap()
    }
    fn wet(n: u32) -> Cell {
        Cell::new(s([n, 0, 0, 0, 0]), Stock::EMPTY).unwrap()
    }
    fn take(extent: Extent, rect: Rect, cells: Vec<Cell>) -> Region {
        assert!(rect.fits(extent));
        Region::of_film(rect, &Film::from_cells(rect.width as usize, rect.height as usize, cells).unwrap()).unwrap()
    }
    fn set_cell(full: &mut RawPlanes, extent: Extent, x: u32, y: u32, c: Cell) {
        let at = (y as usize * extent.width as usize + x as usize) * 4;
        encode_at(full, at, c).unwrap();
    }
    fn dab(center: [f32; 2]) -> Dab {
        Dab { center, radius: 1.0, roundness: 1.0, angle: 0.0, alpha: 1.0, opacity: 1.0, flip: [false; 2] }
    }

    #[test]
    fn exact_raw_10_channel_layout_no_premultiply_or_alpha_bound() {
        let m = s([255, 256, 511, 1024, 12345]);
        let f = s([0, 17, 300, 2000, 81]);
        let cell = Cell::new(m, f).unwrap();
        let extent = Extent::new(2, 2).unwrap();
        let rect = Rect::new(extent, 1, 1, 1, 1).unwrap();
        let part = take(extent, rect, vec![cell]);
        assert_eq!(part.planes[0], [255, 0, 0, 255]);
        assert_eq!(part.planes[1], [0, 0, 1, 255]);
        assert_eq!(part.planes[2], [17, 0, 255, 255]);
        assert_eq!(part.planes[3], [1, 44, 1, 255]);
        assert_eq!(part.planes[4], [0, 4, 208, 255]);
        assert_eq!(part.planes[5], [7, 57, 48, 255]);
        assert_eq!(part.planes[6], [81, 0, 0, 255]);
        assert_eq!(part.film().unwrap().cells(), &[cell]);
        let mut full = empty_full(extent);
        set_cell(&mut full, extent, 1, 1, cell);
        assert_eq!(raw_bounds(extent, &full[0]).unwrap(), Some(DataBounds { x0: 1, y0: 1, x1: 2, y1: 2 }));
        let t = validate_full(extent, &full).unwrap();
        assert_eq!(t.mobile, m.units().map(u64::from));
        assert_eq!(t.fixed, f.units().map(u64::from));
        assert_eq!(extract(extent, rect, &full).unwrap(), part);
    }

    #[test]
    fn sparse_region_writer_exact_canonical_bytes_and_sticky_refusal() {
        let extent = Extent::new(11, 9).unwrap();
        let rect = Rect::new(extent, 3, 4, 4, 3).unwrap();
        let a = Cell::new(s([255, 256, 511, 1024, 12345]), s([0, 17, 300, 2000, 81])).unwrap();
        let b = Cell::new(Stock::EMPTY, s([0, 1, 0, 65534, 0])).unwrap();
        let mut dense = vec![Cell::default(); rect.pixels()];
        dense[2] = a;
        dense[11] = b;
        let reference = take(extent, rect, dense);
        let mut writer = SparseRegionWriter::new(rect);
        writer.push(2, a).unwrap();
        writer.push(11, b).unwrap();
        assert_eq!(writer.encoded_cells(), 2);
        let actual = writer.finish().unwrap();
        assert_eq!(actual, reference);
        assert_eq!(Region::new(rect, actual.planes().clone()).unwrap(), reference);
        for plane in actual.planes() {
            assert_eq!(&plane[0..8], &[0, 0, 0, 255, 0, 0, 0, 255]);
        }
        let empty = SparseRegionWriter::new(rect).finish().unwrap();
        assert_eq!(empty.planes(), &empty_planes(rect.pixels()));

        // Duplicate, descending, out-of-ROI (including usize::MAX), and
        // zero-as-occupied are all sticky failure. Earlier staged bytes
        // cannot escape as a seemingly successful partial Region.
        for (index, cell, error) in [
            (4, a, Error::Rect),
            (1, a, Error::Rect),
            (12, a, Error::Rect),
            (usize::MAX, a, Error::Rect),
            (5, Cell::default(), Error::Cell),
        ] {
            let mut refused = SparseRegionWriter::new(rect);
            refused.push(4, b).unwrap();
            assert_eq!(refused.push(index, cell), Err(error));
            assert_eq!(refused.push(11, a), Err(error));
            assert_eq!(refused.encoded_cells(), 1);
            assert_eq!(refused.finish(), Err(error));
        }
    }

    #[test]
    fn strict_caps_shape_and_foreign_region() {
        assert_eq!(Extent::new(0, 1), Err(Error::Extent));
        assert_eq!(Extent::new(u32::MAX, u32::MAX), Err(Error::Extent));
        assert_eq!(Extent::new(1024, 1025), Err(Error::Extent));
        let extent = Extent::new(512, 512).unwrap();
        assert_eq!(Rect::new(extent, 0, 0, 257, 1), Err(Error::Rect));
        assert_eq!(Rect::new(extent, 511, 0, 2, 1), Err(Error::Rect));
        let rect = Rect::new(extent, 511, 511, 1, 1).unwrap();
        let mut p = empty_planes(1);
        p[0] = vec![255, 255, 0, 255];
        p[1][1] = 1;
        assert_eq!(Region::new(rect, p), Err(Error::Cell));
        let p = std::array::from_fn(|i| if i == 6 { vec![0; 3] } else { vec![0, 0, 0, 255] });
        assert_eq!(Region::new(rect, p), Err(Error::Length));
        let small = Extent::new(1, 1).unwrap();
        assert_eq!(extract(small, rect, &empty_full(small)), Err(Error::Rect));
        assert_eq!(validate_full(small, &[vec![0; 4]]), Err(Error::Length));
        let mut bad = empty_full(small);
        bad[0] = vec![255, 255, 1, 255];
        assert_eq!(validate_full(small, &bad), Err(Error::Cell));
        let mut bad = empty_full(small);
        bad[6][2] = 1;
        assert_eq!(validate_full(small, &bad), Err(Error::Cell));
        let mut bad = empty_full(small);
        bad[0][3] = 0;
        assert_eq!(validate_full(small, &bad), Err(Error::Cell));
    }

    #[test]
    fn actual_roi_stage_carries_and_changes_only_measured_rect() {
        let extent = Extent::new(512, 48).unwrap();
        let mut full = empty_full(extent);
        let r = Rect::new(extent, 254, 11, 4, 2).unwrap();
        let chosen = Cell::new(s([60, 0, 0, 0, 40]), Stock::EMPTY).unwrap();
        set_cell(&mut full, extent, 255, 11, chosen);
        let sentinel = wet(12);
        set_cell(&mut full, extent, 253, 11, sentinel);
        set_cell(&mut full, extent, 258, 11, sentinel);
        let mut owner = Owner::new(7, 12, extent, PALETTE_LAYOUT).unwrap();
        let mut brush = BrushLoad::empty(100).unwrap();
        let before = validate_full(extent, &full).unwrap().with_brush(brush);
        let actual = extract(extent, r, &full).unwrap();
        let allowed = [true; 8];
        let touch = [0, ONE, 0, 0, 0, 0, 0, 0];
        let p = stage(
            owner,
            actual,
            brush,
            Contact { writable: &allowed, touch: &touch, motion: Motion::default() },
            Rates { pickup: ONE, ..Rates::default() },
        )
        .unwrap();
        assert_eq!(p.report.picked, 100);
        assert_eq!(p.next_owner().revision(), 13);
        assert_eq!(p.brush_after.stock(), chosen.mobile());
        p.commit_cpu(&mut owner, &mut full, &mut brush).unwrap();
        assert_eq!(owner.revision(), 13);
        assert_eq!(decode_at(&full, (11 * 512 + 255) * 4).unwrap(), Cell::default());
        assert_eq!(decode_at(&full, (11 * 512 + 253) * 4).unwrap(), sentinel);
        assert_eq!(decode_at(&full, (11 * 512 + 258) * 4).unwrap(), sentinel);
        // New actual adjacent ROI, same brush and independent measured rows.
        let r2 = Rect::new(extent, 258, 12, 3, 1).unwrap();
        let p = stage(
            owner,
            extract(extent, r2, &full).unwrap(),
            brush,
            Contact { writable: &[true; 3], touch: &[0, ONE, 0], motion: Motion::default() },
            Rates { deposit: ONE, ..Rates::default() },
        )
        .unwrap();
        assert_eq!(p.report.deposited, 100);
        p.commit_cpu(&mut owner, &mut full, &mut brush).unwrap();
        assert_eq!(owner.revision(), 14);
        assert_eq!(brush.stock(), Stock::EMPTY);
        assert_eq!(decode_at(&full, (12 * 512 + 259) * 4).unwrap(), chosen);
        assert_eq!(validate_full(extent, &full).unwrap().with_brush(brush), before);
    }

    #[test]
    fn staged_bytes_revision_brush_and_noop_rollback() {
        let extent = Extent::new(2, 1).unwrap();
        let r = Rect::new(extent, 0, 0, 2, 1).unwrap();
        let mut full = empty_full(extent);
        set_cell(&mut full, extent, 0, 0, wet(80));
        let owner = Owner::new(3, 4, extent, PALETTE_LAYOUT).unwrap();
        let brush = BrushLoad::empty(50).unwrap();
        let c = Contact { writable: &[true; 2], touch: &[ONE, 0], motion: Motion::default() };
        let p = stage(owner, extract(extent, r, &full).unwrap(), brush, c, Rates { pickup: ONE, ..Rates::default() })
            .unwrap();
        let mut other = owner.advanced().unwrap();
        let mut b = brush;
        let snapshot = full.clone();
        assert_eq!(p.clone().commit_cpu(&mut other, &mut full, &mut b), Err(Error::Stale));
        assert_eq!(full, snapshot);
        assert_eq!(b, brush);
        let mut other = owner;
        let mut b = BrushLoad::new(60, Stock::EMPTY).unwrap();
        assert_eq!(p.clone().commit_cpu(&mut other, &mut full, &mut b), Err(Error::Stale));
        assert_eq!(full, snapshot);
        assert_eq!(other, owner);
        full[0][0] = 79;
        let modified = full.clone();
        let mut b = brush;
        assert_eq!(p.commit_cpu(&mut other, &mut full, &mut b), Err(Error::Stale));
        assert_eq!(full, modified);
        assert_eq!(b, brush);
        assert_eq!(other, owner);
        let noop = stage(owner, extract(extent, r, &full).unwrap(), brush, c, Rates::default()).unwrap();
        assert!(!noop.changed());
        assert_eq!(noop.next_owner(), owner);
        noop.commit_cpu(&mut other, &mut full, &mut b).unwrap();
        assert_eq!(other, owner);
        assert_eq!(full, modified);
        assert_eq!(b, brush);
    }

    #[test]
    fn brush_receipt_exact_owner_layout_capacity_and_trailing_refusal() {
        let extent = Extent::new(31, 19).unwrap();
        let o = Owner::new(17, 91, extent, PALETTE_LAYOUT).unwrap();
        let b = BrushLoad::new(1024, s([7, 11, 17, 19, 301])).unwrap();
        let wire = encode_brush(o, b);
        assert_eq!(wire.len(), BRUSH_WIRE_SIZE);
        assert_eq!(decode_brush(o, &wire), Ok(b));
        assert_eq!(decode_brush(o.advanced().unwrap(), &wire), Err(Error::Stale));
        assert_eq!(decode_brush(Owner::new(18, 91, extent, PALETTE_LAYOUT).unwrap(), &wire), Err(Error::Stale));
        assert_eq!(decode_brush(o, &wire[..59]), Err(Error::Wire));
        let mut extra = wire.to_vec();
        extra.push(0);
        assert_eq!(decode_brush(o, &extra), Err(Error::Wire));
        let mut changed = wire;
        changed[32] = 2;
        assert_eq!(decode_brush(o, &changed), Err(Error::Layout));
        let mut changed = wire;
        changed[36..40].copy_from_slice(&(transport::BRUSH_CAP + 1).to_le_bytes());
        assert!(matches!(decode_brush(o, &changed), Err(Error::Transport(transport::Error::Amount))));
        let mut changed = wire;
        changed[36..40].copy_from_slice(&1u32.to_le_bytes());
        assert!(decode_brush(o, &changed).is_err());
        assert_eq!(Owner::new(1, u64::MAX, extent, PALETTE_LAYOUT).unwrap().advanced(), Err(Error::Revision));
    }

    #[test]
    fn contact_actual_tip_rotation_flip_alpha_and_clip() {
        let extent = Extent::new(8, 8).unwrap();
        let d = dab([2.0, 2.0]);
        let r = dab_roi(extent, d).unwrap().unwrap();
        assert_eq!(r.xywh(), (0, 0, 4, 4));
        let pixels = [255, 0, 255, 0];
        let tip = Tip::new(2, &pixels).unwrap();
        let base = raster_contact(extent, r, d, tip, &[true; 16], Motion::default()).unwrap();
        let idx = |x: usize, y: usize| y * 4 + x;
        assert_eq!(base.touch()[idx(1, 1)], ONE);
        assert_eq!(base.touch()[idx(2, 1)], 0);
        assert_eq!(base.touch()[idx(0, 1)], 0);
        let flipped =
            raster_contact(extent, r, Dab { flip: [true, false], ..d }, tip, &[true; 16], Motion::default()).unwrap();
        assert_eq!(flipped.touch()[idx(1, 1)], 0);
        assert_eq!(flipped.touch()[idx(2, 1)], ONE);
        let mut allow = [true; 16];
        allow[idx(1, 1)] = false;
        let clipped =
            raster_contact(extent, r, Dab { alpha: 0.5, opacity: 0.5, ..d }, tip, &allow, Motion::default()).unwrap();
        assert_eq!(clipped.touch()[idx(1, 1)], 0);
        assert_eq!(clipped.touch()[idx(1, 2)], 256);
        let edge = dab([0.0, 0.0]);
        let er = dab_roi(extent, edge).unwrap().unwrap();
        assert_eq!(er.xywh(), (0, 0, 2, 2));
        assert!(dab_roi(extent, dab([-5.0, -5.0])).unwrap().is_none());
        assert_eq!(dab_roi(extent, Dab { radius: f32::NAN, ..d }), Err(Error::Contact));
        assert_eq!(dab_roi(extent, Dab { radius: 61.0, ..d }), Err(Error::Contact));
        assert_eq!(
            raster_contact(extent, Rect::new(extent, 1, 1, 2, 2).unwrap(), d, tip, &[true; 4], Motion::default()),
            Err(Error::Contact)
        );
        assert!(Tip::new(2, &[0; 3]).is_err());
    }

    #[test]
    fn analytic_contact_uses_single_native_gain_and_refuses_untrusted_shape() {
        struct Geometry(f32, bool);
        impl AnalyticContact for Geometry {
            fn raster(&self, _: [f64; 2], _: f64, r: Rect) -> Result<Vec<f32>, Error> {
                Ok(vec![self.0; r.pixels() - if self.1 { 1 } else { 0 }])
            }
        }
        let extent = Extent::new(8, 8).unwrap();
        let d = Dab { alpha: 0.5, opacity: 0.5, ..dab([2., 2.]) };
        let r = dab_roi(extent, d).unwrap().unwrap();
        let mut allowed = vec![true; r.pixels()];
        allowed[0] = false;
        let half = Geometry(0.5, false);
        let touch = raster_contact(extent, r, d, Tip::continuous(&half), &allowed, Motion::default()).unwrap();
        assert_eq!(touch.touch()[0], 0);
        assert!(touch.touch().iter().skip(1).all(|&v| v == ONE / 8));
        for bad in [Geometry(f32::NAN, false), Geometry(1.01, false), Geometry(0.5, true)] {
            assert_eq!(
                raster_contact(extent, r, d, Tip::continuous(&bad), &allowed, Motion::default()),
                Err(Error::Contact)
            );
        }
        assert_eq!(
            raster_contact(
                extent,
                r,
                Dab { flip: [true, false], ..d },
                Tip::continuous(&half),
                &allowed,
                Motion::default()
            ),
            Err(Error::Contact)
        );
    }

    #[test]
    fn actual_direction_owner_bounded_and_no_hidden_distance() {
        assert_eq!(exact_motion([0.25, -0.50]), Ok(Motion { x: 256, y: -512 }));
        assert_eq!(exact_motion([0.0, 0.0]), Ok(Motion::default()));
        assert_eq!(exact_motion([3.0, 0.0]), Err(Error::Contact));
        assert_eq!(directional_motion([5.0, -5.0], ONE), Ok(Motion { x: 512, y: -512 }));
        assert_eq!(directional_motion([-9.0, 0.0], 300), Ok(Motion { x: -300, y: 0 }));
        assert_eq!(directional_motion([0.0, 0.0], ONE), Ok(Motion::default()));
        assert_eq!(directional_motion([f32::INFINITY, 0.0], ONE), Err(Error::Contact));
        assert_eq!(directional_motion([1.0, 0.0], ONE + 1), Err(Error::Contact));
        for n in 0..=1024 {
            let a = n as f32 / 1024.0;
            let m = exact_motion([a, -(1.0 - a)]).unwrap();
            assert_eq!(m.x.unsigned_abs() + m.y.unsigned_abs(), ONE);
        }
    }

    #[test]
    fn final_shape_guided_motion_remains_one_cardinal_budget_and_requires_authority() {
        struct Shape(Option<[f64; 2]>);
        impl AnalyticContact for Shape {
            fn raster(&self, _: [f64; 2], _: f64, rect: Rect) -> Result<Vec<f32>, Error> {
                Ok(vec![1.; rect.pixels()])
            }
            fn drag_anisotropy(&self) -> Option<[f64; 2]> {
                self.0
            }
        }
        let shape = Shape(Some([0., 0.6]));
        let guided = Tip::continuous_with_drag_guidance(&shape, ONE).unwrap();
        // Independent 45-degree 2:1 ellipse q=[0,3/5]. True magnitude
        // ratio is 10:3, then Q10 cardinal sum gives [788,236].
        assert_eq!(guided.drag_motion([1., 0.]), Ok(Motion { x: 788, y: 236 }));
        assert_eq!(guided.drag_motion([-1., 0.]), Ok(Motion { x: -788, y: -236 }));
        assert_eq!(guided.drag_motion([0., 1.]), Ok(Motion { x: 236, y: 788 }));
        assert_eq!(guided.drag_motion([0., 0.]), Ok(Motion::default()));
        let neutral = Tip::continuous_with_drag_guidance(&shape, 0).unwrap();
        let circular = Shape(Some([0., 0.]));
        let isotropic = Tip::continuous_with_drag_guidance(&circular, ONE).unwrap();
        for x in -64..=64 {
            for y in -64..=64 {
                let delta = [x as f32, y as f32];
                let old = directional_motion(delta, ONE).unwrap();
                assert_eq!(neutral.drag_motion(delta), Ok(old));
                assert_eq!(isotropic.drag_motion(delta), Ok(old));
                let m = guided.drag_motion(delta).unwrap();
                let total = m.x.unsigned_abs() + m.y.unsigned_abs();
                assert_eq!(total, if x == 0 && y == 0 { 0 } else { ONE });
                assert_eq!(guided.drag_motion([-delta[0], -delta[1]]), Ok(Motion { x: -m.x, y: -m.y }));
            }
        }
        assert!(Tip::continuous_with_drag_guidance(&Shape(None), ONE).is_err());
        assert!(Tip::continuous_with_drag_guidance(&Shape(Some([f64::NAN, 0.])), ONE).is_err());
        assert!(Tip::continuous_with_drag_guidance(&Shape(Some([1.1, 0.])), ONE).is_err());
        assert!(Tip::continuous_with_drag_guidance(&shape, ONE + 1).is_err());
        assert_eq!(guided.drag_motion([f32::INFINITY, 0.]), Err(Error::Contact));
        assert_eq!(Tip::new(1, &[255]).unwrap().drag_motion([1., 0.]), Ok(Motion { x: ONE as i16, y: 0 }));
    }

    #[test]
    fn guided_half_ties_are_even_and_quarter_turns_do_not_prefer_an_axis() {
        struct Shape([f64; 2]);
        impl AnalyticContact for Shape {
            fn raster(&self, _: [f64; 2], _: f64, rect: Rect) -> Result<Vec<f32>, Error> {
                Ok(vec![1.; rect.pixels()])
            }
            fn drag_anisotropy(&self) -> Option<[f64; 2]> {
                Some(self.0)
            }
        }
        // All 512 exactly representable Q10 half ties attainable with a
        // diagonal physical direction and a diagonal bounded tensor.
        // q=(2j+1)/1024 after the full-strength factor; raw X share is
        // 512+j+1/2. The even integer is selected independently below.
        for j in -256i16..256 {
            let q = f64::from(2 * j + 1) / 512.;
            let shape = Shape([q, 0.]);
            let rotated = Shape([-q, 0.]);
            let a = Tip::continuous_with_drag_guidance(&shape, ONE).unwrap();
            let b = Tip::continuous_with_drag_guidance(&rotated, ONE).unwrap();
            let lower = 512 + j;
            let x = lower + lower.rem_euclid(2);
            let y = ONE as i16 - x;
            assert_eq!(a.drag_motion([1., 1.]), Ok(Motion { x, y }));
            assert_eq!(b.drag_motion([-1., 1.]), Ok(Motion { x: -y, y: x }));
            assert_eq!(b.drag_motion([1., 1.]), Ok(Motion { x: y, y: x }));
        }
        // Every interior minor-side midpoint, both represented neighbors
        // of either magnitude. Direct magnitudes prove division rounding
        // cannot convert these strictly one-sided cases into false ties.
        for lower in 0i16..ONE as i16 / 2 {
            let a = f64::from(lower) + 0.5;
            let b = f64::from(ONE) - a;
            assert_eq!(guided_minor_share(a, b), lower + lower.rem_euclid(2));
            assert_eq!(guided_minor_share(a.next_down(), b), lower);
            assert_eq!(guided_minor_share(a.next_up(), b), lower + 1);
            assert_eq!(guided_minor_share(a, b.next_down()), lower + 1);
            assert_eq!(guided_minor_share(a, b.next_up()), lower);
        }
        // General off-diagonal cases preserve cardinal signs and exact
        // quarter-turn/swap identities, not just a pair of special ties.
        for [q, r] in [[0.3, 0.6], [-0.21, 0.49], [0., -1.], [1., 0.]] {
            let original = Shape([q, r]);
            let rotated = Shape([-q, -r]);
            let swapped = Shape([-q, r]);
            for strength in [1, 341, ONE] {
                let a = Tip::continuous_with_drag_guidance(&original, strength).unwrap();
                let b = Tip::continuous_with_drag_guidance(&rotated, strength).unwrap();
                let c = Tip::continuous_with_drag_guidance(&swapped, strength).unwrap();
                for x in -16..=16 {
                    for y in -16..=16 {
                        let [x, y] = [x as f32, y as f32];
                        let m = a.drag_motion([x, y]).unwrap();
                        assert_eq!(b.drag_motion([-y, x]), Ok(Motion { x: -m.y, y: m.x }));
                        assert_eq!(c.drag_motion([y, x]), Ok(Motion { x: m.y, y: m.x }));
                        assert_eq!(a.drag_motion([-x, -y]), Ok(Motion { x: -m.x, y: -m.y }));
                        assert_eq!(m.x.unsigned_abs() + m.y.unsigned_abs(), if x == 0. && y == 0. { 0 } else { ONE });
                    }
                }
            }
        }
        // Explicit compatibility at an old half tie, including the legacy
        // exact displacement helper; neither is changed by this correction.
        let old = Motion { x: 513, y: 511 };
        assert_eq!(directional_motion([1025., 1023.], ONE), Ok(old));
        assert_eq!(exact_motion([1025. / 2048., 1023. / 2048.]), Ok(old));
        assert_eq!(
            Tip::continuous_with_drag_guidance(&Shape([1., 0.]), 0).unwrap().drag_motion([1025., 1023.]),
            Ok(old)
        );
        assert_eq!(
            Tip::continuous_with_drag_guidance(&Shape([0., 0.]), ONE).unwrap().drag_motion([1025., 1023.]),
            Ok(old)
        );
    }

    #[test]
    fn projected_contact_real_finite_deposit_and_protected_neighbor() {
        let extent = Extent::new(8, 8).unwrap();
        let d = dab([3.0, 3.0]);
        let r = dab_roi(extent, d).unwrap().unwrap();
        let mut full = empty_full(extent);
        let mut owner = Owner::new(22, 3, extent, PALETTE_LAYOUT).unwrap();
        let mut brush = BrushLoad::new(100, s([30, 20, 0, 0, 50])).unwrap();
        let before = validate_full(extent, &full).unwrap().with_brush(brush);
        let mut allowed = [true; 16];
        allowed[5] = false;
        let tip = Tip::new(2, &[255; 4]).unwrap();
        let rc = raster_contact(extent, r, d, tip, &allowed, Motion::default()).unwrap();
        let p = stage(
            owner,
            extract(extent, r, &full).unwrap(),
            brush,
            rc.contact(),
            Rates { deposit: ONE, ..Rates::default() },
        )
        .unwrap();
        assert_eq!(p.report.deposited, 100);
        assert_eq!(p.after.film().unwrap().cells()[5], Cell::default());
        assert_eq!(p.after.film().unwrap().cells().iter().filter(|c| c.height() > 0).count(), 3);
        p.commit_cpu(&mut owner, &mut full, &mut brush).unwrap();
        assert_eq!(owner.revision(), 4);
        assert_eq!(validate_full(extent, &full).unwrap().with_brush(brush), before);
    }
}
