//! Native Wet Material projection, version 1: exact virtual custody, approximated display.
//! The four original synthetic pigment families and a neutral transparent binder
//! have no measured pigment/paint identity. Three wavelength samples stand in for
//! artistic linear-RGB bands; this is NOT spectral tristimulus integration, calibrated
//! paint, spectral transmission through arbitrary backings, or physical gloss.
//! Raw transport amounts are never modified by projection. A separate
//! explicitly bound kind4 palette uses the exact 81-band body instead;
//! legacy kind3 remains byte-for-byte on the approximation below.
use crate::oil_transport::{CELL_CAP, Cell};
use crate::paint_film_lab::Film as OpticalFilm;
use crate::spectral_palette::{self as spectral, Palette, PaletteId, Projector};
use std::sync::{Arc, OnceLock};

pub const MAX_CANVAS: usize = 1024;
pub const MAX_MUTATION: usize = 256;
pub const MATERIAL_IDS: [&str; 5] = ["warm-earth-v1", "deep-blue-v1", "lake-red-v1", "pale-light-v1", "binder-v1"];
const BINS: u32 = 32;
const DEPTH_STEP: u32 = 256; // 1/32 virtual unit (8192 volume quanta / unit)
const CACHE_SIZE: usize = 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}
impl Rect {
    fn fits(self, size: [usize; 2]) -> bool {
        self.w > 0
            && self.h > 0
            && self.x.checked_add(self.w).is_some_and(|x| x <= size[0])
            && self.y.checked_add(self.h).is_some_and(|y| y <= size[1])
    }
    fn halo(self, size: [usize; 2]) -> Self {
        let x = self.x.saturating_sub(1);
        let y = self.y.saturating_sub(1);
        Self { x, y, w: (self.x + self.w + 1).min(size[0]) - x, h: (self.y + self.h + 1).min(size[1]) - y }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Extent,
    MissingCell,
    Optical,
    Receipt,
    Spectral(spectral::Error),
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Work {
    pub output_pixels: u32,
    pub nonempty_pixels: u32,
    pub cache_hits: u32,
    pub evaluations: u32,
    // Only the full-spectrum route owns these exact counters. Legacy
    // cache_hits/evaluations preserve their old representative-band meaning.
    pub full_spectral: bool,
    pub unique_spectra: u32,
    pub repeated_pixels: u32,
    pub clipped_pixels: u32,
    pub operation_hits: u32,
}
#[derive(Debug)]
pub struct Region {
    pub rect: Rect,
    pub rgba: Vec<u8>,
    pub work: Work,
}
#[derive(Clone, Copy, Debug, Default)]
struct Body {
    r: [f64; 3],
    opacity: f64,
}
#[derive(Clone, Copy)]
struct Entry {
    key: u64,
    body: Body,
}

/// Reusable bounded cache; eviction affects work only, never the resulting
/// pixel. It holds no authority, no cell state or document identity.
pub struct Renderer {
    cache: Vec<Option<Entry>>,
    spectral: Option<Projector>,
}
impl Default for Renderer {
    fn default() -> Self {
        Self { cache: vec![None; CACHE_SIZE], spectral: None }
    }
}

/// This is a renderer source selection, not the permission to edit a layer.
/// The actual session must derive the variant from its present GPU store
/// after checking the exact active layer/canvas/generation and blank admission.
pub enum Owner<'a> {
    Fresh,
    Legacy,
    Bound(&'a [u8]),
}

type OpticalCoefficients = [[(f64, f64); 3]; 5];

fn coefficients() -> Result<&'static OpticalCoefficients, Error> {
    static COEFF: OnceLock<Option<OpticalCoefficients>> = OnceLock::new();
    COEFF
        .get_or_init(|| {
            // Native wet slot order maps explicitly to existing shared synthetic
            // spectra. 610/550/460 nm are representative bands, not CIE functions.
            let mut profiles = [[(0., 0.); 3]; 5];
            for (dst, src) in profiles.iter_mut().zip([1, 0, 3, 2]) {
                let (_, c) = crate::pigment_mixture::authored_virtual_coefficients(src)?;
                for (band, nm) in dst.iter_mut().zip([610usize, 550, 460]) {
                    let i = (nm - 380) / 5;
                    *band = (*c.absorption().get(i)?, *c.scattering().get(i)?);
                }
            }
            Some(profiles)
        })
        .as_ref()
        .ok_or(Error::Optical)
}
fn composition(cell: Cell) -> [u8; 5] {
    let mobile = cell.mobile().units();
    let fixed = cell.fixed().units();
    let volume = cell.height();
    if volume == 0 {
        return [0; 5];
    }
    let mut bins = [0; 5];
    let mut rem = [0; 5];
    let mut assigned = 0u32;
    for (((a, b), q), r) in mobile.into_iter().zip(fixed).zip(&mut bins).zip(&mut rem) {
        let n = (a + b) * BINS;
        *q = (n / volume) as u8;
        *r = n % volume;
        assigned += u32::from(*q);
    }
    // Largest remainder, ties strictly lower stable material index.
    for _ in assigned..BINS {
        let Some((i, _)) = rem.iter().enumerate().max_by_key(|(i, r)| (**r, std::cmp::Reverse(*i))) else {
            break;
        };
        if let (Some(q), Some(r)) = (bins.get_mut(i), rem.get_mut(i)) {
            *q += 1;
            *r = 0;
        }
    }
    bins
}
fn solve(mix: [u8; 5], depth: u32) -> Result<Body, Error> {
    // depth zero is exactly transparent even pigment-rich.
    if depth == 0 {
        return Ok(Body::default());
    }
    let mut k = [0.; 3];
    let mut s = [0.; 3];
    for (q, profile) in mix.into_iter().zip(coefficients()?) {
        let f = f64::from(q) / f64::from(BINS);
        for ((k, s), (pk, ps)) in k.iter_mut().zip(&mut s).zip(profile) {
            *k += f * pk;
            *s += f * ps;
        }
    }
    let film = OpticalFilm { absorption: k, scattering: s, thickness: f64::from(depth) / 32., coverage: 1. };
    let bands = film.bands().map_err(|_| Error::Optical)?;
    let r = bands.map(|b| b.reflectance);
    // The real display compositor accepts one alpha. Collapse three different
    // transmissions to a scalar approximation, not colored-light transport.
    let transmission = bands.iter().map(|b| b.transmittance).sum::<f64>() / 3.;
    let opacity = (1. - transmission).max(r.into_iter().fold(0., f64::max)).clamp(0., 1.);
    Ok(Body { r, opacity })
}
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
fn normalize(v: [f64; 3]) -> [f64; 3] {
    let length = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    v.map(|x| x / length)
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}
fn encoded(v: f64) -> f64 {
    let v = v.clamp(0., 1.);
    if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1. / 2.4) - 0.055 }
}
fn byte(v: f64) -> u8 {
    (v.clamp(0., 1.) * 255.).round() as u8
}

