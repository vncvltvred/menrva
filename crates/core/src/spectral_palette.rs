//! Versioned immutable four-slot spectral palette for a NEW material owner.
//! Four explicit K,S input spectra plus the existing optically empty binder;
//! exact mobile/fixed volume quantities remain owned elsewhere. No RGB
//! inversion, measured pigment identity inference, or changes to old kind3.
//! Original local CIE D65 and CIE1931 2° files are admitted by the existing
//! hash-verifying parser; original bytes retained for stable reopen. No
//! bundled standards, arbitrary illuminant substitution or monitor proof.
//! The exact 81-band finite diffuse model is projected to a single ordinary
//! sRGB/alpha layer: wavelength-dependent transmission cannot be represented
//! by RGBA. Gamut and raw preclip coordinates are explicitly retained.

use crate::munsell::spectral::{Illuminant, MAX_BYTES as CIE_MAX_BYTES, Observer, Official};
use crate::pigment_mixture::{
    self as mix, Coefficients, DisplayReference, Origin, Pigment, Protocol, RelativeResponse, Units,
};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fmt, sync::Arc};

pub const SLOT_COUNT: usize = 4;
pub const CHANNELS: usize = 5;
pub const BINDER: usize = 4;
pub const MAX_PALETTE_BYTES: usize = 544 * 1024;
pub const VOLUME_QUANTA_PER_DEPTH: f64 = 8192.;
pub const MIN_DEPTH_SCALE: f64 = 0.000001;
pub const MAX_DEPTH_SCALE: f64 = 8.;
pub const CELL_VOLUME_CAP: u32 = 65_535;
pub const MAX_CANVAS_SIDE: usize = 1024;
pub const MAX_REGION_SIDE: usize = 256;
// The existing native region renderer admits a 256x256 changed box,
// then recomputes one additional pixel of actual relief on both sides.
// Direct diffuse region remains 256; only the explicit display adapter
// may evaluate the complete 258x258 output halo as one bounded transaction.
const MAX_DISPLAY_REGION_SIDE: usize = MAX_REGION_SIDE + 2;
pub const MAX_UNIQUE_SPECTRA: usize = 8192;
const CACHE_LEN: usize = 8192;
const MAGIC: &[u8; 8] = b"PCSPAL1\0";
const SOURCE_CSV: u8 = 0;
const SOURCE_VIRTUAL: u8 = 1;
const VIRTUAL_NAMES: [&str; 4] =
    ["Virtual short-band return", "Virtual long-band return", "Virtual broad scatter", "Virtual middle-band absorber"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Size,
    Wire,
    Integrity,
    NonCanonical,
    Source,
    Protocol,
    Scale,
    Standard,
    Stock,
    Optical,
    Extent,
    MissingCell,
    WrongPalette,
    WorkBudget,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self{
            Self::Size=>"Spectral palette metadata exceeded the bounded file/field size",
            Self::Wire=>"Invalid v1 spectral palette metadata structure",
            Self::Integrity=>"Spectral palette SHA256 trailer did not match its exact bytes",
            Self::NonCanonical=>"Noncanonical spectral palette bytes",
            Self::Source=>"Invalid explicit coefficient source, original CSV or immutable virtual snapshot",
            Self::Protocol=>"Four slots require one exact declared unit, origin, medium and preparation protocol",
            Self::Scale=>"Explicit assumed depth-to-length scale outside the software bounds",
            Self::Standard=>"Original hash-verified CIE D65 and CIE1931 2° source files are required",
            Self::Stock=>"Material amounts exceed the actual conserved cell capacity",
            Self::Optical=>"Bounded 81-band film / relative response could not be calculated",
            Self::Extent=>"Spectral projection extent exceeds the bounded canvas/region",
            Self::MissingCell=>"Actual source material cell unavailable; it was not replaced with an empty cell",
            Self::WrongPalette=>"The immutable material palette receipt differs; no automatic material substitution",
            Self::WorkBudget=>"More than 8192 exact spectral compositions in this region; use a smaller material transaction (no lower-quality fallback)",
        })
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PaletteId([u8; 32]);
impl PaletteId {
    pub fn bytes(self) -> [u8; 32] {
        self.0
    }
    pub fn hex(self) -> String {
        use std::fmt::Write as _;
        let mut result = String::with_capacity(64);
        for b in self.0 {
            let _ = write!(result, "{b:02x}");
        }
        result
    }
}
fn digest(b: &[u8]) -> PaletteId {
    PaletteId(Sha256::digest(b).into())
}

#[derive(Clone, Debug, PartialEq)]
pub enum SlotSource {
    /// Exact original user-supplied K/S CSV, re-parsed at every reopen.
    /// Declared measurement status remains the common protocol's origin.
    Csv(Arc<[u8]>),
    /// Versioned stored MODEL snapshot. The profile is an authored virtual
    /// design reference, not independently authenticated physical material.
    /// Preserve the actual K/S numbers, rather than regenerating from
    /// a possibly changed platform math library. The v1 authored profile
    /// definition remains frozen; validation tolerates only numeric ULP-scale
    /// differences while actual stored coefficients drive every projection.
    VirtualSnapshotV1 { profile: u8 },
}
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pigment: Pigment,
    source: SlotSource,
}
impl Slot {
    pub fn csv(name: &str, p: Protocol, bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > mix::MAX_CSV_BYTES {
            return Err(Error::Size);
        }
        let pigment = Pigment::from_csv(name, p, bytes).map_err(|_| Error::Source)?;
        Ok(Self { pigment, source: SlotSource::Csv(Arc::from(bytes)) })
    }
    /// Build a fresh explicit authored virtual coefficient snapshot.
    /// The API does not accept RGB, color names as physical IDs or Munsell.
    pub fn virtual_snapshot(profile: u8, p: Protocol) -> Result<Self, Error> {
        let (name, coefficients) = mix::authored_virtual_coefficients(usize::from(profile)).ok_or(Error::Source)?;
        Self::stored_virtual(profile, name, p, coefficients)
    }
    fn stored_virtual(profile: u8, name: &str, p: Protocol, c: Coefficients) -> Result<Self, Error> {
        if p.origin() != Origin::Model
            || p.units() != Units::VirtualInverseLength
            || VIRTUAL_NAMES.get(usize::from(profile)).copied() != Some(name)
        {
            return Err(Error::Source);
        }
        // The named v1 authored curves are frozen source provenance. A
        // narrowly tolerant cross-platform check prevents mislabeled custom
        // coefficients from masquerading as the authored family; never
        // replace the stored numbers with the regenerated comparison.
        let (_, reference) = mix::authored_virtual_coefficients(usize::from(profile)).ok_or(Error::Source)?;
        let close = |a: &mix::Spectrum, b: &mix::Spectrum| a.iter().zip(b).all(|(&a, &b)| (a - b).abs() <= 2e-12);
        if !close(c.absorption(), reference.absorption()) || !close(c.scattering(), reference.scattering()) {
            return Err(Error::Source);
        }
        let pigment = Pigment::new(name, p, c).map_err(|_| Error::Source)?;
        Ok(Self { pigment, source: SlotSource::VirtualSnapshotV1 { profile } })
    }
    pub fn name(&self) -> &str {
        self.pigment.name()
    }
    pub fn pigment(&self) -> &Pigment {
        &self.pigment
    }
    pub fn protocol(&self) -> &Protocol {
        self.pigment.protocol()
    }
    pub fn coefficients(&self) -> &Coefficients {
        self.pigment.coefficients()
    }
    pub fn source(&self) -> &SlotSource {
        &self.source
    }
}

