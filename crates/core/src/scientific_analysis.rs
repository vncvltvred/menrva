//! Bounded display-referred quantitative study, not physical pigment
//! measurement or monitor calibration. Callers must prove actual sRGB
//! encoding before admission. No drawing, file I/O, GPU or source mutation.
use std::fmt;
pub const MAX_ROI_SIDE: u32 = 512;
pub const MAX_BAND_CUTS: usize = 15;

pub mod ground;
pub mod structure;

#[cfg(test)]
mod base_lab_tests;

// The test only observes the capacities of the actual Vec owners in this
// analysis, not allocator overhead, process RSS or unrelated thread activity.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct FirstLevelAllocation {
    quantile_allocated: usize,
    quantile_live: usize,
    retained_report_owners: usize,
    level_arrays: usize,
}
#[cfg(test)]
std::thread_local! {
    static FIRST_LEVEL_ALLOCATION: std::cell::Cell<Option<FirstLevelAllocation>> =
        const { std::cell::Cell::new(None) };
}
#[cfg(test)]
fn capacity_bytes<T>(v: &Vec<T>) -> usize {
    v.capacity() * std::mem::size_of::<T>()
}

#[derive(Clone, Debug, PartialEq)]
pub struct RegionSwatch {
    pub rgb: u32,
    pub count: u32,
    pub weight: u64,
    pub nearest: usize,
    pub delta_e00: f64,
}
/// Exact coverage-ranked interpreted RGB8 values in one bounded source ROI.
/// No clustering, pigment inference, or estimated atlas chips.
pub fn region_swatches(
    width: u32,
    height: u32,
    rgba: &[u8],
    encoding: Encoding,
    options: &AnalysisOptions,
    limit: usize,
) -> Result<Vec<RegionSwatch>, AnalysisError> {
    region_swatches_with_ranking::<true>(width, height, rgba, encoding, options, limit)
}
fn region_swatches_with_ranking<const BOUNDED: bool>(
    width: u32,
    height: u32,
    rgba: &[u8],
    encoding: Encoding,
    options: &AnalysisOptions,
    limit: usize,
) -> Result<Vec<RegionSwatch>, AnalysisError> {
    let (sw, _, _, neutral) = admitted_dimensions(width, height, rgba, encoding, options)?;
    let roi = options.roi;
    let mut counts = std::collections::BTreeMap::<u32, (u32, u64)>::new();
    let encode = |v: f64| {
        let v = v.clamp(0., 1.);
        let v = if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1. / 2.4) - 0.055 };
        (v * 255.).round().clamp(0., 255.) as u32
    };
    for yy in roi.y..roi.y + roi.height {
        for xx in roi.x..roi.x + roi.width {
            let at = 4 * (yy as usize * sw + xx as usize);
            let px = rgba
                .get(at..at + 4)
                .ok_or(AnalysisError::InvalidLength)?
                .try_into()
                .map_err(|_| AnalysisError::InvalidLength)?;
            let n = node(px, encoding, options.alpha, neutral)?;
            if n.weight == 0 {
                continue;
            }
            let [r, g, b] = n.rgb().map(encode);
            let e = counts.entry((r << 16) | (g << 8) | b).or_default();
            e.0 += 1;
            e.1 += n.weight;
        }
    }
    if counts.is_empty() {
        return Err(AnalysisError::Empty);
    }
    let keep = limit.clamp(1, 8);
    rank_region_counts::<BOUNDED>(counts, keep)
        .into_iter()
        .take(keep)
        .map(|(rgb, (count, weight))| {
            let (nearest, delta_e00) = crate::munsell::nearest(rgb).ok_or(AnalysisError::InvalidImageAtlas)?;
            Ok(RegionSwatch { rgb, count, weight, nearest, delta_e00 })
        })
        .collect()
}

type RegionRankEntry = (u32, (u32, u64));
fn region_rank_key(&(rgb, (_, weight)): &RegionRankEntry) -> (std::cmp::Reverse<u64>, u32) {
    (std::cmp::Reverse(weight), rgb)
}
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct RegionRankWork {
    distinct: usize,
    peak_len: usize,
    initial_capacity: usize,
    final_capacity: usize,
    growths: usize,
    replaced: usize,
}
#[cfg(test)]
std::thread_local! {
    static REGION_RANK_PROBE:std::cell::Cell<Option<RegionRankWork>>=const{std::cell::Cell::new(None)};
}
#[cfg(test)]
fn record_region_rank(work: RegionRankWork) {
    REGION_RANK_PROBE.with(|probe| {
        if probe.get().is_some() {
            probe.set(Some(work));
        }
    });
}
fn rank_region_counts<const BOUNDED: bool>(
    counts: std::collections::BTreeMap<u32, (u32, u64)>,
    keep: usize,
) -> Vec<RegionRankEntry> {
    debug_assert!((1..=8).contains(&keep));
    if !BOUNDED {
        // Same-artifact former route, sorting every distinct interpreted RGB
        // before the original take. Only the requested subset is published.
        let mut ranked = counts.into_iter().collect::<Vec<_>>();
        ranked.sort_unstable_by_key(region_rank_key);
        #[cfg(test)]
        record_region_rank(RegionRankWork {
            distinct: ranked.len(),
            peak_len: ranked.len(),
            initial_capacity: ranked.capacity(),
            final_capacity: ranked.capacity(),
            ..Default::default()
        });
        return ranked;
    }
    let mut ranked: Vec<RegionRankEntry> = Vec::with_capacity(keep.min(counts.len()));
    #[cfg(test)]
    let mut work = RegionRankWork {
        distinct: counts.len(),
        initial_capacity: ranked.capacity(),
        final_capacity: ranked.capacity(),
        ..Default::default()
    };
    for entry in counts {
        // The exact total ranking key is greatest coverage then least RGB;
        // the count and atlas result are never an alternative sort key.
        let key = region_rank_key(&entry);
        let position = ranked.partition_point(|other| region_rank_key(other) < key);
        if position >= keep {
            continue;
        }
        if ranked.len() == keep {
            // Drop the worst before inserting a winner, so a full buffer
            // never even transiently grows beyond the requested slots.
            let _ = ranked.pop();
            #[cfg(test)]
            {
                work.replaced += 1;
            }
        }
        ranked.insert(position, entry);
        #[cfg(test)]
        {
            work.peak_len = work.peak_len.max(ranked.len());
            work.growths += usize::from(work.final_capacity != ranked.capacity());
            work.final_capacity = ranked.capacity();
        }
    }
    #[cfg(test)]
    record_region_rank(work);
    ranked
}

