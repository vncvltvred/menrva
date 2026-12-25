//! Analysis of oriented differences and connected numeric masses, not semantic
//! segmentation, gaze, vision simulation or individual equiluminance. All
//! coordinates and distances refer to the admitted snapshot/ROI, not visual angle.
//! Motivated by Livingstone (2014), ch7,8,10 and Palmer (1999), ch4 §§4.2–4.3,
//! ch6 §§6.1–6.3. These are independently defined image statistics.
use super::{AnalysisError, AnalysisOptions, Encoding, Node, Region, admitted_dimensions, downsample, lab, node, y};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adjacency {
    Four,
    Eight,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Joint edge admission on absolute difference in linear relative Y.
    pub near_y: f32,
    /// Nonzero minimum Euclidean distance in the Oklab a,b plane.
    pub min_chroma: f32,
    /// Width of origin-centred quantization cells in the numeric a,b plane.
    /// This is not a perceptual threshold or an inferred color category.
    pub chroma_step: f32,
    pub adjacency: Adjacency,
}
impl Default for Options {
    fn default() -> Self {
        Self { near_y: 0.01, min_chroma: 0.1, chroma_step: 0.08, adjacency: Adjacency::Four }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructureError {
    Analysis(AnalysisError),
    InvalidOptions,
}
impl From<AnalysisError> for StructureError {
    fn from(v: AnalysisError) -> Self {
        Self::Analysis(v)
    }
}
impl std::fmt::Display for StructureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Analysis(e) => write!(f, "{e}"),
            Self::InvalidOptions => f.write_str("Invalid finite structure thresholds"),
        }
    }
}
impl std::error::Error for StructureError {}