/// Exact original sampled light × CIE 1931 weights; same normalization
/// convention as pigment_mixture::relative_response. Precomputed once
/// per immutable palette rather than re-scanning both standard tables per cell.
#[derive(Clone, Debug)]
struct Weights {
    raw: mix::MatchingFunctions,
    scale: f64,
    white: mix::Triple,
}
impl Weights {
    fn new(light: &Illuminant, observer: &Observer) -> Result<Self, Error> {
        let lmax = light.values().iter().copied().fold(0., f64::max);
        let cmax = observer.values().iter().flatten().copied().fold(0., f64::max);
        if !(lmax > 0. && cmax > 0.) {
            return Err(Error::Standard);
        }
        let mut raw = [[0.; 3]; mix::N];
        let mut w = [0.; 3];
        for ((out, &l), f) in raw.iter_mut().zip(light.values()).zip(observer.values()) {
            for ((out, w), &f) in out.iter_mut().zip(&mut w).zip(f) {
                let q = (l / lmax) * (f / cmax);
                *out = q;
                *w += q;
            }
        }
        let [wx, wy, wz] = w;
        if !wy.is_finite() || wy < 1e-12 {
            return Err(Error::Standard);
        }
        let scale = 100. / wy;
        let white = [wx * scale, 100., wz * scale];
        if !white.into_iter().all(|x| x.is_finite() && (0.0..=1e9).contains(&x)) {
            return Err(Error::Standard);
        }
        Ok(Self { raw, scale, white })
    }
    fn integrate_pair(&self, film: &mix::FilmResult) -> Result<(RelativeResponse, RelativeResponse), Error> {
        let mut r = [0.; 3];
        let mut t = [0.; 3];
        for ((&reflection, band), weight) in film.reflectance.iter().zip(&film.bands).zip(&self.raw) {
            for ((rr, tt), &q) in r.iter_mut().zip(&mut t).zip(weight) {
                *rr += reflection * q;
                *tt += band.transmittance * q;
            }
        }
        let r = r.map(|v| v * self.scale);
        let t = t.map(|v| v * self.scale);
        if !r.into_iter().chain(t).all(|x| x.is_finite() && (0.0..=1e9).contains(&x)) {
            return Err(Error::Optical);
        }
        Ok((RelativeResponse { white: self.white, object: r }, RelativeResponse { white: self.white, object: t }))
    }
}
#[derive(Clone, Debug)]
pub struct Palette {
    slots: [Slot; SLOT_COUNT],
    protocol: Protocol,
    depth_scale: f64,
    light: Illuminant,
    observer: Observer,
    weights: Weights,
    light_bytes: Arc<[u8]>,
    observer_bytes: Arc<[u8]>,
    wire: Arc<[u8]>,
    id: PaletteId,
}
impl Palette {
    /// depth_scale = declared mm (or virtual optical length) per normalized
    /// virtual material depth (=8192 conserved volume quanta). This is an
    /// assumption, not a sensor-calibrated mapping of screen pixels to mm.
    /// Alpha is display, never the brush's volume inventory.
    pub fn new(
        slots: [Slot; SLOT_COUNT],
        depth_scale: f64,
        original_d65: &[u8],
        original_1931: &[u8],
    ) -> Result<Self, Error> {
        if !depth_scale.is_finite() || !(MIN_DEPTH_SCALE..=MAX_DEPTH_SCALE).contains(&depth_scale) {
            return Err(Error::Scale);
        }
        let protocol = slots.first().ok_or(Error::Protocol)?.protocol().clone();
        if slots.iter().any(|s| s.protocol() != &protocol) {
            return Err(Error::Protocol);
        }
        if original_d65.len() > CIE_MAX_BYTES || original_1931.len() > CIE_MAX_BYTES {
            return Err(Error::Size);
        }
        let light = Illuminant::from_csv("Original CIE D65", original_d65).map_err(|_| Error::Standard)?;
        let observer = Observer::from_csv("Original CIE 1931 2 degree", original_1931).map_err(|_| Error::Standard)?;
        if light.receipt().official() != Some(Official::D65) || observer.verified_cie() != Some(Official::Cie1931) {
            return Err(Error::Standard);
        }
        // Validate the actually sampled reference condition before the
        // palette can be bound to an artwork. No future arbitrary relight.
        mix::relative_response(&[1.; mix::N], light.values(), observer.values())
            .and_then(mix::d65_display_reference)
            .map_err(|_| Error::Standard)?;
        let weights = Weights::new(&light, &observer)?;
        let mut p = Self {
            slots,
            protocol,
            depth_scale,
            light,
            observer,
            weights,
            light_bytes: Arc::from(original_d65),
            observer_bytes: Arc::from(original_1931),
            wire: Arc::from(Vec::<u8>::new()),
            id: PaletteId([0; 32]),
        };
        let mut bytes = p.body()?;
        p.id = digest(&bytes);
        bytes.extend_from_slice(&p.id.0);
        if bytes.len() > MAX_PALETTE_BYTES {
            return Err(Error::Size);
        }
        p.wire = Arc::from(bytes);
        Ok(p)
    }
    /// Fresh authored virtual palette preserving the existing intended slot
    /// order (long, short, middle absorption, broad scatter). New spectral
    /// rendering is NOT the old three-band kind3 projection.
    pub fn authored_four(original_d65: &[u8], original_1931: &[u8]) -> Result<Self, Error> {
        let p = Protocol::new(
            Units::VirtualInverseLength,
            Origin::Model,
            "Authored virtual common medium (fixed state)",
            "Same synthetic coefficient-volume basis",
        )
        .map_err(|_| Error::Protocol)?;
        Self::new(
            [
                Slot::virtual_snapshot(1, p.clone())?,
                Slot::virtual_snapshot(0, p.clone())?,
                Slot::virtual_snapshot(3, p.clone())?,
                Slot::virtual_snapshot(2, p)?,
            ],
            1.,
            original_d65,
            original_1931,
        )
    }
    pub fn slots(&self) -> &[Slot; SLOT_COUNT] {
        &self.slots
    }
    pub fn protocol(&self) -> &Protocol {
        &self.protocol
    }
    pub fn depth_scale(&self) -> f64 {
        self.depth_scale
    }
    /// Digest of the canonical exact metadata body. Integrity/identity, not
    /// a digital signature or proof that user-declared K/S was measured.
    pub fn id(&self) -> PaletteId {
        self.id
    }
    pub fn wire(&self) -> &[u8] {
        &self.wire
    }
    pub fn wire_arc(&self) -> Arc<[u8]> {
        self.wire.clone()
    }
    pub fn require(&self, id: PaletteId) -> Result<(), Error> {
        if self.id != id { Err(Error::WrongPalette) } else { Ok(()) }
    }
    pub fn light(&self) -> &Illuminant {
        &self.light
    }
    pub fn observer(&self) -> &Observer {
        &self.observer
    }
    pub fn original_d65(&self) -> &[u8] {
        &self.light_bytes
    }
    pub fn original_1931(&self) -> &[u8] {
        &self.observer_bytes
    }
    fn body(&self) -> Result<Vec<u8>, Error> {
        let mut out = Vec::with_capacity(8192 + self.light_bytes.len() + self.observer_bytes.len());
        out.extend_from_slice(MAGIC);
        out.push(match self.protocol.units() {
            Units::PerMillimeter => 0,
            Units::VirtualInverseLength => 1,
        });
        out.push(match self.protocol.origin() {
            Origin::DeclaredMeasured => 0,
            Origin::Model => 1,
        });
        out.extend_from_slice(&[0, 0]); // strictly reserved
        put_float(&mut out, self.depth_scale);
        put_text(&mut out, self.protocol.medium_state())?;
        put_text(&mut out, self.protocol.method_id())?;
        for (ordinal, s) in self.slots.iter().enumerate() {
            out.push(ordinal as u8);
            match &s.source {
                SlotSource::Csv(_) => out.extend_from_slice(&[SOURCE_CSV, 255, 0]),
                SlotSource::VirtualSnapshotV1 { profile } => out.extend_from_slice(&[SOURCE_VIRTUAL, *profile, 0]),
            }
            put_text(&mut out, s.name())?;
            for &k in s.coefficients().absorption() {
                put_float(&mut out, k);
            }
            for &s in s.coefficients().scattering() {
                put_float(&mut out, s);
            }
            match &s.source {
                SlotSource::Csv(raw) => put_blob(&mut out, raw, mix::MAX_CSV_BYTES)?,
                SlotSource::VirtualSnapshotV1 { .. } => put_blob(&mut out, &[], mix::MAX_CSV_BYTES)?,
            }
        }
        // Explicit role order, original bytes (not the sampled table alone).
        put_blob(&mut out, &self.light_bytes, CIE_MAX_BYTES)?;
        put_blob(&mut out, &self.observer_bytes, CIE_MAX_BYTES)?;
        if out.len() > MAX_PALETTE_BYTES - 32 {
            return Err(Error::Size);
        }
        Ok(out)
    }
    /// Recover one complete canonical immutable palette or no authority at
    /// all. In particular, wrong/missing source metadata must not be
    /// interpreted as an old default palette or regenerated with new data.
    pub fn decode(wire: &[u8]) -> Result<Self, Error> {
        if wire.len() > MAX_PALETTE_BYTES || wire.len() < MAGIC.len() + 32 {
            return Err(Error::Size);
        }
        let (body, seal) = wire.split_at_checked(wire.len() - 32).ok_or(Error::Wire)?;
        if digest(body).0.as_slice() != seal {
            return Err(Error::Integrity);
        }
        let mut r = Reader { bytes: body };
        if r.array::<8>()? != *MAGIC {
            return Err(Error::Wire);
        }
        let units = match r.byte()? {
            0 => Units::PerMillimeter,
            1 => Units::VirtualInverseLength,
            _ => return Err(Error::Wire),
        };
        let origin = match r.byte()? {
            0 => Origin::DeclaredMeasured,
            1 => Origin::Model,
            _ => return Err(Error::Wire),
        };
        if r.array::<2>()? != [0, 0] {
            return Err(Error::Wire);
        }
        let depth_scale = r.float()?;
        let medium = r.text()?;
        let method = r.text()?;
        let p = Protocol::new(units, origin, medium, method).map_err(|_| Error::Protocol)?;
        let mut slots = Vec::with_capacity(SLOT_COUNT);
        for ordinal in 0..SLOT_COUNT {
            if r.byte()? != ordinal as u8 {
                return Err(Error::Wire);
            }
            let source = r.byte()?;
            let aux = r.byte()?;
            if r.byte()? != 0 {
                return Err(Error::Wire);
            }
            let name = r.text()?;
            let mut k = [0.; mix::N];
            let mut s = [0.; mix::N];
            for v in &mut k {
                *v = r.float()?;
            }
            for v in &mut s {
                *v = r.float()?;
            }
            let stored = Coefficients::new(k, s).map_err(|_| Error::Source)?;
            let raw = r.blob(mix::MAX_CSV_BYTES)?;
            let slot = match (source, aux) {
                (SOURCE_CSV, 255) => {
                    let slot = Slot::csv(name, p.clone(), raw)?;
                    if slot.coefficients() != &stored {
                        return Err(Error::Source);
                    }
                    slot
                }
                (SOURCE_VIRTUAL, 0..=3) if raw.is_empty() => Slot::stored_virtual(aux, name, p.clone(), stored)?,
                _ => return Err(Error::Wire),
            };
            slots.push(slot);
        }
        let slots: [Slot; SLOT_COUNT] = slots.try_into().map_err(|_| Error::Wire)?;
        let l = r.blob(CIE_MAX_BYTES)?;
        let o = r.blob(CIE_MAX_BYTES)?;
        if !r.bytes.is_empty() {
            return Err(Error::Wire);
        }
        let p = Self::new(slots, depth_scale, l, o)?;
        if p.wire() != wire {
            return Err(Error::NonCanonical);
        }
        Ok(p)
    }
}

