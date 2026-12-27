//! Opt-in source-colour palette extraction in Oklab.
//! The objective is frequency-weighted squared Oklab distance. The
//! representative of a fixed cluster is its actual input point nearest
//! the weighted centroid. This is not classical unsquared PAM, nor a
//! guarantee of globally optimal clustering. Inputs are straight sRGB8;
//! the desktop picture owner converts supported embedded ICCs before
//! extraction, otherwise retaining its established sRGB interpretation.
use crate::colour_models::oklab_of;
use menrva_engine::palette;
use std::collections::BTreeMap;

const MAX_EXACT: usize = 4096;
const BINS: usize = 1 << 12;
const ROUNDS: usize = 12;

#[cfg(test)]
std::thread_local! {
    static BIN_MEAN_CALLS: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

#[derive(Clone, Copy, Default)]
struct Bin {
    weight: u64,
    sum: [u64; 3],
    representative: Option<(f64, u32)>,
}
impl Bin {
    fn add(&mut self, rgb: u32) {
        self.weight = self.weight.saturating_add(1);
        for (sum, value) in self.sum.iter_mut().zip(channels(rgb)) {
            *sum = sum.saturating_add(u64::from(value));
        }
    }
    /// This exact mean is invariant throughout the second source scan.
    /// Keep the former division, not a rounded reciprocal or colour code.
    fn mean(&self) -> [f64; 3] {
        if self.weight == 0 {
            return [0.0; 3];
        }
        #[cfg(test)]
        BIN_MEAN_CALLS.with(|calls| {
            if let Some(n) = calls.get() {
                calls.set(Some(n + 1));
            }
        });
        self.sum.map(|v| v as f64 / self.weight as f64)
    }

    fn consider(&mut self, rgb: u32, mean: [f64; 3]) {
        if self.weight == 0 {
            return;
        }
        let distance = distance2(channels(rgb).map(f64::from), mean);
        if self.representative.is_none_or(|(d, c)| distance.total_cmp(&d).then(rgb.cmp(&c)).is_lt()) {
            self.representative = Some((distance, rgb));
        }
    }
}

#[derive(Clone, Copy)]
struct Point {
    rgb: u32,
    lab: [f64; 3],
    weight: u64,
}
impl Point {
    fn new(rgb: u32, weight: u64) -> Self {
        let lab = oklab_of(channels(rgb).map(|v| f32::from(v) / 255.0)).map(f64::from);
        Self { rgb, lab, weight }
    }
}

fn channels(rgb: u32) -> [u8; 3] {
    let [_, r, g, b] = rgb.to_be_bytes();
    [r, g, b]
}
fn bin(rgb: u32) -> usize {
    let [r, g, b] = channels(rgb);
    (usize::from(r >> 4) << 8) | (usize::from(g >> 4) << 4) | usize::from(b >> 4)
}
fn distance2([l, a, b]: [f64; 3], [m, c, d]: [f64; 3]) -> f64 {
    let (x, y, z) = (l - m, a - c, b - d);
    x * x + y * y + z * z
}
fn admitted(pixel: u32) -> Option<u32> {
    (pixel >> 24 > 128).then_some(pixel & 0xFF_FFFF)
}

/// The first histogram pass is complete: only the representative can
/// change below, never its bin's sums or frequency. Visit each admitted
/// RGB candidate in the original order, using the same distance and tie
/// comparator. The fixed vector is only allocated for the large path.
fn select_bin_representatives<const FIXED_MEANS: bool>(pixels: &[u32], bins: &mut [Bin]) {
    let means = FIXED_MEANS.then(|| bins.iter().map(Bin::mean).collect::<Vec<_>>());
    for rgb in pixels.iter().copied().filter_map(admitted) {
        let i = bin(rgb);
        if let Some(b) = bins.get_mut(i) {
            let mean = match &means {
                Some(means) => means[i],
                // Test-only earlier repeated division of the same weight
                // and sums. The real source and candidate scan are shared.
                None => b.mean(),
            };
            b.consider(rgb, mean);
        }
    }
}

/// Actual admitted, interpreted sRGB pixel representatives. Small colour sets remain
/// exact; large sets use a bounded source histogram and actual source
/// representative for each occupied box. No per-pixel Lab storage.
pub(crate) fn extract(pixels: &[u32], count: usize) -> Vec<u32> {
    extract_using::<true>(pixels, count)
}

fn extract_using<const FIXED_MEANS: bool>(pixels: &[u32], count: usize) -> Vec<u32> {
    let count = count.min(palette::SLOTS);
    if count == 0 {
        return Vec::new();
    }
    let mut bins = vec![Bin::default(); BINS];
    let mut exact = Some(BTreeMap::<u32, u64>::new());
    for rgb in pixels.iter().copied().filter_map(admitted) {
        if let Some(hist) = exact.as_mut() {
            let weight = hist.entry(rgb).or_default();
            *weight = weight.saturating_add(1);
            if hist.len() > MAX_EXACT {
                exact = None;
            }
        }
        if let Some(b) = bins.get_mut(bin(rgb)) {
            b.add(rgb);
        }
    }

    let mut points = match exact {
        Some(hist) => {
            if hist.len() <= count {
                let exact: Vec<u32> = hist.into_keys().collect();
                return palette::main_colours(&exact, count);
            }
            hist.into_iter().map(|(rgb, w)| Point::new(rgb, w)).collect::<Vec<_>>()
        }
        None => {
            // Nearest actual RGB in its own bounded bin, not an invented
            // average. This second pass is only taken for large histograms.
            select_bin_representatives::<FIXED_MEANS>(pixels, &mut bins);
            bins.into_iter()
                .filter_map(|b| b.representative.map(|(_, rgb)| Point::new(rgb, b.weight)))
                .collect::<Vec<_>>()
        }
    };
    points.sort_unstable_by_key(|p| p.rgb);
    let rgb = representatives(&points, count);
    // Ordinary stable native hue/numeric order, exactly these chosen
    // source colours; ≤30 unique inputs cannot enter legacy clustering.
    palette::main_colours(&rgb, count)
}

fn representatives(points: &[Point], count: usize) -> Vec<u32> {
    let count = count.min(points.len());
    if count == 0 {
        return Vec::new();
    }
    let Some((first, _)) =
        points.iter().enumerate().max_by(|(_, a), (_, b)| a.weight.cmp(&b.weight).then(b.rgb.cmp(&a.rgb)))
    else {
        return Vec::new();
    };
    let mut centres = vec![first];
    let mut nearest = vec![f64::INFINITY; points.len()];
    // Deterministic frequency-weighted farthest-error initialization.
    // A point already selected has zero cost; if distances tie, use the
    // smaller RGB and keep the selected medoids unique.
    while centres.len() < count {
        let Some(last) = centres.last().and_then(|&i| points.get(i)) else { break };
        for (d, point) in nearest.iter_mut().zip(points) {
            *d = d.min(distance2(point.lab, last.lab));
        }
        let best = points.iter().enumerate().zip(&nearest).filter(|((i, _), _)| !centres.contains(i)).max_by(
            |((_, a), da), ((_, b), db)| {
                (**da * a.weight as f64).total_cmp(&(**db * b.weight as f64)).then(b.rgb.cmp(&a.rgb))
            },
        );
        let Some(((i, _), _)) = best else { break };
        centres.push(i);
    }

    for _ in 0..ROUNDS {
        // Nearest medoid assignment and exact weighted centroid of each
        // fixed cluster. Every representative remains a real point.
        let mut accum = vec![(0u64, [0.0f64; 3]); centres.len()];
        let mut memberships = Vec::with_capacity(points.len());
        for point in points {
            let nearest = centres
                .iter()
                .enumerate()
                .filter_map(|(slot, &i)| {
                    let centre = points.get(i)?;
                    Some((slot, distance2(point.lab, centre.lab), centre.rgb))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1).then(a.2.cmp(&b.2)));
            let Some((slot, _, _)) = nearest else { break };
            memberships.push(slot);
            if let Some((weight, sum)) = accum.get_mut(slot) {
                *weight = weight.saturating_add(point.weight);
                for (s, value) in sum.iter_mut().zip(point.lab) {
                    *s += value * point.weight as f64;
                }
            }
        }
        let means: Vec<[f64; 3]> = accum.iter().map(|(w, sum)| sum.map(|s| s / (*w).max(1) as f64)).collect();
        let mut best: Vec<Option<(f64, u32, usize)>> = vec![None; centres.len()];
        for ((i, point), &slot) in points.iter().enumerate().zip(&memberships) {
            let (Some(mean), Some(current)) = (means.get(slot), best.get_mut(slot)) else { continue };
            let d = distance2(point.lab, *mean);
            if current.is_none_or(|(old, rgb, _)| d.total_cmp(&old).then(point.rgb.cmp(&rgb)).is_lt()) {
                *current = Some((d, point.rgb, i));
            }
        }
        let next: Vec<usize> = centres.iter().zip(best).map(|(&old, new)| new.map_or(old, |(_, _, i)| i)).collect();
        if next == centres {
            break;
        }
        centres = next;
    }
    centres.into_iter().filter_map(|i| points.get(i).map(|p| p.rgb)).collect()
}

#[cfg(test)]
mod bin_mean_tests;

#[cfg(test)]
mod tests {
    use super::*;
    fn objective(pixels: &[u32], colours: &[u32]) -> f64 {
        let medoids: Vec<_> = colours.iter().map(|&p| Point::new(p, 1).lab).collect();
        pixels
            .iter()
            .copied()
            .filter_map(admitted)
            .map(|rgb| {
                let lab = Point::new(rgb, 1).lab;
                medoids.iter().map(|&c| distance2(c, lab)).fold(f64::INFINITY, f64::min)
            })
            .sum()
    }
    #[test]
    fn exact_visible_colours_and_alpha_legacy_boundary() {
        let pixels = [0xFF_102030, 0x81_F0E0D0, 0x80_00FF00, 0x00_FFFFFF, 0xFF_102030];
        assert_eq!(extract(&pixels, 30), palette::main_colours(&[0x102030, 0xF0E0D0], 30));
        assert!(extract(&[0x00FFFFFF, 0x80FF0000], 30).is_empty());
        assert!(extract(&pixels, 0).is_empty());
    }
    #[test]
    fn frequency_weighted_actual_medoid_retains_perceptually_separate_rare_colour() {
        // Source-only warm cluster of 31 high-frequency neighbours and a
        // single distant blue. Legacy frequency truncation discards blue.
        let mut pixels = Vec::new();
        for b in 0..31 {
            pixels.extend(std::iter::repeat_n(0xFF_CC2000 | b, 10));
        }
        pixels.push(0xFF_0010EE);
        let opaque = pixels.iter().map(|v| v & 0xFF_FFFF).collect::<Vec<_>>();
        let legacy = palette::main_colours(&opaque, 30);
        let result = extract(&pixels, 30);
        assert!(!legacy.contains(&0x0010EE));
        assert!(result.contains(&0x0010EE));
        assert_eq!(result.len(), 30);
        assert!(result.iter().all(|c| opaque.contains(c)));
        assert!(objective(&pixels, &result) < objective(&pixels, &legacy));
        pixels.reverse();
        assert_eq!(extract(&pixels, 30), result);
    }
    #[test]
    fn large_histogram_is_bounded_exact_source_and_order_independent() {
        let mut pixels = Vec::new();
        for r in 0..17 {
            for g in 0..17 {
                for b in 0..17 {
                    pixels.push(0xFF000000 | (r * 15) << 16 | (g * 15) << 8 | b * 15);
                }
            }
        }
        assert!(pixels.len() > MAX_EXACT);
        let result = extract(&pixels, usize::MAX);
        assert_eq!(result.len(), 30);
        assert!(result.iter().all(|&c| pixels.contains(&(0xFF000000 | c))));
        pixels.reverse();
        assert_eq!(extract(&pixels, 30), result);
    }
}