/// The axis is the direction of the difference, not the direction of an
/// implied edge tangent: X compares left→right; Y compares top→bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Axis {
    pub possible: u32,
    pub admitted: u32,
    pub positive: u32,
    pub negative: u32,
    pub equal: u32,
    /// Fraction of possible pairs with both valid, weighted by the lesser
    /// original-area coverage of the two cells. Not a probability/confidence.
    pub support: f64,
    /// Weighted signed mean of endpoint B−A relative Y.
    pub signed_mean: Option<f64>,
    /// Coverage-weighted mean squared relative Y difference, not an FFT.
    pub y_energy: Option<f64>,
    /// Coverage-weighted mean square Euclidean distance in Oklab a,b.
    pub chroma_energy: Option<f64>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub width: u32,
    pub height: u32,
    /// Nominal snapshot-pixel cell block width/height; shorter edge cells
    /// retain true area. Difference energy is per pair, not per world metre.
    pub cell_side: u32,
    pub x: Axis,
    pub y: Axis,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    Value(u8),
    Chroma(i16, i16),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mass {
    pub id: u32,
    pub category: Category,
    pub count: u32,
    /// Exact alpha-byte sum; effective full coverage=255.
    pub weight: u64,
    /// Four-neighbor grid sides bounding this component; ROI edge and absent
    /// neighbor delimit it, but do not count toward photometric contrast.
    pub perimeter: u32,
    /// Inclusive ROI-local min x,y and exclusive max x,y.
    pub bounds: [u32; 4],
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MassMap {
    /// IDs starting at 1, deterministic row-major seed order; 0 is absent.
    pub labels: Vec<u32>,
    pub masses: Vec<Mass>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NearEdges {
    /// At each ROI-local pixel, bit 1 means near-Y/right pair, bit 2 down pair.
    /// Each undirected pair occurs once. Not an individual's equiluminance.
    pub flags: Vec<u8>,
    pub x_count: u32,
    pub y_count: u32,
    /// Exact sum of lesser effective alpha byte for each marked pair.
    pub weight: u64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct StructureReport {
    pub roi: Region,
    pub levels: Vec<Scale>,
    pub value: MassMap,
    pub chroma: MassMap,
    pub near: NearEdges,
}
#[derive(Clone, Copy)]
struct Sample {
    luminance: f64,
    ab: [f64; 2],
    weight: u64,
    coverage: f64,
}
fn samples(nodes: &[Node]) -> Vec<Sample> {
    nodes
        .iter()
        .map(|&n| {
            let rgb = n.rgb();
            let [_, a, b] = lab(rgb);
            Sample {
                luminance: y(rgb),
                ab: [a, b],
                weight: n.weight,
                coverage: n.weight as f64 / (255. * f64::from(n.area)),
            }
        })
        .collect()
}
#[derive(Default)]
struct Acc {
    axis: Axis,
    weight: f64,
    signed: f64,
    y_sq: f64,
    c_sq: f64,
}
impl Acc {
    fn add(&mut self, a: Sample, b: Sample) {
        self.axis.possible += 1;
        if a.weight == 0 || b.weight == 0 {
            return;
        }
        self.axis.admitted += 1;
        let d = b.luminance - a.luminance;
        if d > 0. {
            self.axis.positive += 1;
        } else if d < 0. {
            self.axis.negative += 1;
        } else {
            self.axis.equal += 1;
        }
        let wt = a.coverage.min(b.coverage);
        self.weight += wt;
        self.signed += wt * d;
        self.y_sq += wt * d * d;
        self.c_sq += wt * chroma_sq(a, b);
    }
    fn finish(mut self) -> Axis {
        if self.axis.possible > 0 {
            self.axis.support = self.weight / f64::from(self.axis.possible);
        }
        if self.weight > 0. {
            self.axis.signed_mean = Some(self.signed / self.weight);
            self.axis.y_energy = Some(self.y_sq / self.weight);
            self.axis.chroma_energy = Some(self.c_sq / self.weight);
        }
        self.axis
    }
}
fn chroma_sq(a: Sample, b: Sample) -> f64 {
    let [x, y] = a.ab;
    let [u, v] = b.ab;
    (u - x).powi(2) + (v - y).powi(2)
}
fn edge_pairs(
    w: usize,
    h: usize,
    mut visit: impl FnMut(usize, usize, u8) -> Result<(), AnalysisError>,
) -> Result<(), AnalysisError> {
    for i in 0..w * h {
        let (x, y) = (i % w, i / w);
        if x + 1 < w {
            visit(i, i + 1, 1)?;
        }
        if y + 1 < h {
            visit(i, i + w, 2)?;
        }
    }
    Ok(())
}
fn scale(
    s: &[Sample],
    w: usize,
    h: usize,
    cell_side: u32,
    near: Option<(&mut NearEdges, &Options)>,
) -> Result<Scale, AnalysisError> {
    let mut x = Acc::default();
    let mut yy = Acc::default();
    let mut near = near;
    edge_pairs(w, h, |i, j, bit| {
        let a = *s.get(i).ok_or(AnalysisError::InvalidDimensions)?;
        let b = *s.get(j).ok_or(AnalysisError::InvalidDimensions)?;
        if bit == 1 {
            x.add(a, b);
        } else {
            yy.add(a, b);
        }
        if let Some((n, opt)) = near.as_mut()
            && a.weight > 0
            && b.weight > 0
            && (a.luminance - b.luminance).abs() <= f64::from(opt.near_y)
            && chroma_sq(a, b) >= f64::from(opt.min_chroma).powi(2)
        {
            *n.flags.get_mut(i).ok_or(AnalysisError::InvalidDimensions)? |= bit;
            if bit == 1 {
                n.x_count += 1;
            } else {
                n.y_count += 1;
            }
            n.weight += a.weight.min(b.weight);
        }
        Ok(())
    })?;
    Ok(Scale { width: w as u32, height: h as u32, cell_side, x: x.finish(), y: yy.finish() })
}
fn category(s: Sample, opt: &Options, analysis: &AnalysisOptions, chroma: bool) -> Option<Category> {
    if s.weight == 0 {
        return None;
    }
    if chroma {
        let [a, b] = s.ab.map(|v| (v / f64::from(opt.chroma_step)).round() as i16);
        Some(Category::Chroma(a, b))
    } else {
        Some(Category::Value(analysis.bands.partition_point(|v| f64::from(*v) <= s.luminance) as u8))
    }
}
const NEIGHBORS: [(isize, isize); 8] = [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)];
fn connected(
    s: &[Sample],
    w: usize,
    h: usize,
    opt: &Options,
    analysis: &AnalysisOptions,
    chroma: bool,
) -> Result<MassMap, AnalysisError> {
    let cats: Vec<_> = s.iter().copied().map(|v| category(v, opt, analysis, chroma)).collect();
    let mut labels = vec![0_u32; s.len()];
    let mut masses = Vec::new();
    let mut pending = Vec::new();
    let degree = match opt.adjacency {
        Adjacency::Four => 4,
        Adjacency::Eight => 8,
    };
    for (seed, cat) in cats.iter().copied().enumerate() {
        let Some(cat) = cat else { continue };
        if labels.get(seed).copied() != Some(0) {
            continue;
        }
        let id = masses.len() as u32 + 1;
        let mut mass =
            Mass { id, category: cat, count: 0, weight: 0, perimeter: 0, bounds: [w as u32, h as u32, 0, 0] };
        *labels.get_mut(seed).ok_or(AnalysisError::InvalidDimensions)? = id;
        pending.push(seed);
        while let Some(i) = pending.pop() {
            let (x, y) = (i % w, i / w);
            mass.count += 1;
            mass.weight += s.get(i).ok_or(AnalysisError::InvalidDimensions)?.weight;
            let [x0, y0, x1, y1] = mass.bounds;
            mass.bounds = [x0.min(x as u32), y0.min(y as u32), x1.max(x as u32 + 1), y1.max(y as u32 + 1)];
            for (k, &(dx, dy)) in NEIGHBORS.iter().take(degree).enumerate() {
                let j = x
                    .checked_add_signed(dx)
                    .zip(y.checked_add_signed(dy))
                    .filter(|&(xx, yy)| xx < w && yy < h)
                    .map(|(xx, yy)| yy * w + xx);
                let same = j.and_then(|p| cats.get(p).copied().flatten()) == Some(cat);
                if !same {
                    if k < 4 {
                        mass.perimeter += 1;
                    }
                    continue;
                }
                let j = j.ok_or(AnalysisError::InvalidDimensions)?;
                let label = labels.get_mut(j).ok_or(AnalysisError::InvalidDimensions)?;
                if *label == 0 {
                    *label = id;
                    pending.push(j);
                }
            }
        }
        masses.push(mass);
    }
    Ok(MassMap { labels, masses })
}
/// An independent opt-in study, shares the exact base input validation,
/// linear decoding and alpha coverage of the immutable aggregate owner.
/// No full-image copy, no additional implicit resampling or file/profile
/// I/O. O(N) per pyramid plus two finite connected-component scans.
pub fn analyze(
    width: u32,
    height: u32,
    rgba: &[u8],
    encoding: Encoding,
    analysis: &AnalysisOptions,
    opt: &Options,
) -> Result<StructureReport, StructureError> {
    if !opt.near_y.is_finite()
        || !(0.0..=1.0).contains(&opt.near_y)
        || !opt.min_chroma.is_finite()
        || !(0.0001..=1.).contains(&opt.min_chroma)
        || !opt.chroma_step.is_finite()
        || !(0.01..=0.5).contains(&opt.chroma_step)
    {
        return Err(StructureError::InvalidOptions);
    }
    let (sw, w, h, neutral) = admitted_dimensions(width, height, rgba, encoding, analysis)?;
    let roi = analysis.roi;
    let mut nodes = Vec::with_capacity(w * h);
    for yy in roi.y..roi.y + roi.height {
        for xx in roi.x..roi.x + roi.width {
            let at = 4 * (yy as usize * sw + xx as usize);
            let px: [u8; 4] = rgba
                .get(at..at + 4)
                .ok_or(AnalysisError::InvalidLength)?
                .try_into()
                .map_err(|_| AnalysisError::InvalidLength)?;
            nodes.push(node(px, encoding, analysis.alpha, neutral)?);
        }
    }
    if !nodes.iter().any(|n| n.weight > 0) {
        return Err(AnalysisError::Empty.into());
    }
    let first = samples(&nodes);
    let value = connected(&first, w, h, opt, analysis, false)?;
    let chroma = connected(&first, w, h, opt, analysis, true)?;
    let mut near = NearEdges { flags: vec![0; w * h], x_count: 0, y_count: 0, weight: 0 };
    let mut levels = vec![scale(&first, w, h, 1, Some((&mut near, opt)))?];
    drop(first);
    let (mut ww, mut hh, mut side) = (w, h, 1);
    while ww > 1 || hh > 1 {
        let (next, nw, nh) = downsample(&nodes, ww, hh)?;
        nodes = next;
        ww = nw;
        hh = nh;
        side *= 2;
        levels.push(scale(&samples(&nodes), ww, hh, side, None)?);
    }
    Ok(StructureReport { roi, levels, value, chroma, near })
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::scientific_analysis::{self, AlphaPolicy};
    const S: Encoding = Encoding::SrgbStraightRgba8;
    const P: Encoding = Encoding::SrgbPremultipliedRgba8;
    fn opts(w: u32, h: u32) -> AnalysisOptions {
        AnalysisOptions::new(Region { x: 0, y: 0, width: w, height: h })
    }
    fn report(w: u32, h: u32, p: &[[u8; 4]], opt: Options) -> StructureReport {
        analyze(w, h, &p.concat(), S, &opts(w, h), &opt).unwrap()
    }
    const B: [u8; 4] = [0, 0, 0, 255];
    const W: [u8; 4] = [255, 255, 255, 255];
    const E: [u8; 4] = [255, 0, 255, 0];
    #[test]
    fn scientific_structure_direction_polarity_and_scale_discriminate() {
        let vertical = [B, W, B, W].repeat(4);
        let horizontal = [B, B, B, B, W, W, W, W, B, B, B, B, W, W, W, W];
        let v = report(4, 4, &vertical, Options::default());
        let h = report(4, 4, &horizontal, Options::default());
        let a = v.levels[0];
        let b = h.levels[0];
        assert_eq!(a.x, b.y);
        assert_eq!(a.y, b.x);
        assert_eq!((a.x.possible, a.x.positive, a.x.negative, a.x.equal), (12, 8, 4, 0));
        assert_eq!(a.x.y_energy, Some(1.));
        assert_eq!(a.y.y_energy, Some(0.));
        assert_eq!(a.x.support, 1.);
        assert_eq!(v.levels[1].x.y_energy, Some(0.));
        assert_eq!(v.levels.last().unwrap().x.y_energy, None);
        let broad = report(4, 4, &[B, B, W, W].repeat(4), Options::default());
        assert_eq!(broad.levels[1].x.y_energy, Some(1.));
        assert_eq!(v.levels.iter().map(|s| s.cell_side).collect::<Vec<_>>(), [1, 2, 4]);
        let odd = report(3, 1, &[W, W, [255, 255, 255, 128]], Options::default());
        assert_eq!(odd.levels[1].width, 2);
        assert!((odd.levels[1].x.support - 128. / 255.).abs() < 1e-12);
        assert_eq!(odd.levels[1].x.y_energy, Some(0.));
        let mirror = report(4, 4, &[W, B, W, B].repeat(4), Options::default());
        assert_eq!(mirror.levels[0].x.signed_mean, a.x.signed_mean.map(|v| -v));
        assert_eq!(mirror.levels[0].x.y_energy, a.x.y_energy);
    }
    #[test]
    fn scientific_structure_joint_near_y_not_black_or_missing() {
        let r = report(5, 1, &[[255, 0, 0, 255], [0, 148, 0, 128], E, B, W], Options::default());
        assert_eq!(r.near.flags, [1, 0, 0, 0, 0]);
        assert_eq!((r.near.x_count, r.near.y_count, r.near.weight), (1, 0, 128));
        let a = r.levels[0].x;
        assert_eq!((a.possible, a.admitted), (4, 2));
        assert!((a.support - (1. + 128. / 255.) / 4.).abs() < 1e-12);
        let mut strict = Options::default();
        strict.min_chroma = 1.;
        assert_eq!(report(5, 1, &[[255, 0, 0, 255], [0, 148, 0, 128], E, B, W], strict).near.x_count, 0);
        let neutral = report(2, 1, &[B, B], Options::default());
        assert_eq!(neutral.near.flags, [0, 0]);
        assert_eq!(neutral.levels[0].x.y_energy, Some(0.));
    }
    #[test]
    fn scientific_structure_masses_connected_not_histogram_or_semantics() {
        let separated = [W, E, W, E, E, E, W, E, W];
        let bridged = [W, W, W, E, E, E, W, E, E];
        let a = report(3, 3, &separated, Options::default());
        let b = report(3, 3, &bridged, Options::default());
        assert_eq!((a.value.masses.len(), b.value.masses.len()), (4, 2));
        assert_eq!((a.chroma.masses.len(), b.chroma.masses.len()), (4, 2));
        assert_eq!(a.value.labels, [1, 0, 2, 0, 0, 0, 3, 0, 4]);
        let a_hist = scientific_analysis::analyze(3, 3, &separated.concat(), S, &opts(3, 3)).unwrap().histogram;
        let b_hist = scientific_analysis::analyze(3, 3, &bridged.concat(), S, &opts(3, 3)).unwrap().histogram;
        assert_eq!(a_hist, b_hist); // rearrangement, not mere area/count difference
        assert_eq!(b.value.masses[0].count, 3);
        assert_eq!(b.value.masses[0].perimeter, 8);
        assert_eq!(b.value.masses[0].bounds, [0, 0, 3, 1]);
        let diagonal = [W, E, E, W];
        let four = report(2, 2, &diagonal, Options::default());
        let mut o = Options::default();
        o.adjacency = Adjacency::Eight;
        let eight = report(2, 2, &diagonal, o);
        assert_eq!((four.value.masses.len(), eight.value.masses.len()), (2, 1));
        assert_eq!(eight.value.masses[0].perimeter, 8);
        let ring = [W, W, W, W, E, W, W, W, W];
        let r = report(3, 3, &ring, Options::default());
        assert_eq!(r.value.labels[4], 0);
        assert_eq!(r.value.masses[0].count, 8);
        assert_eq!(r.value.masses[0].perimeter, 16);
        let chromatic = report(2, 1, &[[255, 0, 0, 255], [0, 148, 0, 255]], Options::default());
        assert_eq!(chromatic.value.masses.len(), 1);
        assert_eq!(chromatic.chroma.masses.len(), 2);
    }
    #[test]
    fn scientific_structure_shared_alpha_roi_and_refusals() {
        let straight = [255, 0, 0, 128, 250, 0, 250, 0, 0, 0, 255, 255];
        let premult = [128, 0, 0, 128, 0, 0, 0, 0, 0, 0, 255, 255];
        let o = opts(3, 1);
        let s = Options::default();
        let a = analyze(3, 1, &straight, S, &o, &s).unwrap();
        assert_eq!(a, analyze(3, 1, &premult, P, &o, &s).unwrap());
        let mut hidden = straight;
        hidden[4..7].copy_from_slice(&[0, 255, 0]);
        assert_eq!(a, analyze(3, 1, &hidden, S, &o, &s).unwrap());
        let base = scientific_analysis::analyze(3, 1, &straight, S, &o).unwrap();
        assert_eq!(a.value.masses.iter().map(|m| m.count).sum::<u32>(), base.included);
        assert_eq!(a.chroma.masses.iter().map(|m| m.weight).sum::<u64>(), base.contrasts.weight);
        assert_eq!(a.levels[0].x.admitted, 0);
        assert_eq!(a.levels[0].x.y_energy, None);
        let mut o = o;
        o.roi = Region { x: 2, y: 0, width: 1, height: 1 };
        assert_eq!(analyze(3, 1, &straight, S, &o, &s).unwrap().value.labels, [1]);
        o.roi.x = 3;
        assert_eq!(analyze(3, 1, &straight, S, &o, &s), Err(AnalysisError::InvalidRegion.into()));
        let o = opts(3, 1);
        assert_eq!(analyze(3, 1, &straight[..8], S, &o, &s), Err(AnalysisError::InvalidLength.into()));
        assert_eq!(
            analyze(3, 1, &straight, Encoding::DisplayP3Rgba8, &o, &s),
            Err(AnalysisError::UnsupportedEncoding.into())
        );
        let mut bad = s;
        bad.near_y = f32::NAN;
        assert_eq!(analyze(3, 1, &straight, S, &o, &bad), Err(StructureError::InvalidOptions));
        let mut over = opts(1, 1);
        over.alpha = AlphaPolicy::CompositeOnNeutral(128);
        let flat = analyze(1, 1, &E, S, &over, &s).unwrap();
        assert_eq!(flat.value.masses[0].weight, 255);
        assert_eq!(analyze(1, 1, &E, S, &opts(1, 1), &s), Err(AnalysisError::Empty.into()));
        assert_eq!(
            analyze(1, 1, &[129, 0, 0, 128], P, &opts(1, 1), &s),
            Err(AnalysisError::InvalidPremultiplication.into())
        );
    }
}