fn put_float(out: &mut Vec<u8>, f: f64) {
    // One representation of signed zero in canonical numerical arrays.
    out.extend_from_slice(&(if f == 0. { 0.0 } else { f }).to_le_bytes());
}
fn put_text(out: &mut Vec<u8>, s: &str) -> Result<(), Error> {
    if s.len() > 512 {
        return Err(Error::Size);
    }
    out.extend_from_slice(&u16::try_from(s.len()).map_err(|_| Error::Size)?.to_le_bytes());
    out.extend_from_slice(s.as_bytes());
    Ok(())
}
fn put_blob(out: &mut Vec<u8>, b: &[u8], limit: usize) -> Result<(), Error> {
    if b.len() > limit {
        return Err(Error::Size);
    }
    out.extend_from_slice(&u32::try_from(b.len()).map_err(|_| Error::Size)?.to_le_bytes());
    out.extend_from_slice(b);
    Ok(())
}
struct Reader<'a> {
    bytes: &'a [u8],
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let (part, rest) = self.bytes.split_at_checked(n).ok_or(Error::Wire)?;
        self.bytes = rest;
        Ok(part)
    }
    fn array<const COUNT: usize>(&mut self) -> Result<[u8; COUNT], Error> {
        self.take(COUNT)?.try_into().map_err(|_| Error::Wire)
    }
    fn byte(&mut self) -> Result<u8, Error> {
        let [b] = self.array::<1>()?;
        Ok(b)
    }
    fn float(&mut self) -> Result<f64, Error> {
        let f = f64::from_le_bytes(self.array()?);
        if !f.is_finite() || f == 0. && f.is_sign_negative() {
            return Err(Error::NonCanonical);
        }
        Ok(f)
    }
    fn text(&mut self) -> Result<&'a str, Error> {
        let n = u16::from_le_bytes(self.array()?) as usize;
        if n == 0 || n > 512 {
            return Err(Error::Size);
        }
        std::str::from_utf8(self.take(n)?).map_err(|_| Error::Wire)
    }
    fn blob(&mut self, limit: usize) -> Result<&'a [u8], Error> {
        let n = u32::from_le_bytes(self.array()?) as usize;
        if n > limit {
            return Err(Error::Size);
        }
        self.take(n)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Projected {
    /// Actual total material depth in the PALETTE's declared model units.
    pub thickness: f64,
    /// Unmodified colorimetric model of the full isolated black-backed
    /// diffuse film reflection, with preclip and gamut status.
    pub reflected: DisplayReference,
    /// Actual same D65 / observer integrated transmitted spectrum.
    pub transmitted: RelativeResponse,
    /// Scalar RGBA coverage proxy, from 1−relative transmitted Y and
    /// enough premultiplied range for positive reflected channel values.
    pub opacity: f64,
    /// Unclipped straight linear sRGB proxy after scalar division.
    pub straight_linear: mix::Triple,
    pub straight_in_gamut: bool,
    /// Native compositor convention: encoded sRGB then premultiplied alpha.
    pub rgba: [u8; 4],
}
impl Projected {
    pub fn clipped(self) -> bool {
        !self.reflected.in_gamut || !self.straight_in_gamut
    }
}