/// Explicitly artistic display illumination only. Same height-normal and
/// phase-dependent sheen convention as the old renderer, now applied to the
/// unquantized full-band reflected light rather than its three-band body.
/// The base colorimetric gamut flags remain counted by Projector. No change
/// in chemistry, K/S, raw amounts, transmission or native layer custody.
fn spectral_display(
    cell: Cell,
    near: [u32; 4],
    p: spectral::Projected,
) -> Result<spectral::DisplayPixel, spectral::Error> {
    let h = cell.height();
    if h == 0 || p.opacity <= 0. {
        // The declared ideal transparent binder has no intrinsic optical
        // pigment return. Do not turn a binder-only sample into invented paint.
        return Ok(spectral::DisplayPixel { rgba: p.rgba, clipped: false });
    }
    let [left, right, up, down] = near;
    let normal = normalize([
        -2. * (f64::from(right) - f64::from(left)) / 8192.,
        -2. * (f64::from(down) - f64::from(up)) / 8192.,
        1.,
    ]);
    let light = normalize([-0.45, -0.35, 1.]);
    let [lx, ly, lz] = light;
    let half = normalize([lx, ly, 1. + lz]);
    let shade = ((0.5 + 0.5 * dot(normal, light).max(0.)) / (0.5 + 0.5 * lz)).clamp(0.55, 1.35);
    let mobile = f64::from(cell.mobile().volume()) / f64::from(h);
    let cover = (f64::from(h) / 1024.).min(1.);
    let gloss = cover
        * ((1. - mobile) * 0.018 * dot(normal, half).max(0.).powi(40)
            + mobile * 0.14 * dot(normal, half).max(0.).powi(10));
    let alpha = (p.opacity + (1. - p.opacity) * gloss).clamp(0., 1.);
    if !alpha.is_finite() || alpha <= 0. {
        return Err(spectral::Error::Optical);
    }
    // Project in linear-light before native encoded sRGB premultiplication.
    // Any additional display clipping is reported rather than hiding it by
    // pre-clamping the source XYZ or replacing the actual spectral result.
    let straight = p.reflected.linear_srgb.map(|r| (r * shade * (1. - gloss) + gloss) / alpha);
    if !straight.into_iter().all(f64::is_finite) {
        return Err(spectral::Error::Optical);
    }
    let clipped = straight.into_iter().any(|v| !(-1e-8..=1. + 1e-8).contains(&v));
    let [r, g, b] = straight.map(|v| byte(encoded(v) * alpha));
    Ok(spectral::DisplayPixel { rgba: [r, g, b, byte(alpha)], clipped })
}