/// The explicit owner of the RGB numbers. Premultiplied here specifically
/// means *encoded sRGB code times coverage*, NOT linear-light premultiplied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    SrgbStraightRgba8,
    SrgbPremultipliedRgba8,
    DisplayP3Rgba8, // deliberately unsupported; no inferred conversion
    Unsupported,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlphaPolicy {
    /// Alpha zero is absent; nonzero straight colour survives, weighted by
    /// its actual coverage byte. Count and coverage remain distinct.
    ExcludeTransparent,
    /// Explicit neutral, encoded sRGB byte. Composite in linear light over
    /// this opaque reference; each resulting pixel has full coverage.
    CompositeOnNeutral(u8),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}
#[derive(Clone, Debug, PartialEq)]
pub struct AnalysisOptions {
    pub roi: Region,
    pub alpha: AlphaPolicy,
    /// Strictly increasing interior linear-Y boundaries in (0,1).
    /// Equal-to-boundary samples go in the higher bin. Empty = one band.
    pub bands: Vec<f32>,
}
impl AnalysisOptions {
    pub fn new(roi: Region) -> Self {
        Self { roi, alpha: AlphaPolicy::ExcludeTransparent, bands: vec![0.2, 0.4, 0.6, 0.8] }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnalysisError {
    UnsupportedEncoding,
    InvalidDimensions,
    InvalidLength,
    InvalidRegion,
    RegionTooLarge,
    InvalidBands,
    InvalidPremultiplication,
    Empty,
    InvalidImageAtlas,
}
impl fmt::Display for AnalysisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnsupportedEncoding => "Explicit display-referred sRGB pixels required",
            Self::InvalidDimensions => "Invalid source dimensions",
            Self::InvalidLength => "RGBA byte count does not match source dimensions",
            Self::InvalidRegion => "Region is empty or outside current source",
            Self::RegionTooLarge => "Region exceeds 512 cells per side",
            Self::InvalidBands => "Bands require at most 15 increasing finite interior boundaries",
            Self::InvalidPremultiplication => "Invalid encoded premultiplied RGBA within region",
            Self::Empty => "No admitted visible pixels under this alpha policy",
            Self::InvalidImageAtlas => "The exact Munsell display reference is unavailable",
        })
    }
}
impl std::error::Error for AnalysisError {}