fn checked_stock(stock: [u32; CHANNELS]) -> Result<[u16; CHANNELS], Error> {
    let total: u64 = stock.iter().map(|&v| u64::from(v)).sum();
    if total > u64::from(CELL_VOLUME_CAP) {
        return Err(Error::Stock);
    }
    Ok(stock.map(|v| v as u16))
}
/// The accepted current raw mobile/fixed quantities give the optical
/// composition; phase is NOT a new chemistry or conversion of colors.
pub fn combined_stock(mobile: [u32; CHANNELS], fixed: [u32; CHANNELS]) -> Result<[u32; CHANNELS], Error> {
    let mut out = [0; CHANNELS];
    for ((v, m), f) in out.iter_mut().zip(mobile).zip(fixed) {
        *v = m.checked_add(f).ok_or(Error::Stock)?;
    }
    checked_stock(out)?;
    Ok(out)
}
fn byte(v: f64) -> u8 {
    (v.clamp(0., 1.) * 255.).round() as u8
}
fn encode(c: f64) -> f64 {
    let c = c.clamp(0., 1.);
    if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1. / 2.4) - 0.055 }
}
fn intrinsic_film_key(p: &Palette, key: [u16; CHANNELS]) -> Result<mix::FilmResult, Error> {
    let total: u32 = key.into_iter().map(u32::from).sum();
    let thickness = f64::from(total) / VOLUME_QUANTA_PER_DEPTH * p.depth_scale;
    let mut k = [0.; mix::N];
    let mut s = [0.; mix::N];
    if total > 0 {
        // Four exact slot receipts, last channel transparent binder. Sum
        // separately for absorption and scattering; no RGB/range binning.
        // K_eff*d and S_eff*d scale with actual pigment quanta. Additional
        // ideal transparent binder has no intrinsic absorption/scattering.
        for (slot, amount) in p.slots.iter().zip(key) {
            let f = f64::from(amount) / f64::from(total);
            let c = slot.coefficients();
            for (((k, s), &ak), &as_) in k.iter_mut().zip(&mut s).zip(c.absorption()).zip(c.scattering()) {
                *k += f * ak;
                *s += f * as_;
            }
        }
    }
    for v in k.iter_mut().chain(&mut s) {
        if !v.is_finite() || *v < 0. || *v > mix::MAX_COEFFICIENT * (1. + 1e-11) {
            return Err(Error::Optical);
        }
        *v = (*v).min(mix::MAX_COEFFICIENT);
    }
    let c = Coefficients::new(k, s).map_err(|_| Error::Optical)?;
    // A black backing isolates intrinsic diffuse reflection; transmission
    // retained separately. A physical colored backing cannot be simulated
    // by generic alpha blend on arbitrary underlying RGB pixels.
    mix::film(&c, thickness, &[0.; mix::N]).map_err(|_| Error::Optical)
}
/// Detached model uses exactly the same intrinsic finite slab and
/// conserved-stock/depth semantics as native diffuse projection.
pub(crate) fn intrinsic_film(p: &Palette, stock: [u32; CHANNELS]) -> Result<mix::FilmResult, Error> {
    intrinsic_film_key(p, checked_stock(stock)?)
}

fn solve(p: &Palette, key: [u16; CHANNELS]) -> Result<Projected, Error> {
    let film = intrinsic_film_key(p, key)?;
    let thickness = film.thickness;
    let (reflect, transmitted) = p.weights.integrate_pair(&film)?;
    let reflected = mix::d65_display_reference(reflect).map_err(|_| Error::Optical)?;
    let raw = reflected.linear_srgb;
    let positive = raw.into_iter().fold(0., f64::max);
    let opacity = (1. - transmitted.object[1] / 100.).max(positive).clamp(0., 1.);
    let straight = if opacity > 0. { raw.map(|x| x / opacity) } else { [0.; 3] };
    if !straight.into_iter().all(f64::is_finite) {
        return Err(Error::Optical);
    }
    let straight_in_gamut = straight.into_iter().all(|v| (-1e-8..=1. + 1e-8).contains(&v));
    let [r, g, b] = straight.map(|v| byte(encode(v) * opacity));
    Ok(Projected {
        thickness,
        reflected,
        transmitted,
        opacity,
        straight_linear: straight,
        straight_in_gamut,
        rgba: [r, g, b, byte(opacity)],
    })
}