impl Renderer {
    /// The new owner's cache is inseparable from this immutable palette.
    /// Never use the old representative-band table on this route.
    pub fn for_palette(p: Arc<Palette>) -> Self {
        Self { cache: Vec::new(), spectral: Some(Projector::new(p)) }
    }
    pub fn palette_id(&self) -> Option<PaletteId> {
        self.spectral.as_ref().map(|p| p.palette().id())
    }
    pub fn matches_palette(&self, p: &Palette) -> bool {
        self.spectral.as_ref().is_some_and(|r| r.palette().id() == p.id() && r.palette().wire() == p.wire())
    }
    fn matches_wire(&self, wire: &[u8]) -> bool {
        self.spectral.as_ref().is_some_and(|r| r.palette().wire() == wire)
    }
    /// Reusing an exact matching cache is a performance choice, nothing
    /// more. Switching to a genuinely different admitted native source
    /// replaces the ephemeral cache; it cannot alter a persistent owner.
    fn select(cache: &mut Option<Self>, p: Option<Arc<Palette>>) -> &mut Self {
        let matches = cache.as_ref().is_some_and(|r| match &p {
            Some(p) => r.matches_palette(p),
            None => r.spectral.is_none(),
        });
        if !matches {
            *cache = None;
        }
        cache.get_or_insert_with(|| match p {
            Some(p) => Self::for_palette(p),
            None => Self::default(),
        })
    }
    /// Kind3 is never upgraded by request. A current kind4 is interpreted
    /// solely through its actual persisted exact palette bytes; an explicit
    /// caller-supplied current palette must match those bytes. A truly fresh
    /// ordinary layer may use a deliberately chosen prepared palette.
    /// Neither malformed bound metadata nor a foreign selection falls back.
    pub fn select_owner<'a>(
        cache: &'a mut Option<Self>,
        owner: Owner<'_>,
        requested: Option<Arc<Palette>>,
    ) -> Result<&'a mut Self, Error> {
        match owner {
            Owner::Fresh => Ok(Self::select(cache, requested)),
            Owner::Legacy => {
                if requested.is_some() {
                    return Err(Error::Spectral(spectral::Error::WrongPalette));
                }
                Ok(Self::select(cache, None))
            }
            Owner::Bound(wire) => {
                if let Some(p) = requested {
                    if p.wire() != wire {
                        return Err(Error::Spectral(spectral::Error::WrongPalette));
                    }
                    return Ok(Self::select(cache, Some(p)));
                }
                if cache.as_ref().is_some_and(|r| r.matches_wire(wire)) {
                    return cache.as_mut().ok_or(Error::Receipt);
                }
                let actual = Arc::new(Palette::decode(wire).map_err(Error::Spectral)?);
                Ok(Self::select(cache, Some(actual)))
            }
        }
    }
    fn cached(&mut self, mix: [u8; 5], depth: u32, work: &mut Work) -> Result<Body, Error> {
        if depth == 0 {
            return Ok(Body::default());
        }
        let key = mix.into_iter().fold(u64::from(depth), |key, q| (key << 6) | u64::from(q));
        // Stable integer avalanche; key equality always checked before reuse.
        let slot = ((key.wrapping_mul(0x9e3779b97f4a7c15) >> 32) as usize) & (CACHE_SIZE - 1);
        let entry = self.cache.get_mut(slot).ok_or(Error::Optical)?;
        if let Some(e) = entry.as_ref().filter(|e| e.key == key) {
            work.cache_hits += 1;
            return Ok(e.body);
        }
        let body = solve(mix, depth)?;
        work.evaluations += 1;
        *entry = Some(Entry { key, body });
        Ok(body)
    }
    fn pixel(&mut self, cell: Cell, near: [u32; 4], work: &mut Work) -> Result<[u8; 4], Error> {
        let h = cell.height();
        if h == 0 {
            return Ok([0; 4]);
        }
        if h > CELL_CAP {
            return Err(Error::Receipt);
        }
        work.nonempty_pixels += 1;
        let mix = composition(cell);
        let depth = h / DEPTH_STEP;
        let t = f64::from(h % DEPTH_STEP) / f64::from(DEPTH_STEP);
        let a = self.cached(mix, depth, work)?;
        let b = if t == 0. { a } else { self.cached(mix, depth + 1, work)? };
        let body = Body {
            r: std::array::from_fn(|i| a.r.get(i).zip(b.r.get(i)).map_or(0., |(a, b)| lerp(*a, *b, t))),
            opacity: lerp(a.opacity, b.opacity, t),
        };
        let [left, right, up, down] = near;
        let normal = normalize([
            -2. * (f64::from(right) - f64::from(left)) / 8192.,
            -2. * (f64::from(down) - f64::from(up)) / 8192.,
            1.,
        ]);
        let light = normalize([-0.45, -0.35, 1.]);
        let half = normalize([
            light.first().copied().unwrap_or(0.),
            light.get(1).copied().unwrap_or(0.),
            1. + light.last().copied().unwrap_or(1.),
        ]);
        let shade = ((0.5 + 0.5 * dot(normal, light).max(0.)) / (0.5 + 0.5 * light.last().copied().unwrap_or(1.)))
            .clamp(0.55, 1.35);
        let mobile = f64::from(cell.mobile().volume()) / f64::from(h);
        // No chemistry or external angle claim. Thickness makes a finite sheen,
        // wet mobility broadens and intensifies this fixed virtual light.
        let cover = (f64::from(h) / 1024.).min(1.);
        let gloss = cover
            * ((1. - mobile) * 0.018 * dot(normal, half).max(0.).powi(40)
                + mobile * 0.14 * dot(normal, half).max(0.).powi(10));
        let alpha = (body.opacity + (1. - body.opacity) * gloss).clamp(0., 1.);
        if alpha <= 0. {
            return Ok([0; 4]);
        }
        // Convert straight linear artistic color to encoded sRGB before
        // premultiplication, matching the actual native Rgba8Unorm layer owner.
        let [r, g, b] = body.r.map(|r| {
            let reflected = (r * shade).min(body.opacity) * (1. - gloss) + gloss;
            byte(encoded(reflected / alpha) * alpha)
        });
        Ok([r, g, b, byte(alpha)])
    }
    /// Render the precise changed box plus one output-lighting halo. The caller
    /// supplies actual complete post-transaction cells including the additional
    /// one-cell read halo. No missing unloaded/omitted cell becomes empty.
    /// Domain edges clamp to the actual edge, never to the ROI edge.
    pub fn region(
        &mut self,
        size: [usize; 2],
        changed: Rect,
        cell: impl FnMut(usize, usize) -> Option<Cell>,
    ) -> Result<Region, Error> {
        self.region_inner(size, changed, cell, None)
    }

    pub(crate) fn projection_operation(&self) -> Option<spectral::ProjectionOperation> {
        self.spectral.as_ref().map(Projector::operation)
    }

    /// Use one shared exact solution memo for all tiles of an explicit
    /// owner operation. Legacy 3-band rendering is unchanged (None).
    pub(crate) fn region_in_operation(
        &mut self,
        size: [usize; 2],
        changed: Rect,
        cell: impl FnMut(usize, usize) -> Option<Cell>,
        memo: &mut Option<spectral::ProjectionOperation>,
    ) -> Result<Region, Error> {
        if self.spectral.is_some() != memo.is_some() {
            return Err(Error::Receipt);
        }
        self.region_inner(size, changed, cell, memo.as_mut())
    }

    fn region_inner(
        &mut self,
        size: [usize; 2],
        changed: Rect,
        mut cell: impl FnMut(usize, usize) -> Option<Cell>,
        memo: Option<&mut spectral::ProjectionOperation>,
    ) -> Result<Region, Error> {
        let [w, h] = size;
        if w == 0
            || h == 0
            || w > MAX_CANVAS
            || h > MAX_CANVAS
            || changed.w > MAX_MUTATION
            || changed.h > MAX_MUTATION
            || !changed.fits(size)
        {
            return Err(Error::Extent);
        }
        let rect = changed.halo(size);
        let read = rect.halo(size);
        let mut cells = Vec::with_capacity(read.w * read.h);
        for y in read.y..read.y + read.h {
            for x in read.x..read.x + read.w {
                cells.push(cell(x, y).ok_or(Error::MissingCell)?);
            }
        }
        let at =
            |x: usize, y: usize| cells.get((y - read.y) * read.w + (x - read.x)).copied().ok_or(Error::MissingCell);
        if let Some(projector) = &mut self.spectral {
            // All output cells INCLUDING the genuine native lighting halo
            // share one exact full-band budget. No split into cheaper tiles,
            // old quantized mix, guessed absent stock, or cache substitution.
            let id = projector.palette().id();
            let spectral_rect = spectral::Rect { x: rect.x, y: rect.y, w: rect.w, h: rect.h };
            let mut nonempty = 0u32;
            let source_stock = |x: usize, y: usize| {
                let c = at(x, y).ok()?;
                spectral::combined_stock(c.mobile().units(), c.fixed().units()).ok()
            };
            let display = |x: usize, y: usize, p: spectral::Projected| {
                let source = |x, y| at(x, y).map_err(|_| spectral::Error::MissingCell);
                let center = source(x, y)?;
                let near = [
                    source(x.saturating_sub(1), y)?.height(),
                    source((x + 1).min(w - 1), y)?.height(),
                    source(x, y.saturating_sub(1))?.height(),
                    source(x, (y + 1).min(h - 1))?.height(),
                ];
                if center.height() > 0 {
                    nonempty += 1;
                }
                spectral_display(center, near, p)
            };
            let output = if let Some(memo) = memo {
                projector.region_in_operation(id, size, spectral_rect, source_stock, display, memo)
            } else {
                projector.region_with(id, size, spectral_rect, source_stock, display)
            }
            .map_err(Error::Spectral)?;
            let sw = output.work;
            return Ok(Region {
                rect,
                rgba: output.rgba,
                work: Work {
                    output_pixels: sw.output_pixels,
                    nonempty_pixels: nonempty,
                    cache_hits: sw.cache_hits,
                    evaluations: sw.evaluations,
                    full_spectral: true,
                    unique_spectra: sw.unique_spectra,
                    repeated_pixels: sw.repeated_pixels,
                    clipped_pixels: sw.clipped_pixels,
                    operation_hits: sw.operation_hits,
                },
            });
        }
        let mut rgba = Vec::with_capacity(rect.w * rect.h * 4);
        let mut work = Work::default();
        for y in rect.y..rect.y + rect.h {
            for x in rect.x..rect.x + rect.w {
                let center = at(x, y)?;
                let near = [
                    at(x.saturating_sub(1), y)?.height(),
                    at((x + 1).min(w - 1), y)?.height(),
                    at(x, y.saturating_sub(1))?.height(),
                    at(x, (y + 1).min(h - 1))?.height(),
                ];
                rgba.extend(self.pixel(center, near, &mut work)?);
                work.output_pixels += 1;
            }
        }
        Ok(Region { rect, rgba, work })
    }
}