#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub lower: f32,
    pub upper: f32,
    pub count: u32,
    /// Sum of alpha bytes; 255 = one fully covered sample.
    pub weight: u64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    pub width: u32,
    pub height: u32,
    /// Area/coverage-weighted average linear-sRGB relative luminance Y.
    /// A zero-coverage cell has Y=0 only as a storage sentinel; ignore it.
    pub luminance: Vec<f32>,
    /// Maximum absolute adjacent 4-neighbour Y difference. Edges to unknown
    /// (zero-coverage or outside region) are excluded, not treated as black.
    pub luma_edge: Vec<f32>,
    /// Maximum adjacent Euclidean distance in Oklab's a,b plane only.
    /// No lightness term and not CIEDE2000, not a universal contrast threshold.
    pub chroma_edge: Vec<f32>,
    /// Fraction of original source-area coverage, including odd-size cells.
    pub coverage: Vec<f32>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contrast {
    pub mean_luminance: f32,
    pub min_luminance: f32,
    pub max_luminance: f32,
    /// RMS of Y itself, not contrast. Standard deviation is rms_contrast.
    pub rms_luminance: f32,
    pub rms_contrast: f32,
    pub mean_luma_edge: f32,
    pub mean_chroma_edge: f32,
    /// Coverage-weighted vector mean; not necessarily any actual pixel.
    pub mean_oklab: [f32; 3],
    pub weight: u64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub roi: Region,
    pub width: u32,
    pub height: u32,
    pub included: u32,
    /// Uniform linear-Y bins [k/256,(k+1)/256), Y=1 in bin255.
    /// Number of admitted original pixels, independent of their coverage.
    pub histogram: [u32; 256],
    /// Exact sums of alpha bytes in the same bins; under an opaque neutral
    /// background every pixel has effective alpha 255.
    pub histogram_weight: [u64; 256],
    /// Exact coverage-weighted nearest-rank Y at 0,25,50,75,100 percent.
    /// Calculated from original admitted luminances, not histogram centers.
    pub quantiles: [f32; 5],
    pub bands: Vec<Band>,
    /// Exact original ROI per-pixel interval ID, in row order. Calculated
    /// from the same unrounded linear Y as the band counts. 255 is absent,
    /// otherwise 0..=15. Presentation must not re-bin rounded Level Y.
    pub band_indices: Vec<u8>,
    /// Level zero is the admitted ROI. Repeated 2x2 aggregation up to 1x1,
    /// retaining original area and coverage (no invented padded pixels).
    pub levels: Vec<Level>,
    pub contrasts: Contrast,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RegionContrast {
    /// B minus A, in relative Y.
    pub delta_luminance: f32,
    /// Absolute difference over sum of region means; zero if both black.
    pub michelson_mean: f32,
    /// Distance between *mean* Oklab vectors, not average pairwise error.
    pub mean_oklab_distance: f32,
}
pub fn compare_regions(a: &Report, b: &Report) -> RegionContrast {
    compare_contrasts(&a.contrasts, &b.contrasts)
}
/// Same comparison over either complete reports or exact region summaries.
pub fn compare_contrasts(a: &Contrast, b: &Contrast) -> RegionContrast {
    let (a_y, b_y) = (a.mean_luminance, b.mean_luminance);
    let s = a_y + b_y;
    let d = b_y - a_y;
    let [al, aa, ab] = a.mean_oklab;
    let [bl, ba, bb] = b.mean_oklab;
    RegionContrast {
        delta_luminance: d,
        michelson_mean: if s > 0. { d.abs() / s } else { 0. },
        mean_oklab_distance: ((al - bl).powi(2) + (aa - ba).powi(2) + (ab - bb).powi(2)).sqrt(),
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ByteTransferProbe {
    former: bool,
    direct_calls: usize,
    table_channels: usize,
}
#[cfg(test)]
std::thread_local! {
    static BYTE_TRANSFER_PROBE: std::cell::Cell<Option<ByteTransferProbe>> = const {std::cell::Cell::new(None)};
}
fn decode(c: f64) -> f64 {
    #[cfg(test)]
    BYTE_TRANSFER_PROBE.with(|probe| {
        if let Some(mut work) = probe.get() {
            work.direct_calls += 1;
            probe.set(Some(work));
        }
    });
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}
/// A byte-domain table, initialized on this platform through the same
/// original f64 division and decode formula. No quantization of arbitrary
/// unassociated premultiplied values or replacement transfer function.
static SRGB8_LINEAR: std::sync::LazyLock<[f64; 256]> =
    std::sync::LazyLock::new(|| std::array::from_fn(|code| decode(f64::from(code as u8) / 255.)));
fn y([r, g, b]: [f64; 3]) -> f64 {
    (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0., 1.)
}
#[cfg(test)]
std::thread_local! {
    static LAB_CALLS:std::cell::Cell<Option<usize>>=const{std::cell::Cell::new(None)};
}

/// D65 linear sRGB -> rectangular Oklab; no gamut mapping or encoding here.
fn lab([r, g, b]: [f64; 3]) -> [f64; 3] {
    #[cfg(test)]
    LAB_CALLS.with(|count| {
        if let Some(n) = count.get() {
            count.set(Some(n + 1));
        }
    });
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}
#[derive(Clone, Copy, Default)]
struct Node {
    /// Sum of linear RGB times alpha-byte coverage over original pixels.
    sum: [f64; 3],
    weight: u64,
    area: u32,
}
impl Node {
    fn rgb(self) -> [f64; 3] {
        if self.weight == 0 { [0.; 3] } else { self.sum.map(|v| v / self.weight as f64) }
    }
    fn add(&mut self, b: Self) {
        for (a, b) in self.sum.iter_mut().zip(b.sum) {
            *a += b;
        }
        self.weight += b.weight;
        self.area += b.area;
    }
}
fn node(px: [u8; 4], encoding: Encoding, alpha: AlphaPolicy, neutral: f64) -> Result<Node, AnalysisError> {
    // Test-only same-artifact former route for every real shared consumer.
    #[cfg(test)]
    if BYTE_TRANSFER_PROBE.with(|probe| probe.get().is_some_and(|work| work.former)) {
        return node_with_byte_table::<false>(px, encoding, alpha, neutral);
    }
    node_with_byte_table::<true>(px, encoding, alpha, neutral)
}
fn node_with_byte_table<const TABLE: bool>(
    [r, g, b, a]: [u8; 4],
    encoding: Encoding,
    alpha: AlphaPolicy,
    neutral: f64,
) -> Result<Node, AnalysisError> {
    if encoding == Encoding::SrgbPremultipliedRgba8 && [r, g, b].into_iter().any(|v| v > a) {
        return Err(AnalysisError::InvalidPremultiplication);
    }
    let rgb = if a == 0 {
        [0.; 3]
    } else if TABLE && (encoding != Encoding::SrgbPremultipliedRgba8 || a == 255) {
        #[cfg(test)]
        BYTE_TRANSFER_PROBE.with(|probe| {
            if let Some(mut work) = probe.get() {
                work.table_channels += 3;
                probe.set(Some(work));
            }
        });
        let table = &*SRGB8_LINEAR;
        [r, g, b].map(|v| table.get(usize::from(v)).copied().unwrap_or_else(|| decode(f64::from(v) / 255.)))
    } else {
        // For partial premultiplication this is an encoded value divided
        // by its own actual alpha, not a byte-grid lookup or rounded code.
        let den = if encoding == Encoding::SrgbPremultipliedRgba8 { f64::from(a) } else { 255. };
        [r, g, b].map(|v| decode(f64::from(v) / den))
    };
    let (rgb, weight) = match alpha {
        AlphaPolicy::ExcludeTransparent => (rgb, u64::from(a)),
        AlphaPolicy::CompositeOnNeutral(_) => {
            let f = f64::from(a) / 255.;
            (rgb.map(|v| v * f + neutral * (1. - f)), 255)
        }
    };
    Ok(Node { sum: rgb.map(|v| v * weight as f64), weight, area: 1 })
}
fn level(nodes: &[Node], w: usize, h: usize) -> Result<Level, AnalysisError> {
    level_with_mean::<false>(nodes, w, h).map(|(level, _)| level)
}
/// The admitted base grid already needs full Oklab for chromatic edges.
/// Accumulate the original coverage-weighted Lab vector during that same
/// traversal. Later pyramid levels still compute their own independent
/// linear-RGB means and edge maps, with no coverage-mean accumulation.
fn level_with_mean<const MEAN: bool>(nodes: &[Node], w: usize, h: usize) -> Result<(Level, [f64; 3]), AnalysisError> {
    // Even internal dimensions are checked instead of relying on indexing
    // panics: a mismatch indicates a malformed numeric study.
    if w.checked_mul(h) != Some(nodes.len()) || w == 0 || h == 0 {
        return Err(AnalysisError::InvalidDimensions);
    }
    let mut luminance = Vec::with_capacity(nodes.len());
    let mut coverage = Vec::with_capacity(nodes.len());
    let mut chromatic = Vec::with_capacity(nodes.len());
    let mut lab_sum = [0.; 3];
    for &n in nodes {
        let rgb = n.rgb();
        let measured = lab(rgb);
        let [_, a, b] = measured;
        if MEAN && n.weight != 0 {
            // Exactly the former row-major sum, f64 values and operation
            // order. Do not derive it from rounded f32 edge/pyramid data.
            for (s, c) in lab_sum.iter_mut().zip(measured) {
                *s += c * n.weight as f64;
            }
        }
        luminance.push(y(rgb) as f32);
        chromatic.push([a, b]);
        coverage.push(n.weight as f32 / (255. * n.area as f32));
    }
    let mut luma_edge = vec![0.; nodes.len()];
    let mut chroma_edge = vec![0.; nodes.len()];
    #[cfg(test)]
    FIRST_LEVEL_ALLOCATION.with(|probe| {
        if let Some(mut seen) = probe.get()
            && seen.level_arrays == 0
        {
            // At the first level all five arrays are concurrently resident.
            // Later pyramid levels cannot overwrite this witness.
            seen.level_arrays = capacity_bytes(&luminance)
                + capacity_bytes(&coverage)
                + capacity_bytes(&chromatic)
                + capacity_bytes(&luma_edge)
                + capacity_bytes(&chroma_edge);
            probe.set(Some(seen));
        }
    });
    // Each edge evaluated once, then updates both endpoints. No ghost
    // padding, no false contrast to missing transparent neighbours.
    for yy in 0..h {
        for x in 0..w {
            let i = yy * w + x;
            if nodes.get(i).ok_or(AnalysisError::InvalidDimensions)?.weight == 0 {
                continue;
            }
            for j in [(x + 1 < w).then_some(i + 1), (yy + 1 < h).then_some(i + w)].into_iter().flatten() {
                if nodes.get(j).ok_or(AnalysisError::InvalidDimensions)?.weight == 0 {
                    continue;
                }
                let li = *luminance.get(i).ok_or(AnalysisError::InvalidDimensions)?;
                let lj = *luminance.get(j).ok_or(AnalysisError::InvalidDimensions)?;
                let dy = (li - lj).abs();
                let [ai, bi] = *chromatic.get(i).ok_or(AnalysisError::InvalidDimensions)?;
                let [aj, bj] = *chromatic.get(j).ok_or(AnalysisError::InvalidDimensions)?;
                let dc = ((ai - aj).powi(2) + (bi - bj).powi(2)).sqrt() as f32;
                for k in [i, j] {
                    let y = luma_edge.get_mut(k).ok_or(AnalysisError::InvalidDimensions)?;
                    *y = f32::max(*y, dy);
                    let c = chroma_edge.get_mut(k).ok_or(AnalysisError::InvalidDimensions)?;
                    *c = f32::max(*c, dc);
                }
            }
        }
    }
    Ok((Level { width: w as u32, height: h as u32, luminance, luma_edge, chroma_edge, coverage }, lab_sum))
}
fn downsample(nodes: &[Node], w: usize, h: usize) -> Result<(Vec<Node>, usize, usize), AnalysisError> {
    if w.checked_mul(h) != Some(nodes.len()) || w == 0 || h == 0 {
        return Err(AnalysisError::InvalidDimensions);
    }
    let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
    let size = nw.checked_mul(nh).ok_or(AnalysisError::InvalidDimensions)?;
    let mut out = vec![Node::default(); size];
    for (i, &n) in nodes.iter().enumerate() {
        let (x, yy) = (i % w, i / w);
        out.get_mut((yy / 2) * nw + x / 2).ok_or(AnalysisError::InvalidDimensions)?.add(n);
    }
    Ok((out, nw, nh))
}
fn quantile(sorted: &[(f64, u64)], weight: u64, percent: u64) -> f32 {
    let target = (weight * percent).div_ceil(100).max(1);
    let mut used = 0;
    for &(v, n) in sorted {
        used += n;
        if used >= target {
            return v as f32;
        }
    }
    sorted.last().map_or(0., |v| v.0 as f32)
}

fn admitted_dimensions(
    width: u32,
    height: u32,
    rgba: &[u8],
    encoding: Encoding,
    options: &AnalysisOptions,
) -> Result<(usize, usize, usize, f64), AnalysisError> {
    if !matches!(encoding, Encoding::SrgbStraightRgba8 | Encoding::SrgbPremultipliedRgba8) {
        return Err(AnalysisError::UnsupportedEncoding);
    }
    if width == 0 || height == 0 {
        return Err(AnalysisError::InvalidDimensions);
    }
    let sw = usize::try_from(width).map_err(|_| AnalysisError::InvalidDimensions)?;
    let sh = usize::try_from(height).map_err(|_| AnalysisError::InvalidDimensions)?;
    let len = sw.checked_mul(sh).and_then(|v| v.checked_mul(4)).ok_or(AnalysisError::InvalidDimensions)?;
    if rgba.len() != len {
        return Err(AnalysisError::InvalidLength);
    }
    let roi = options.roi;
    if roi.width == 0
        || roi.height == 0
        || roi.x.checked_add(roi.width).is_none_or(|v| v > width)
        || roi.y.checked_add(roi.height).is_none_or(|v| v > height)
    {
        return Err(AnalysisError::InvalidRegion);
    }
    if roi.width > MAX_ROI_SIDE || roi.height > MAX_ROI_SIDE {
        return Err(AnalysisError::RegionTooLarge);
    }
    if options.bands.len() > MAX_BAND_CUTS
        || options.bands.iter().any(|v| !v.is_finite() || *v <= 0. || *v >= 1.)
        || options.bands.windows(2).any(|v| match v {
            [a, b] => a >= b,
            _ => true,
        })
    {
        return Err(AnalysisError::InvalidBands);
    }
    let w = roi.width as usize;
    let h = roi.height as usize;
    let neutral = match options.alpha {
        AlphaPolicy::CompositeOnNeutral(v) => decode(f64::from(v) / 255.),
        _ => 0.,
    };
    Ok((sw, w, h, neutral))
}

/// Analyze exactly the requested ROI from one immutable snapshot. The source
/// may be larger, but input byte length and region bounds must match exactly;
/// no implicit resampling or profile interpretation. Only ROI pixels are
/// interpreted; an unsupported input encoding is rejected even if all gray.
pub fn analyze(
    width: u32,
    height: u32,
    rgba: &[u8],
    encoding: Encoding,
    options: &AnalysisOptions,
) -> Result<Report, AnalysisError> {
    analyze_using::<true>(width, height, rgba, encoding, options)
}
/// FUSE=false is only instantiated by the exact former-route tests. Both
/// paths retain the same admission, linear-light Y, bands, ranks and edges.
fn analyze_using<const FUSE: bool>(
    width: u32,
    height: u32,
    rgba: &[u8],
    encoding: Encoding,
    options: &AnalysisOptions,
) -> Result<Report, AnalysisError> {
    analyze_with_quantile_release::<FUSE, true>(width, height, rgba, encoding, options)
}

/// RELEASE_EARLY=false is only instantiated by the native ownership comparison
/// fixture: it keeps precisely the former sample lifetime, with identical math.
fn analyze_with_quantile_release<const FUSE: bool, const RELEASE_EARLY: bool>(
    width: u32,
    height: u32,
    rgba: &[u8],
    encoding: Encoding,
    options: &AnalysisOptions,
) -> Result<Report, AnalysisError> {
    let (sw, w, h, neutral) = admitted_dimensions(width, height, rgba, encoding, options)?;
    let roi = options.roi;
    let mut nodes = Vec::with_capacity(w * h);
    let mut band_indices = Vec::with_capacity(w * h);
    let mut samples = Vec::with_capacity(w * h);
    let mut histogram = [0_u32; 256];
    let mut histogram_weight = [0_u64; 256];
    let mut bands = Vec::with_capacity(options.bands.len() + 1);
    let mut lower = 0.;
    for upper in options.bands.iter().copied().chain([1.]) {
        bands.push(Band { lower, upper, count: 0, weight: 0 });
        lower = upper;
    }
    let mut weight = 0_u64;
    let (mut sum, mut sq) = (0., 0.);
    let mut lab_sum = [0.; 3];
    for yy in roi.y..roi.y + roi.height {
        let row = yy as usize * sw;
        for xx in roi.x..roi.x + roi.width {
            let at = 4 * (row + xx as usize);
            let px: [u8; 4] = rgba
                .get(at..at + 4)
                .ok_or(AnalysisError::InvalidLength)?
                .try_into()
                .map_err(|_| AnalysisError::InvalidLength)?;
            let n = node(px, encoding, options.alpha, neutral)?;
            nodes.push(n);
            if n.weight == 0 {
                band_indices.push(255);
                continue;
            }
            let rgb = n.rgb();
            let v = y(rgb);
            let wt = n.weight;
            let k = ((v * 256.) as usize).min(255);
            *histogram.get_mut(k).ok_or(AnalysisError::InvalidDimensions)? += 1;
            *histogram_weight.get_mut(k).ok_or(AnalysisError::InvalidDimensions)? += wt;
            let band = options.bands.partition_point(|b| f64::from(*b) <= v);
            band_indices.push(band as u8);
            let band = bands.get_mut(band).ok_or(AnalysisError::InvalidBands)?;
            band.count += 1;
            band.weight += wt;
            weight += wt;
            sum += v * wt as f64;
            sq += v * v * wt as f64;
            if !FUSE {
                for (s, c) in lab_sum.iter_mut().zip(lab(rgb)) {
                    *s += c * wt as f64;
                }
            }
            samples.push((v, wt));
        }
    }
    if weight == 0 {
        return Err(AnalysisError::Empty);
    }
    samples.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let quantiles = [0, 25, 50, 75, 100].map(|p| quantile(&samples, weight, p));
    let included = samples.len() as u32;
    // Exact ranks and included count are now scalar results; the original
    // sorted values have no owner in the first level's computation. Return
    // this allocation before the five level arrays coexist on the heap.
    #[cfg(test)]
    let quantile_allocated = capacity_bytes(&samples);
    let held_samples = if RELEASE_EARLY {
        drop(samples);
        None
    } else {
        Some(samples) // former lifetime, same-artifact ownership test only
    };
    #[cfg(test)]
    FIRST_LEVEL_ALLOCATION.with(|probe| {
        if probe.get().is_some() {
            probe.set(Some(FirstLevelAllocation {
                quantile_allocated,
                quantile_live: held_samples.as_ref().map_or(0, capacity_bytes),
                retained_report_owners: capacity_bytes(&nodes) + capacity_bytes(&band_indices) + capacity_bytes(&bands),
                level_arrays: 0,
            }));
        }
    });
    let first = if FUSE {
        let (first, measured) = level_with_mean::<true>(&nodes, w, h)?;
        lab_sum = measured;
        first
    } else {
        level(&nodes, w, h)?
    };
    let denom = weight as f64;
    let mean = sum / denom;
    let mean_square = sq / denom;
    let edge_mean = |edges: &[f32]| -> f32 {
        (edges.iter().zip(&nodes).map(|(&e, n)| f64::from(e) * n.weight as f64).sum::<f64>() / denom) as f32
    };
    let [minimum, _, _, _, maximum] = quantiles;
    let contrasts = Contrast {
        mean_luminance: mean as f32,
        min_luminance: minimum,
        max_luminance: maximum,
        rms_luminance: mean_square.sqrt() as f32,
        rms_contrast: (mean_square - mean * mean).max(0.).sqrt() as f32,
        mean_luma_edge: edge_mean(&first.luma_edge),
        mean_chroma_edge: edge_mean(&first.chroma_edge),
        mean_oklab: lab_sum.map(|v| (v / denom) as f32),
        weight,
    };
    // The earlier route retained the samples until precisely here; the
    // production route has already released them before allocating level zero.
    drop(held_samples);
    let mut levels = vec![first];
    let (mut ww, mut hh) = (w, h);
    while ww > 1 || hh > 1 {
        let (next, nw, nh) = downsample(&nodes, ww, hh)?;
        nodes = next;
        ww = nw;
        hh = nh;
        levels.push(level(&nodes, ww, hh)?);
    }
    Ok(Report {
        roi,
        width: roi.width,
        height: roi.height,
        included,
        histogram,
        histogram_weight,
        quantiles,
        bands,
        band_indices,
        levels,
        contrasts,
    })
}

/// Exact same base-region quantities as Report, without histogram, quantile
/// sort, band indices or multiscale allocations. Not a reduced-resolution
/// analysis. The same admission and base edge algorithms are retained.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RegionSummary {
    pub included: u32,
    pub contrasts: Contrast,
}
pub fn analyze_summary(
    width: u32,
    height: u32,
    rgba: &[u8],
    encoding: Encoding,
    options: &AnalysisOptions,
) -> Result<RegionSummary, AnalysisError> {
    analyze_summary_using::<true>(width, height, rgba, encoding, options)
}
fn analyze_summary_using<const FUSE: bool>(
    width: u32,
    height: u32,
    rgba: &[u8],
    encoding: Encoding,
    options: &AnalysisOptions,
) -> Result<RegionSummary, AnalysisError> {
    let (sw, w, h, neutral) = admitted_dimensions(width, height, rgba, encoding, options)?;
    let roi = options.roi;
    let mut nodes = Vec::with_capacity(w * h);
    let mut minimum = f64::INFINITY;
    let mut maximum = f64::NEG_INFINITY;
    let mut included = 0_u32;
    let mut weight = 0_u64;
    let (mut sum, mut sq) = (0., 0.);
    let mut lab_sum = [0.; 3];
    for yy in roi.y..roi.y + roi.height {
        let row = yy as usize * sw;
        for xx in roi.x..roi.x + roi.width {
            let at = 4 * (row + xx as usize);
            let px: [u8; 4] = rgba
                .get(at..at + 4)
                .ok_or(AnalysisError::InvalidLength)?
                .try_into()
                .map_err(|_| AnalysisError::InvalidLength)?;
            let n = node(px, encoding, options.alpha, neutral)?;
            nodes.push(n);
            if n.weight == 0 {
                continue;
            }
            let rgb = n.rgb();
            let v = y(rgb);
            let wt = n.weight;
            minimum = minimum.min(v);
            maximum = maximum.max(v);
            included += 1;
            weight += wt;
            sum += v * wt as f64;
            sq += v * v * wt as f64;
            if !FUSE {
                for (s, c) in lab_sum.iter_mut().zip(lab(rgb)) {
                    *s += c * wt as f64;
                }
            }
        }
    }
    if weight == 0 {
        return Err(AnalysisError::Empty);
    }
    let first = if FUSE {
        let (first, measured) = level_with_mean::<true>(&nodes, w, h)?;
        lab_sum = measured;
        first
    } else {
        level(&nodes, w, h)?
    };
    let denom = weight as f64;
    let mean = sum / denom;
    let mean_square = sq / denom;
    let edge_mean = |edges: &[f32]| -> f32 {
        (edges.iter().zip(&nodes).map(|(&e, n)| f64::from(e) * n.weight as f64).sum::<f64>() / denom) as f32
    };
    let contrasts = Contrast {
        mean_luminance: mean as f32,
        min_luminance: minimum as f32,
        max_luminance: maximum as f32,
        rms_luminance: mean_square.sqrt() as f32,
        rms_contrast: (mean_square - mean * mean).max(0.).sqrt() as f32,
        mean_luma_edge: edge_mean(&first.luma_edge),
        mean_chroma_edge: edge_mean(&first.chroma_edge),
        mean_oklab: lab_sum.map(|v| (v / denom) as f32),
        weight,
    };
    Ok(RegionSummary { included, contrasts })
}

#[cfg(test)]
mod summary_tests {
    use super::*;
    #[test]
    fn native_summary_exact_report_parity_with_odd_roi_alpha_and_errors() {
        let (w, h) = (13, 11);
        let mut straight = Vec::new();
        let mut premult = Vec::new();
        for i in 0..w * h {
            let a = (i * 73 % 256) as u8;
            let rgb = [(i * 29 % 256) as u8, (i * 47 % 256) as u8, (i * 97 % 256) as u8];
            straight.extend_from_slice(&[rgb[0], rgb[1], rgb[2], a]);
            premult.extend(rgb.map(|v| ((u16::from(v) * u16::from(a) + 127) / 255) as u8));
            premult.push(a);
        }
        for (bytes, encoding) in
            [(&straight, Encoding::SrgbStraightRgba8), (&premult, Encoding::SrgbPremultipliedRgba8)]
        {
            for alpha in [
                AlphaPolicy::ExcludeTransparent,
                AlphaPolicy::CompositeOnNeutral(0),
                AlphaPolicy::CompositeOnNeutral(117),
            ] {
                for roi in [
                    Region { x: 0, y: 0, width: w, height: h },
                    Region { x: 3, y: 2, width: 7, height: 5 },
                    Region { x: 5, y: 3, width: 1, height: 6 },
                ] {
                    let mut opt = AnalysisOptions::new(roi);
                    opt.alpha = alpha;
                    let old = analyze(w, h, bytes, encoding, &opt).unwrap();
                    let new = analyze_summary(w, h, bytes, encoding, &opt).unwrap();
                    assert_eq!(new, RegionSummary { included: old.included, contrasts: old.contrasts });
                    assert_eq!(compare_regions(&old, &old), compare_contrasts(&new.contrasts, &old.contrasts));
                }
            }
        }
        let opt = AnalysisOptions::new(Region { x: 0, y: 0, width: 1, height: 1 });
        for (b, e) in [
            ([0, 0, 0, 0], Encoding::SrgbStraightRgba8),
            ([9, 0, 0, 1], Encoding::SrgbPremultipliedRgba8),
            ([0, 0, 0, 255], Encoding::DisplayP3Rgba8),
        ] {
            assert_eq!(analyze(1, 1, &b, e, &opt).unwrap_err(), analyze_summary(1, 1, &b, e, &opt).unwrap_err());
        }
        let mut bad = opt;
        bad.bands = vec![0.8, 0.2];
        assert_eq!(
            analyze_summary(1, 1, &[0, 0, 0, 255], Encoding::SrgbStraightRgba8, &bad),
            Err(AnalysisError::InvalidBands)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: Encoding = Encoding::SrgbStraightRgba8;
    const P: Encoding = Encoding::SrgbPremultipliedRgba8;
    fn options(w: u32, h: u32) -> AnalysisOptions {
        AnalysisOptions::new(Region { x: 0, y: 0, width: w, height: h })
    }
    fn pixels(p: &[[u8; 4]]) -> Vec<u8> {
        p.iter().flatten().copied().collect()
    }
    fn approx(got: f32, want: f64) {
        assert!((f64::from(got) - want).abs() < 2e-6, "{got} != {want}")
    }
    fn sums(r: &Report) {
        assert_eq!(r.histogram.iter().sum::<u32>(), r.included);
        assert_eq!(r.histogram_weight.iter().sum::<u64>(), r.contrasts.weight);
        assert_eq!(r.bands.iter().map(|b| b.count).sum::<u32>(), r.included);
        assert_eq!(r.bands.iter().map(|b| b.weight).sum::<u64>(), r.contrasts.weight);
        assert_eq!(r.levels.last().map(|v| (v.width, v.height)), Some((1, 1)));
        approx(r.levels.last().unwrap().luminance[0], f64::from(r.contrasts.mean_luminance));
    }
    #[test]
    fn flat_srgb_luminance_no_artificial_edges() {
        let src = [128_u8, 128, 128, 255].repeat(15);
        let r = analyze(5, 3, &src, S, &options(5, 3)).unwrap();
        // IEC sRGB code 128 -> linear 0.2158605001, not code fraction .502.
        approx(r.contrasts.mean_luminance, 0.2158605001);
        assert_eq!(r.included, 15);
        assert_eq!(r.histogram[55], 15);
        assert_eq!(r.levels.iter().map(|v| (v.width, v.height)).collect::<Vec<_>>(), [(5, 3), (3, 2), (2, 1), (1, 1)]);
        for l in &r.levels {
            assert!(l.luma_edge.iter().chain(&l.chroma_edge).all(|&v| v.abs() < 1e-6));
            assert!(l.coverage.iter().all(|&v| v == 1.));
        }
        for &q in &r.quantiles {
            approx(q, 0.2158605001)
        }
        approx(r.contrasts.rms_contrast, 0.);
        sums(&r);
        assert_eq!(r, analyze(5, 3, &src, S, &options(5, 3)).unwrap());
    }
    #[test]
    fn monochrome_step_and_exact_weighted_rank() {
        let src = pixels(&[[0, 0, 0, 255], [0, 0, 0, 255], [255, 255, 255, 255], [255, 255, 255, 255]]);
        let mut o = options(4, 1);
        o.bands = vec![0.5];
        let r = analyze(4, 1, &src, S, &o).unwrap();
        assert_eq!(r.histogram[0], 2);
        assert_eq!(r.histogram[255], 2);
        assert_eq!(r.quantiles, [0., 0., 0., 1., 1.]);
        assert_eq!(r.bands.iter().map(|b| b.count).collect::<Vec<_>>(), [2, 2]);
        assert_eq!(r.levels[0].luma_edge, [0., 1., 1., 0.]);
        assert!(r.levels[0].chroma_edge.iter().all(|v| v.abs() < 1e-6));
        approx(r.contrasts.mean_luminance, 0.5);
        approx(r.contrasts.rms_luminance, 0.5_f64.sqrt());
        approx(r.contrasts.rms_contrast, 0.5);
        approx(r.contrasts.mean_luma_edge, 0.5);
        sums(&r);
        let a = analyze(4, 1, &src, S, &AnalysisOptions::new(Region { x: 0, y: 0, width: 2, height: 1 })).unwrap();
        let b = analyze(4, 1, &src, S, &AnalysisOptions::new(Region { x: 2, y: 0, width: 2, height: 1 })).unwrap();
        assert_eq!(compare_regions(&a, &b).delta_luminance, 1.);
        assert_eq!(compare_regions(&a, &b).michelson_mean, 1.);
        assert_eq!(compare_regions(&a, &a).mean_oklab_distance, 0.);
    }
    #[test]
    fn near_isoluminant_chromatic_edge_distinct_from_luma() {
        // Linear Y(red 255)=.2126; green148 gives Y≈.212, visually
        // different a/b despite nearly matched luminance.
        let bytes = pixels(&[[255, 0, 0, 255], [0, 148, 0, 255]]);
        let r = analyze(2, 1, &bytes, S, &options(2, 1)).unwrap();
        let l = &r.levels[0];
        assert!(l.luma_edge[0] < 0.005, "{}", l.luma_edge[0]);
        assert!(l.chroma_edge[0] > 0.25, "{}", l.chroma_edge[0]);
        assert_eq!(l.chroma_edge[0], l.chroma_edge[1]);
        sums(&r);
    }
    #[test]
    fn alpha_explicit_and_linear_neutral_composite_premultiplied() {
        let straight = pixels(&[[255, 0, 0, 128], [0, 255, 0, 0], [0, 0, 255, 255]]);
        let premult = pixels(&[[128, 0, 0, 128], [0, 0, 0, 0], [0, 0, 255, 255]]);
        let o = options(3, 1);
        let a = analyze(3, 1, &straight, S, &o).unwrap();
        let b = analyze(3, 1, &premult, P, &o).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.included, 2);
        assert_eq!(a.contrasts.weight, 383);
        approx(a.levels[0].coverage[0], 128. / 255.);
        assert_eq!(a.levels[0].coverage[1], 0.);
        assert_eq!(a.levels[0].luma_edge, [0., 0., 0.]); // no comparison to absent middle.
        approx(a.contrasts.mean_luminance, (0.2126 * 128. + 0.0722 * 255.) / 383.);
        sums(&a);
        let mut o = o;
        o.alpha = AlphaPolicy::CompositeOnNeutral(255);
        let c = analyze(3, 1, &straight, S, &o).unwrap();
        assert_eq!(c, analyze(3, 1, &premult, P, &o).unwrap());
        assert_eq!(c.included, 3);
        assert_eq!(c.contrasts.weight, 765);
        approx(c.levels[0].luminance[0], 0.2126 * 128. / 255. + 127. / 255.);
        approx(c.levels[0].luminance[1], 1.);
        assert!(c.levels[0].coverage.iter().all(|v| *v == 1.));
        sums(&c);
        assert_eq!(analyze(1, 1, &[129, 0, 0, 128], P, &options(1, 1)), Err(AnalysisError::InvalidPremultiplication));
        assert_eq!(analyze(1, 1, &[255, 0, 0, 0], S, &options(1, 1)), Err(AnalysisError::Empty));
        let mut neutral = options(1, 1);
        neutral.alpha = AlphaPolicy::CompositeOnNeutral(128);
        let clear = analyze(1, 1, &[255, 0, 0, 0], S, &neutral).unwrap();
        assert_eq!(clear, analyze(1, 1, &[0, 255, 255, 0], S, &neutral).unwrap());
        assert_eq!(clear, analyze(1, 1, &[0, 0, 0, 0], P, &neutral).unwrap());
        approx(clear.contrasts.mean_luminance, 0.2158605001);
    }
    #[test]
    fn odd_pyramid_weights_real_source_area_and_selected_bounds() {
        let mut src = [0_u8, 0, 0, 255].repeat(9);
        src[8 * 4..8 * 4 + 4].copy_from_slice(&[255, 255, 255, 128]);
        let r = analyze(3, 3, &src, S, &options(3, 3)).unwrap();
        assert_eq!(r.levels.iter().map(|v| (v.width, v.height)).collect::<Vec<_>>(), [(3, 3), (2, 2), (1, 1)]);
        approx(r.levels[1].coverage[3], 128. / 255.);
        approx(r.levels[2].coverage[0], (8. * 255. + 128.) / (9. * 255.));
        approx(r.levels[2].luminance[0], 128. / (8. * 255. + 128.));
        sums(&r);
        let sub = Region { x: 2, y: 2, width: 1, height: 1 };
        let one = analyze(3, 3, &src, S, &AnalysisOptions::new(sub)).unwrap();
        assert_eq!(one.roi, sub);
        assert_eq!(one.histogram[255], 1);
        approx(one.contrasts.mean_luminance, 1.);
        let stale = AnalysisOptions::new(Region { x: 3, y: 2, width: 1, height: 1 });
        assert_eq!(analyze(3, 3, &src, S, &stale), Err(AnalysisError::InvalidRegion));
        let overflow = AnalysisOptions::new(Region { x: u32::MAX, y: 0, width: 2, height: 1 });
        assert_eq!(analyze(3, 3, &src, S, &overflow), Err(AnalysisError::InvalidRegion));
    }
    #[test]
    fn explicit_colour_refusal_and_bounded_inputs() {
        let src = [255, 0, 0, 255];
        for enc in [Encoding::Unsupported, Encoding::DisplayP3Rgba8] {
            assert_eq!(analyze(1, 1, &src, enc, &options(1, 1)), Err(AnalysisError::UnsupportedEncoding));
        }
        assert_eq!(analyze(2, 1, &src, S, &options(2, 1)), Err(AnalysisError::InvalidLength));
        assert_eq!(analyze(0, 1, &[], S, &options(0, 1)), Err(AnalysisError::InvalidDimensions));
        let big = [0_u8, 0, 0, 255].repeat(513);
        assert_eq!(analyze(513, 1, &big, S, &options(513, 1)), Err(AnalysisError::RegionTooLarge));
        let bounded = AnalysisOptions::new(Region { x: 1, y: 0, width: 512, height: 1 });
        assert_eq!(analyze(513, 1, &big, S, &bounded).unwrap().included, 512);
        for cuts in [vec![0.], vec![1.], vec![0.5, 0.5], vec![0.7, 0.3], vec![f32::NAN], vec![0.2; 16]] {
            let mut o = options(1, 1);
            o.bands = cuts;
            assert_eq!(analyze(1, 1, &src, S, &o), Err(AnalysisError::InvalidBands));
        }
        let mut o = options(1, 1);
        o.bands.clear();
        assert_eq!(analyze(1, 1, &src, S, &o).unwrap().bands.len(), 1);
    }
    #[test]
    fn scientific_exact_band_map_uses_unrounded_owner_and_absent_sentinel() {
        let cut = 0.2158605_f32;
        let mut o = options(3, 1);
        o.bands = vec![cut];
        let bytes = pixels(&[[128, 128, 128, 255], [129, 129, 129, 128], [200, 0, 255, 0]]);
        let r = analyze(3, 1, &bytes, S, &o).unwrap();
        assert_eq!(r.levels[0].luminance[0], cut, "display f32 rounds the actual lower-bin sample onto cutoff");
        assert!(y([decode(128. / 255.); 3]) < f64::from(cut));
        assert_eq!(r.band_indices, [0, 1, 255]);
        assert_eq!(r.bands.iter().map(|b| (b.count, b.weight)).collect::<Vec<_>>(), [(1, 255), (1, 128)]);
        for (i, b) in r.bands.iter().enumerate() {
            assert_eq!(r.band_indices.iter().filter(|&&v| usize::from(v) == i).count(), b.count as usize);
        }
        let mut composed = o;
        composed.alpha = AlphaPolicy::CompositeOnNeutral(255);
        let r = analyze(3, 1, &bytes, S, &composed).unwrap();
        assert_eq!(r.band_indices, [0, 1, 1]);
        assert_eq!(r.bands.iter().map(|b| (b.count, b.weight)).collect::<Vec<_>>(), [(1, 255), (2, 510)]);
    }
    #[test]
    fn repeated_original_source_and_quantiles_not_viewport_sampling() {
        let p = pixels(&[[255, 255, 255, 255], [0, 0, 0, 1], [0, 0, 0, 1], [0, 0, 0, 1]]);
        let r = analyze(4, 1, &p, S, &options(4, 1)).unwrap();
        assert_eq!(r.histogram[0], 3);
        assert_eq!(r.histogram_weight[0], 3);
        assert_eq!(r.quantiles, [0., 1., 1., 1., 1.]);
        sums(&r);
        // A fully black sample has defined zero Michelson against itself.
        let k = analyze(1, 1, &[0, 0, 0, 255], S, &options(1, 1)).unwrap();
        assert_eq!(compare_regions(&k, &k).michelson_mean, 0.);
        assert_eq!(compare_regions(&k, &k).delta_luminance, 0.);
    }
}