#[derive(Clone, Copy)]
struct CacheEntry {
    key: [u16; CHANNELS],
    value: Projected,
}
type Key = [u16; CHANNELS];
fn hash_slot(key: Key) -> usize {
    let h = key.into_iter().fold(0xcbf29ce484222325_u64, |h, v| (h ^ u64::from(v)).wrapping_mul(0x100000001b3));
    (h as usize) & (CACHE_LEN - 1)
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    pub output_pixels: u32,
    /// Unique exact quantities/depth in the requested region.
    pub unique_spectra: u32,
    /// Unique keys already held in the persistent palette cache at entry.
    pub cache_hits: u32,
    /// Exact keys already solved/retained by this same multi-tile operation.
    pub operation_hits: u32,
    /// Missing unique keys solved exactly, once each.
    pub evaluations: u32,
    /// Pixels sharing an earlier region-local solution (not cache hits).
    pub repeated_pixels: u32,
    pub clipped_pixels: u32,
}
/// Explicit ephemeral memo for one actual multi-tile projection. Its
/// identity is inseparable from the existing immutable authenticated palette.
/// The source stock itself remains owned by the actual renderer caller.
pub(crate) struct ProjectionOperation {
    palette: Arc<Palette>,
    values: HashMap<Key, Projected>,
    evaluations: u32,
    persistent_hits: u32,
    operation_hits: u32,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct OperationWork {
    pub unique_spectra: usize,
    pub evaluations: u32,
    pub persistent_hits: u32,
    pub operation_hits: u32,
}

impl ProjectionOperation {
    #[cfg(test)]
    pub(crate) fn work(&self) -> OperationWork {
        OperationWork {
            unique_spectra: self.values.len(),
            evaluations: self.evaluations,
            persistent_hits: self.persistent_hits,
            operation_hits: self.operation_hits,
        }
    }
}

pub struct Projector {
    palette: Arc<Palette>,
    cache: Vec<Option<CacheEntry>>,
}
impl Projector {
    /// Cache and actual CIE receipt are bound to one immutable palette for
    /// its lifetime. No replace-palette method. Cache collisions affect
    /// evaluation count only; exact amount-key comparison decides reuse.
    pub fn new(p: Arc<Palette>) -> Self {
        Self { palette: p, cache: vec![None; CACHE_LEN] }
    }
    pub fn palette(&self) -> &Palette {
        &self.palette
    }
    /// Local memo never changes the renderer's palette or durable data; it
    /// lives only for this full setting or time operation.
    pub(crate) fn operation(&self) -> ProjectionOperation {
        ProjectionOperation {
            palette: self.palette.clone(),
            values: HashMap::new(),
            evaluations: 0,
            persistent_hits: 0,
            operation_hits: 0,
        }
    }
    fn cached(&self, key: Key) -> Option<Projected> {
        self.cache.get(hash_slot(key))?.as_ref().filter(|entry| entry.key == key).map(|e| e.value)
    }
    fn retain(&mut self, key: Key, value: Projected) {
        if let Some(entry) = self.cache.get_mut(hash_slot(key)) {
            *entry = Some(CacheEntry { key, value });
        }
    }
    pub fn project(&mut self, stock: [u32; CHANNELS]) -> Result<Projected, Error> {
        let key = checked_stock(stock)?;
        if let Some(p) = self.cached(key) {
            return Ok(p);
        }
        let p = solve(&self.palette, key)?;
        self.retain(key, p);
        Ok(p)
    }
    /// A candidate diffuse field for the real changed ROI. Preflight
    /// every actual cell/quantity and exact unique spectrum count FIRST.
    /// No absent cell is filled and no oversized region gets a cheaper
    /// algorithm. Snap all persistent cache hits before new evaluations;
    /// region-local exact lookup prevents direct-map collisions from
    /// repeating expensive solves. Nothing is published until all succeed.
    pub fn region(
        &mut self,
        id: PaletteId,
        size: [usize; 2],
        rect: Rect,
        stock: impl FnMut(usize, usize) -> Option<[u32; CHANNELS]>,
    ) -> Result<Region, Error> {
        if rect.w > MAX_REGION_SIDE || rect.h > MAX_REGION_SIDE {
            return Err(Error::Extent);
        }
        self.region_with(id, size, rect, stock, |_, _, p| Ok(DisplayPixel { rgba: p.rgba, clipped: false }))
    }
    /// Reuse the exact full-band projection for a separate explicitly
    /// identified native artistic relief/light overlay. That transformation
    /// must report any additional clipping and emit valid premultiplied
    /// bytes; it never receives or changes pigment custody. Base spectral
    /// gamut flags remain counted even if the display overlay clips again.
    pub fn region_with(
        &mut self,
        id: PaletteId,
        size: [usize; 2],
        rect: Rect,
        stock: impl FnMut(usize, usize) -> Option<[u32; CHANNELS]>,
        display: impl FnMut(usize, usize, Projected) -> Result<DisplayPixel, Error>,
    ) -> Result<Region, Error> {
        self.region_inner(id, size, rect, stock, display, None)
    }

    pub(crate) fn region_in_operation(
        &mut self,
        id: PaletteId,
        size: [usize; 2],
        rect: Rect,
        stock: impl FnMut(usize, usize) -> Option<[u32; CHANNELS]>,
        display: impl FnMut(usize, usize, Projected) -> Result<DisplayPixel, Error>,
        memo: &mut ProjectionOperation,
    ) -> Result<Region, Error> {
        self.region_inner(id, size, rect, stock, display, Some(memo))
    }