/// Two exact native palette fixtures differing only in a real interval
/// unsampled by the old 460/550/610 representative-band approximation.
/// Actual standard files must be explicitly supplied; not bundled data.
#[cfg(test)]
pub(crate) fn spectral_fixture_pair() -> [Arc<Palette>; 2] {
    use crate::pigment_mixture::{self as mix, Origin, Protocol, Units};
    use spectral::Slot;
    let read = |key: &str| std::fs::read(std::env::var_os(key).expect("original local CIE fixture path")).unwrap();
    let light = read("PROCRAFT_PIGMENT_D65_CSV");
    let observer = read("PROCRAFT_PIGMENT_CMF_CSV");
    let protocol = Protocol::new(
        Units::VirtualInverseLength,
        Origin::Model,
        "Virtual exact native test",
        "Equal model volume basis",
    )
    .unwrap();
    [false, true].map(|altered| {
        let mut csv = String::from("wavelength_nm,k_virtual,s_virtual\n");
        for nm in mix::wavelengths() {
            let k = if altered && (475..=530).contains(&nm) { 3.0 } else { 0.5 };
            csv.push_str(&format!("{nm},{k:.8},1.00000000\n"));
        }
        let slots = [
            Slot::csv("Actual explicit virtual fixture", protocol.clone(), csv.as_bytes()).unwrap(),
            Slot::virtual_snapshot(1, protocol.clone()).unwrap(),
            Slot::virtual_snapshot(2, protocol.clone()).unwrap(),
            Slot::virtual_snapshot(3, protocol.clone()).unwrap(),
        ];
        Arc::new(Palette::new(slots, 1., &light, &observer).unwrap())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oil_transport::Stock;
    fn c(mobile: [u32; 5], fixed: [u32; 5]) -> Cell {
        Cell::new(Stock::new(mobile).unwrap(), Stock::new(fixed).unwrap()).unwrap()
    }
    fn sample(r: &Region, x: usize, y: usize) -> [u8; 4] {
        let i = ((y - r.rect.y) * r.rect.w + x - r.rect.x) * 4;
        r.rgba[i..i + 4].try_into().unwrap()
    }
    #[test]
    fn native_wet_renderer_identity_height_mobility_and_empty() {
        let empty = Cell::default();
        let warm = c([8192, 0, 0, 0, 0], [0; 5]);
        let blue = c([0, 8192, 0, 0, 0], [0; 5]);
        let lake = c([0, 0, 8192, 0, 0], [0; 5]);
        let light = c([0, 0, 0, 8192, 0], [0; 5]);
        let binder = c([0, 0, 0, 0, 8192], [0; 5]);
        let fixed = c([0; 5], [8192, 0, 0, 0, 0]);
        let mixed = c([4096, 4096, 0, 0, 0], [0; 5]);
        let thin = c([512, 0, 0, 0, 0], [0; 5]);
        assert_eq!(composition(mixed), [16, 16, 0, 0, 0]);
        let mut render = Renderer::default();
        let mut pixels = Vec::new();
        for cell in [empty, warm, blue, lake, light, binder, fixed, mixed, thin] {
            let r = render.region([5, 5], Rect { x: 2, y: 2, w: 1, h: 1 }, |_, _| Some(cell)).unwrap();
            assert_eq!(r.rect, Rect { x: 1, y: 1, w: 3, h: 3 });
            let p = sample(&r, 2, 2);
            assert!(p[..3].iter().all(|v| *v <= p[3]));
            pixels.push(p);
        }
        assert_eq!(pixels[0], [0; 4]);
        // Independent scalar two-flux oracle, shared synthetic spectral
        // samples taken at 610/550/460 and no pixel readback as reference.
        let expected = [
            [0, 0, 0, 0],
            [175, 149, 119, 227],
            [112, 130, 171, 226],
            [120, 107, 119, 232],
            [219, 219, 217, 223],
            [25, 25, 25, 25],
            [165, 133, 93, 224],
            [138, 144, 138, 240],
            [42, 41, 38, 53],
        ];
        for (actual, wanted) in pixels.iter().zip(expected) {
            assert!(
                actual.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 1),
                "synthetic display oracle {actual:?} vs {wanted:?}"
            );
        }
        let distinct = pixels.iter().collect::<std::collections::HashSet<_>>();
        assert_eq!(distinct.len(), pixels.len(), "{pixels:?}");
        assert!(pixels[1][0] > pixels[1][2], "{pixels:?}");
        assert!(pixels[2][2] > pixels[2][0], "{pixels:?}");
        assert!(pixels[5][3] < pixels[1][3] && pixels[8][3] < pixels[1][3]);
    }
    #[test]
    fn native_wet_renderer_roi_halo_and_cache_exactness() {
        let size = [31, 29];
        let cell = |x: usize, y: usize| {
            if x == 0 || y == 0 {
                return Some(Cell::default());
            }
            let h = 2048 + ((x * 3 + y * 7) % 13) as u32 * 256;
            Some(c([h / 2, 0, h / 4, 0, h / 4], [0; 5]))
        };
        let mut a = Renderer::default();
        let full = a.region(size, Rect { x: 0, y: 0, w: 31, h: 29 }, cell).unwrap();
        let partial = a.region(size, Rect { x: 7, y: 8, w: 10, h: 9 }, cell).unwrap();
        assert_eq!(partial.rect, Rect { x: 6, y: 7, w: 12, h: 11 });
        for y in 7..18 {
            for x in 6..18 {
                assert_eq!(sample(&full, x, y), sample(&partial, x, y));
            }
        }
        assert!(partial.work.cache_hits > 0);
        let cold = Renderer::default().region(size, Rect { x: 7, y: 8, w: 10, h: 9 }, cell).unwrap();
        assert_eq!(partial.rgba, cold.rgba);
        assert_eq!(
            a.region(size, Rect { x: 7, y: 8, w: 10, h: 9 }, |x, y| if (x, y) == (5, 6) { None } else { cell(x, y) })
                .unwrap_err(),
            Error::MissingCell
        );
        assert_eq!(a.region([1025, 1], Rect { x: 0, y: 0, w: 1, h: 1 }, cell).unwrap_err(), Error::Extent);
        assert_eq!(a.region([1024, 1024], Rect { x: 0, y: 0, w: 257, h: 1 }, cell).unwrap_err(), Error::Extent);
        // The same center actual film, asymmetric real neighbor heights.
        let center = c([0, 0, 0, 8192, 0], [0; 5]);
        let low = Cell::default();
        let high = c([0, 0, 0, 32768, 0], [0; 5]);
        let render = |flip| {
            Renderer::default()
                .region([5, 5], Rect { x: 2, y: 2, w: 1, h: 1 }, |x, _| {
                    Some(if x == 2 {
                        center
                    } else if (x < 2) == flip {
                        high
                    } else {
                        low
                    })
                })
                .unwrap()
        };
        assert_ne!(sample(&render(false), 2, 2), sample(&render(true), 2, 2));
    }
    #[test]
    fn native_wet_renderer_mode_selection_refuses_missing_bound_palette() {
        let mut cache = None;
        assert!(Renderer::select_owner(&mut cache, Owner::Legacy, None).unwrap().palette_id().is_none());
        assert!(Renderer::select_owner(&mut cache, Owner::Bound(b"unverified RGB"), None).is_err());
        assert!(
            cache.as_ref().unwrap().palette_id().is_none(),
            "refusal does not replace a prior cache or synthesize bound color"
        );
    }

    #[test]
    #[ignore = "needs original local CIE D65 and CIE1931 2 degree files via PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV"]
    fn native_wet_spectral_renderer_actual_owner_full_band_halo_and_budget() {
        let [a, b] = spectral_fixture_pair();
        assert_ne!(a.id(), b.id());
        let sa = a.slots().first().unwrap().coefficients();
        let sb = b.slots().first().unwrap().coefficients();
        for nm in [460, 550, 610] {
            let i = (nm - 380) / 5;
            assert_eq!(sa.absorption().get(i), sb.absorption().get(i));
            assert_eq!(sa.scattering().get(i), sb.scattering().get(i));
        }
        let mut cache = None;
        let uniform = c([8192, 0, 0, 0, 0], [0; 5]);
        let full = Rect { x: 200, y: 300, w: 256, h: 256 };
        let size = [1024, 1024];
        let r = Renderer::select_owner(&mut cache, Owner::Fresh, Some(a.clone())).unwrap();
        assert_eq!(r.palette_id(), Some(a.id()));
        let first = r.region(size, full, |_, _| Some(uniform)).unwrap();
        assert_eq!(first.rect, Rect { x: 199, y: 299, w: 258, h: 258 });
        assert_eq!(first.work.output_pixels, 258 * 258);
        assert_eq!(first.work.nonempty_pixels, 258 * 258);
        assert!(first.work.full_spectral);
        assert_eq!(
            (first.work.unique_spectra, first.work.evaluations, first.work.repeated_pixels),
            (1, 1, 258 * 258 - 1)
        );
        assert_eq!(first.rgba.len(), 258 * 258 * 4);
        let warm = Renderer::select_owner(&mut cache, Owner::Bound(a.wire()), None)
            .unwrap()
            .region(size, full, |_, _| Some(uniform))
            .unwrap();
        assert_eq!(warm.rgba, first.rgba);
        assert_eq!((warm.work.cache_hits, warm.work.evaluations), (1, 0));
        assert!(Renderer::select_owner(&mut cache, Owner::Bound(a.wire()), Some(b.clone())).is_err());
        assert!(Renderer::select_owner(&mut cache, Owner::Legacy, Some(b.clone())).is_err());
        assert_eq!(cache.as_ref().unwrap().palette_id(), Some(a.id()));
        let mut reopened = None;
        let restored = Renderer::select_owner(&mut reopened, Owner::Bound(a.wire()), None)
            .unwrap()
            .region(size, full, |_, _| Some(uniform))
            .unwrap();
        assert_eq!(restored.rgba, first.rgba);
        let other = Renderer::select_owner(&mut reopened, Owner::Bound(b.wire()), None)
            .unwrap()
            .region(size, full, |_, _| Some(uniform))
            .unwrap();
        assert_ne!(
            sample(&first, 200, 300),
            sample(&other, 200, 300),
            "same exact cell and artistic geometry, different real unsampled spectral absorption"
        );
        assert_eq!(other.work.evaluations, 1, "new bound palette cannot reuse old optical cache");
        for p in other.rgba.as_chunks::<4>().0 {
            assert!(p[..3].iter().all(|v| *v <= p[3]));
        }

        let mut renderer = Renderer::for_palette(a.clone());
        let size = [31, 29];
        let cells = |x: usize, y: usize| {
            let h = 2048 + ((x * 3 + y * 7) % 13) as u32 * 256;
            Some(c([h / 2, 0, h / 4, 0, h / 4], [0; 5]))
        };
        let full = renderer.region(size, Rect { x: 0, y: 0, w: 31, h: 29 }, cells).unwrap();
        let partial = renderer.region(size, Rect { x: 7, y: 8, w: 10, h: 9 }, cells).unwrap();
        for y in 7..18 {
            for x in 6..18 {
                assert_eq!(sample(&full, x, y), sample(&partial, x, y));
            }
        }
        assert_eq!(
            renderer
                .region(size, Rect { x: 7, y: 8, w: 10, h: 9 }, |x, y| if (x, y) == (5, 6) {
                    None
                } else {
                    cells(x, y)
                })
                .unwrap_err(),
            Error::MissingCell
        );
        let binder = c([0, 0, 0, 0, 8192], [0; 5]);
        let transparent = renderer.region([4, 4], Rect { x: 0, y: 0, w: 4, h: 4 }, |_, _| Some(binder)).unwrap();
        assert!(transparent.rgba.iter().all(|&v| v == 0), "ideal binder remains clear");
        let fixed = c([0; 5], [8192, 0, 0, 0, 0]);
        let wet = renderer.region([4, 4], Rect { x: 0, y: 0, w: 4, h: 4 }, |_, _| Some(uniform)).unwrap();
        let dry = renderer.region([4, 4], Rect { x: 0, y: 0, w: 4, h: 4 }, |_, _| Some(fixed)).unwrap();
        assert_eq!(
            (dry.work.cache_hits, dry.work.evaluations),
            (1, 0),
            "same exact optical quantities, separate authored phase-dependent sheen"
        );
        assert_ne!(wet.rgba, dry.rgba);
        let mut budget = Renderer::for_palette(a);
        let too_many = budget.region([128, 128], Rect { x: 0, y: 0, w: 128, h: 128 }, |x, y| {
            Some(c([(y * 128 + x + 1) as u32, 0, 0, 0, 0], [0; 5]))
        });
        assert_eq!(too_many.unwrap_err(), Error::Spectral(spectral::Error::WorkBudget));
        let one =
            budget.region([1, 1], Rect { x: 0, y: 0, w: 1, h: 1 }, |_, _| Some(c([1, 0, 0, 0, 0], [0; 5]))).unwrap();
        assert_eq!(
            (one.work.evaluations, one.work.cache_hits),
            (1, 0),
            "no cache mutation on failed whole-region preflight"
        );
    }

    #[test]
    fn native_wet_renderer_bounded_actual_palette_cost() {
        let uniform = c([2048, 0, 2048, 0, 2048], [0; 5]);
        let mut renderer = Renderer::default();
        let region =
            renderer.region([1024, 1024], Rect { x: 200, y: 300, w: 256, h: 256 }, |_, _| Some(uniform)).unwrap();
        assert_eq!(region.rect.w, 258);
        assert_eq!(region.rect.h, 258);
        assert_eq!(region.work.output_pixels, 258 * 258);
        assert_eq!(region.work.evaluations, 1);
        assert_eq!(region.work.cache_hits, 258 * 258 - 1);
        assert_eq!(region.rgba.len(), 258 * 258 * 4);
    }
}