    fn region_inner(
        &mut self,
        id: PaletteId,
        size: [usize; 2],
        rect: Rect,
        mut stock: impl FnMut(usize, usize) -> Option<[u32; CHANNELS]>,
        mut display: impl FnMut(usize, usize, Projected) -> Result<DisplayPixel, Error>,
        memo: Option<&mut ProjectionOperation>,
    ) -> Result<Region, Error> {
        self.palette.require(id)?;
        if memo.as_ref().is_some_and(|m| !Arc::ptr_eq(&m.palette, &self.palette)) {
            return Err(Error::WrongPalette);
        }
        let [w, h] = size;
        if w == 0
            || h == 0
            || w > MAX_CANVAS_SIDE
            || h > MAX_CANVAS_SIDE
            || rect.w == 0
            || rect.h == 0
            || rect.w > MAX_DISPLAY_REGION_SIDE
            || rect.h > MAX_DISPLAY_REGION_SIDE
            || rect.x.checked_add(rect.w).is_none_or(|n| n > w)
            || rect.y.checked_add(rect.h).is_none_or(|n| n > h)
        {
            return Err(Error::Extent);
        }
        let count = rect.w * rect.h;
        let cap = count.min(MAX_UNIQUE_SPECTRA);
        let mut numbers = Vec::with_capacity(count);
        let mut keys = Vec::<Key>::with_capacity(cap);
        let mut index = HashMap::<Key, usize>::with_capacity(cap);
        // No solve or cache mutation in this preflight. Region row-major
        // order determines stable first occurrence, never HashMap iteration.
        for y in rect.y..rect.y + rect.h {
            for x in rect.x..rect.x + rect.w {
                let key = checked_stock(stock(x, y).ok_or(Error::MissingCell)?)?;
                let ix = if let Some(&i) = index.get(&key) {
                    i
                } else {
                    if keys.len() >= MAX_UNIQUE_SPECTRA {
                        return Err(Error::WorkBudget);
                    }
                    let i = keys.len();
                    keys.push(key);
                    index.insert(key, i);
                    i
                };
                numbers.push(ix);
            }
        }
        drop(index);
        // Bound the actual union across all successfully staged tiles in
        // addition to the complete owner preflight before its first tile.
        if let Some(m) = memo.as_ref() {
            let fresh = keys.iter().filter(|k| !m.values.contains_key(*k)).count();
            if m.values.len().checked_add(fresh).is_none_or(|n| n > MAX_UNIQUE_SPECTRA) {
                return Err(Error::WorkBudget);
            }
        }
        let mut work = Work {
            output_pixels: count as u32,
            unique_spectra: keys.len() as u32,
            repeated_pixels: (count - keys.len()) as u32,
            ..Work::default()
        };
        // Snapshot every hit before solving anything. Within the operation
        // exact-key reuse precedes the unchanged persistent direct-map cache.
        let mut results = Vec::with_capacity(keys.len());
        for &key in &keys {
            if let Some(value) = memo.as_ref().and_then(|m| m.values.get(&key)).copied() {
                work.operation_hits += 1;
                results.push(Some(value));
            } else if let Some(value) = self.cached(key) {
                work.cache_hits += 1;
                results.push(Some(value));
            } else {
                results.push(None);
            }
        }
        for (&key, result) in keys.iter().zip(&mut results) {
            if result.is_none() {
                *result = Some(solve(&self.palette, key)?);
                work.evaluations += 1;
            }
        }
        let results = results.into_iter().collect::<Option<Vec<_>>>().ok_or(Error::Optical)?;
        let mut rgba = Vec::with_capacity(count * 4);
        for (i, ix) in numbers.into_iter().enumerate() {
            let pixel = *results.get(ix).ok_or(Error::Optical)?;
            let mapped = display(rect.x + i % rect.w, rect.y + i / rect.w, pixel)?;
            let [r, g, b, a] = mapped.rgba;
            if [r, g, b].into_iter().any(|v| v > a) {
                return Err(Error::Optical);
            }
            if pixel.clipped() || mapped.clipped {
                work.clipped_pixels += 1;
            }
            rgba.extend_from_slice(&mapped.rgba);
        }
        // Commit cache only after complete optical success, never retain
        // source quantities on an unsuccessful owner/render transaction.
        if let Some(m) = memo {
            // Only after a complete valid tile, no partial failed tile
            // updates the operation or its metrics.
            for (&key, &value) in keys.iter().zip(&results) {
                m.values.insert(key, value);
            }
            m.evaluations += work.evaluations;
            m.persistent_hits += work.cache_hits;
            m.operation_hits += work.operation_hits;
        }
        for (key, value) in keys.into_iter().zip(results) {
            self.retain(key, value);
        }
        Ok(Region { palette: id, rect, rgba, work })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayPixel {
    pub rgba: [u8; 4],
    pub clipped: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Region {
    pub palette: PaletteId,
    pub rect: Rect,
    pub rgba: Vec<u8>,
    pub work: Work,
}

#[cfg(test)]
mod tests {
    use super::*;
    fn protocol() -> Protocol {
        Protocol::new(
            Units::VirtualInverseLength,
            Origin::Model,
            "Explicit virtual model state",
            "Equal model volume basis",
        )
        .unwrap()
    }
    fn custom(p: Protocol, name: &str, altered: bool) -> Slot {
        let mut csv = String::from("wavelength_nm,k_virtual,s_virtual\n");
        for nm in mix::wavelengths() {
            let k = if altered && (475..=530).contains(&nm) { 3.0 } else { 0.5 };
            csv.push_str(&format!("{nm},{k:.8},1.00000000\n"));
        }
        Slot::csv(name, p, csv.as_bytes()).unwrap()
    }
    fn ordinary(p: &Protocol) -> [Slot; 4] {
        [
            custom(p.clone(), "Virtual original coefficient A", false),
            custom(p.clone(), "Virtual original coefficient B", true),
            Slot::virtual_snapshot(2, p.clone()).unwrap(),
            Slot::virtual_snapshot(3, p.clone()).unwrap(),
        ]
    }
    fn fake_light() -> Vec<u8> {
        let mut s = String::from("wavelength_nm,relative_spd\n");
        for nm in mix::wavelengths() {
            s.push_str(&format!("{nm},1\n"));
        }
        s.into_bytes()
    }
    fn fake_observer() -> Vec<u8> {
        let mut s = String::from("wavelength_nm,x_bar,y_bar,z_bar\n");
        for nm in mix::wavelengths() {
            s.push_str(&format!("{nm},1,1,1\n"));
        }
        s.into_bytes()
    }
    fn originals() -> (Vec<u8>, Vec<u8>) {
        let read = |key: &str| std::fs::read(std::env::var_os(key).expect("original local CIE fixture path")).unwrap();
        (read("PROCRAFT_PIGMENT_D65_CSV"), read("PROCRAFT_PIGMENT_CMF_CSV"))
    }
    fn palette() -> Arc<Palette> {
        let (l, o) = originals();
        Arc::new(Palette::new(ordinary(&protocol()), 1., &l, &o).unwrap())
    }
    fn near(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a:.16} versus {b:.16}");
    }

    #[test]
    fn spectral_palette_no_opaque_rgb_or_fake_cie_source_and_protocol_refusal() {
        let p = protocol();
        assert!(Slot::csv("RGB is not a source", p.clone(), b"r,g,b\n1,2,3\n").is_err());
        assert!(Slot::virtual_snapshot(4, p.clone()).is_err());
        assert!(Palette::new(ordinary(&p), 1., &fake_light(), &fake_observer()).is_err());
        assert_eq!(Palette::new(ordinary(&p), f64::NAN, &[], &[]).unwrap_err(), Error::Scale);
        let [a, b, c, _] = ordinary(&p);
        let different = Protocol::new(
            Units::VirtualInverseLength,
            Origin::Model,
            "Different actual medium",
            "Equal model volume basis",
        )
        .unwrap();
        let d = custom(different, "Foreign protocol", false);
        assert_eq!(Palette::new([a, b, c, d], 1., &[], &[]).unwrap_err(), Error::Protocol);
        assert!(Palette::decode(b"PCSTORE2").is_err());
        assert_eq!(checked_stock([65535, 1, 0, 0, 0]), Err(Error::Stock));
        assert_eq!(combined_stock([u32::MAX, 0, 0, 0, 0], [1, 0, 0, 0, 0]), Err(Error::Stock));
    }

    #[test]
    #[ignore = "requires original public local CIE D65 and 1931 2° files (documented env paths)"]
    fn spectral_palette_actual_original_receipts_canonical_wire_and_source_tamper() {
        let (l, o) = originals();
        let p = Palette::new(ordinary(&protocol()), 1., &l, &o).unwrap();
        let decoded = Palette::decode(p.wire()).unwrap();
        assert_eq!(p.id(), decoded.id());
        assert_eq!(p.wire(), decoded.wire());
        assert_eq!(p.slots(), decoded.slots());
        assert_eq!(decoded.original_d65(), l);
        assert_eq!(decoded.original_1931(), o);
        assert_eq!(decoded.light().receipt().official(), Some(Official::D65));
        assert_eq!(decoded.observer().verified_cie(), Some(Official::Cie1931));
        assert!(p.wire().len() < MAX_PALETTE_BYTES);
        let alt = Palette::new(ordinary(&protocol()), 0.5, &l, &o).unwrap();
        assert_ne!(p.id(), alt.id());
        assert_eq!(p.require(alt.id()), Err(Error::WrongPalette));
        assert!(p.require(p.id()).is_ok());
        let mut corrupted = p.wire().to_vec();
        corrupted[21] ^= 1;
        assert_eq!(Palette::decode(&corrupted).unwrap_err(), Error::Integrity);
        let mut extra = p.wire().to_vec();
        extra.push(0);
        assert!(Palette::decode(&extra).is_err());
        // Re-sign an internally inconsistent coefficient source. Digest
        // passes but actual parser and canonical coefficient association do not.
        let mut tamper = p.wire().to_vec();
        let find = b"wavelength_nm,k_virtual,s_virtual\n380,0.50000000,1.00000000";
        let at = tamper.windows(find.len()).position(|w| w == find).unwrap();
        let row = b"wavelength_nm,k_virtual,s_virtual\n380,0.";
        tamper[at + row.len()] = b'6';
        let end = tamper.len() - 32;
        let seal = digest(&tamper[..end]).0;
        tamper[end..].copy_from_slice(&seal);
        assert_eq!(Palette::decode(&tamper).unwrap_err(), Error::Source);
        // The new body cannot be interpreted as an old default kind3 palette.
        let a = Palette::authored_four(&l, &o).unwrap();
        assert_ne!(p.id(), a.id());
        assert!(a.slots().iter().all(|s| matches!(s.source(), SlotSource::VirtualSnapshotV1 { .. })));
        assert_eq!(Palette::decode(a.wire()).unwrap().wire(), a.wire());
    }

    #[test]
    #[ignore = "requires original local CIE files"]
    fn spectral_palette_actual_81_band_discriminator_precomputed_weights_and_premultiplied_field() {
        let p = palette();
        let a = p.slots().first().unwrap().coefficients();
        let b = p.slots().get(1).unwrap().coefficients();
        for nm in [460, 550, 610] {
            let i = (nm - 380) / 5;
            assert_eq!(a.absorption()[i], b.absorption()[i]);
            assert_eq!(a.scattering()[i], b.scattering()[i]);
        }
        // Exactly the same three representative bands, differing real
        // spectral interval. New projection must separate the two.
        let mut render = Projector::new(p.clone());
        let ar = render.project([8192, 0, 0, 0, 0]).unwrap();
        let br = render.project([0, 8192, 0, 0, 0]).unwrap();
        assert_ne!(ar.rgba, br.rgba, "full spectral projection cannot alias the old three-band comparison");
        assert!((ar.reflected.sampled.object[1] - br.reflected.sampled.object[1]).abs() > 1.);
        for (projected, c) in [(ar, a), (br, b)] {
            let f = mix::film(c, 1., &[0.; mix::N]).unwrap();
            let reflect = mix::relative_response(&f.reflectance, p.light().values(), p.observer().values()).unwrap();
            let transmission = f.bands.map(|b| b.transmittance);
            let transmitted = mix::relative_response(&transmission, p.light().values(), p.observer().values()).unwrap();
            for (pa, e) in projected.reflected.sampled.object.into_iter().zip(reflect.object) {
                near(pa, e, 1e-12);
            }
            for (pa, e) in projected.transmitted.object.into_iter().zip(transmitted.object) {
                near(pa, e, 1e-12);
            }
            for v in projected.rgba[..3].iter() {
                assert!(*v <= projected.rgba[3]);
            }
        }
        let none = render.project([0; CHANNELS]).unwrap();
        let binder = render.project([0, 0, 0, 0, 8192]).unwrap();
        assert_eq!(none.rgba, [0; 4]);
        assert_eq!(binder.rgba, [0; 4]);
        assert_eq!(binder.thickness, 1.);
        let alone = render.project([4096, 0, 0, 0, 0]).unwrap();
        let dilute = render.project([4096, 0, 0, 0, 4096]).unwrap();
        for (v, w) in alone.reflected.sampled.object.into_iter().zip(dilute.reflected.sampled.object) {
            near(v, w, 2e-12);
        }
        assert_eq!(
            alone.rgba, dilute.rgba,
            "ideal binder changes geometry/depth, not intrinsic optical pigment amount"
        );
        assert_eq!(combined_stock([4096, 0, 0, 0, 4096], [0; 5]).unwrap(), [4096, 0, 0, 0, 4096]);
        let selected = Rect { x: 1, y: 1, w: 2, h: 2 };
        // An intervening exact key may legally replace a colliding direct-map
        // cache bucket. Re-admit this exact key immediately before measuring
        // the hit; the colored reference and strict identity stay unchanged.
        assert_eq!(render.project([8192, 0, 0, 0, 0]).unwrap(), ar);
        let r = render.region(p.id(), [4, 4], selected, |_, _| Some([8192, 0, 0, 0, 0])).unwrap();
        assert_eq!(r.work.unique_spectra, 1);
        assert_eq!(r.work.cache_hits, 1);
        assert_eq!(r.work.evaluations, 0);
        assert_eq!(r.rgba, ar.rgba.repeat(4));
        let invalid =
            render.region(p.id(), [4, 4], selected, |x, y| if (x, y) == (2, 2) { None } else { Some([0; 5]) });
        assert_eq!(invalid, Err(Error::MissingCell));
    }

    #[test]
    #[ignore = "requires original local CIE files; deliberate actual spectral work budget/rollback witness"]
    fn spectral_palette_actual_region_budget_no_partial_cache_and_palette_bound_keys() {
        let p = palette();
        let mut r = Projector::new(p.clone());
        let whole = Rect { x: 0, y: 0, w: 256, h: 256 };
        let mut calls = 0usize;
        let too_many = r.region(p.id(), [256, 256], whole, |x, y| {
            calls += 1;
            Some([(y * 256 + x + 1) as u32, 0, 0, 0, 0])
        });
        assert_eq!(too_many, Err(Error::WorkBudget));
        assert_eq!(calls, MAX_UNIQUE_SPECTRA + 1);
        assert!(r.cache.iter().all(Option::is_none), "budget refused prior to any matrix or cache publication");
        let wrong = Palette::new(ordinary(&protocol()), 0.5, p.original_d65(), p.original_1931()).unwrap();
        assert_eq!(
            r.region(wrong.id(), [1, 1], Rect { x: 0, y: 0, w: 1, h: 1 }, |_, _| panic!(
                "foreign source must not be read"
            )),
            Err(Error::WrongPalette)
        );
        let source = |x: usize, y: usize| Some([1000 + (x % 64) as u32 * 32, 500 + (y % 64) as u32 * 16, 128, 0, 512]);
        let first = r.region(p.id(), [256, 256], whole, source).unwrap();
        assert_eq!(first.work.unique_spectra, 4096);
        assert_eq!(first.work.evaluations, 4096);
        assert_eq!(first.work.cache_hits, 0);
        assert_eq!(first.work.repeated_pixels, 65536 - 4096);
        let second = r.region(p.id(), [256, 256], whole, source).unwrap();
        assert_eq!(first.rgba, second.rgba);
        assert_eq!(second.work.cache_hits + second.work.evaluations, 4096);
        assert!(second.work.cache_hits > 0);
        assert_eq!(first.work.clipped_pixels, second.work.clipped_pixels);
        // New palette, same exact stock, different optical depth. A separate
        // cache cannot reuse the prior palette's color.
        let wrong = Arc::new(wrong);
        let actual = r.project([4096, 0, 0, 0, 0]).unwrap();
        let different = Projector::new(wrong).project([4096, 0, 0, 0, 0]).unwrap();
        assert_ne!(actual.rgba, different.rgba);
    }

    #[test]
    #[ignore = "requires original local CIE files; exact cross-tile cache collision and operation ownership"]
    fn spectral_palette_actual_operation_memo_collision_and_wrong_palette() {
        let p = palette();
        let a = [1000, 0, 0, 0, 500];
        let b = [9192, 0, 0, 0, 500];
        assert_ne!(a, b);
        assert_eq!(hash_slot(checked_stock(a).unwrap()), hash_slot(checked_stock(b).unwrap()));
        let source = |x: usize, _| Some(if x.is_multiple_of(2) { a } else { b });
        let display = |_, _, p: Projected| Ok(DisplayPixel { rgba: p.rgba, clipped: false });
        let mut old = Projector::new(p.clone());
        let mut actual = Projector::new(p.clone());
        let mut memo = actual.operation();
        let mut old_solves = 0;
        let mut new_solves = 0;
        for x in [0, 256, 512, 768] {
            let r = Rect { x, y: 0, w: 256, h: 4 };
            let reference = old.region(p.id(), [1024, 4], r, source).unwrap();
            let current = actual.region_in_operation(p.id(), [1024, 4], r, source, display, &mut memo).unwrap();
            assert_eq!(current.rgba, reference.rgba);
            assert_eq!(current.work.clipped_pixels, reference.work.clipped_pixels);
            assert_ne!(current.rgba.get(..4), current.rgba.get(4..8));
            old_solves += reference.work.evaluations;
            new_solves += current.work.evaluations;
        }
        assert_eq!((old_solves, new_solves), (5, 2));
        assert_eq!(
            memo.work(),
            OperationWork { unique_spectra: 2, evaluations: 2, persistent_hits: 0, operation_hits: 6 }
        );
        let before = memo.work();
        assert_eq!(
            actual.region_in_operation(
                p.id(),
                [1, 1],
                Rect { x: 0, y: 0, w: 1, h: 1 },
                |_, _| None,
                display,
                &mut memo
            ),
            Err(Error::MissingCell)
        );
        assert_eq!(memo.work(), before);
        let different =
            Arc::new(Palette::new(ordinary(&protocol()), 0.5, p.original_d65(), p.original_1931()).unwrap());
        let mut other = Projector::new(different.clone());
        assert_eq!(
            other.region_in_operation(
                different.id(),
                [1, 1],
                Rect { x: 0, y: 0, w: 1, h: 1 },
                |_, _| panic!("foreign memo must refuse before reading stock"),
                display,
                &mut memo
            ),
            Err(Error::WrongPalette)
        );
        assert_eq!(memo.work(), before);
    }

    #[test]
    #[ignore = "requires original local CIE fixtures; timings are measured, no universal latency promise"]
    fn spectral_palette_actual_field_work_benchmark() {
        use std::time::Instant;
        let p = palette();
        let all = Rect { x: 0, y: 0, w: 256, h: 256 };
        let mut r = Projector::new(p.clone());
        let source = |x: usize, y: usize| Some([1000 + (x % 64) as u32 * 32, 500 + (y % 64) as u32 * 16, 128, 0, 512]);
        let t = Instant::now();
        let mixed = r.region(p.id(), [256, 256], all, source).unwrap();
        println!("spectral mixed 256² cold: {:?} {:?}", t.elapsed(), mixed.work);
        assert_eq!(mixed.work.evaluations, 4096);
        let t = Instant::now();
        let mixed_warm = r.region(p.id(), [256, 256], all, source).unwrap();
        println!("spectral mixed 256² warm: {:?} {:?}", t.elapsed(), mixed_warm.work);
        assert_eq!(mixed.rgba, mixed_warm.rgba);
        let mut homogeneous = Projector::new(p.clone());
        let uniform = |_: usize, _: usize| Some([2200, 500, 300, 100, 700]);
        let t = Instant::now();
        let cold = homogeneous.region(p.id(), [256, 256], all, uniform).unwrap();
        println!("spectral homogeneous 256² cold: {:?} {:?}", t.elapsed(), cold.work);
        assert_eq!((cold.work.evaluations, cold.work.cache_hits, cold.work.repeated_pixels), (1, 0, 65535));
        let t = Instant::now();
        let warm = homogeneous.region(p.id(), [256, 256], all, uniform).unwrap();
        println!("spectral homogeneous 256² warm: {:?} {:?}", t.elapsed(), warm.work);
        assert_eq!((warm.work.evaluations, warm.work.cache_hits, warm.work.repeated_pixels), (0, 1, 65535));
        assert_eq!(cold.rgba, warm.rgba);
    }
}
