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
    // Actual bitmap words examined, set-bit weight reads, dense weight reads.
    static SPARSE_ENTRY_WORK: std::cell::Cell<Option<[usize; 3]>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn note_sparse_entry_work(kind: usize) {
    SPARSE_ENTRY_WORK.with(|work| {
        if let Some(mut counts) = work.get() {
            counts[kind] += 1;
            work.set(Some(counts));
        }
    });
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
    /// Sparse refinement already has exact per-RGB frequencies. The
    /// weighted sum has the same saturating integer semantics as adding
    /// each pixel, without expanding its frequency into repeated visits.
    fn add_weighted(&mut self, rgb: u32, weight: u64) {
        self.weight = self.weight.saturating_add(weight);
        for (sum, value) in self.sum.iter_mut().zip(channels(rgb)) {
            *sum = sum.saturating_add(u64::from(value).saturating_mul(weight));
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
            // The optional cache follows the same order as bins. Without
            // a cached mean the original division is always available.
            let mean = means.as_ref().and_then(|m| m.get(i)).copied().unwrap_or_else(|| b.mean());
            b.consider(rgb, mean);
        }
    }
}

/// The 4-bit bins can be too coarse to provide the requested slots:
/// 4096 distinct RGB codes fit in one box. Recover exact counts only
/// for the exceptional sparse, underoccupied parent boxes. A requested
/// palette has at most 30 slots, so there are at most 29 × 4096 counters.
struct SparseColours {
    parents: Vec<usize>,
    counts: Vec<u64>,
    /// One bit per exact low-bin candidate, once it receives its first
    /// admitted pixel. Dense rows retain the former contiguous counter scan.
    occupied: Vec<u64>,
    unique: [u16; palette::SLOTS],
}

const LOW_WORD_BITS: usize = u64::BITS as usize;
const LOW_WORDS: usize = BINS / LOW_WORD_BITS;
// Only choose bitmap traversal when it avoids a substantial number of
// counter reads. This is a work-count policy, not a measured latency cutoff.
const BITMAP_DENSE_AT: usize = BINS / 2;
// The underoccupied path can have at most palette::SLOTS-1 parents, so
// the temporary coarse-bin lookup needs only a byte (MAX is unassigned).
const _: () = assert!(palette::SLOTS <= u8::MAX as usize);

fn low_bin(rgb: u32) -> usize {
    let [r, g, b] = channels(rgb);
    (usize::from(r & 15) << 8) | (usize::from(g & 15) << 4) | usize::from(b & 15)
}
fn full_rgb(parent: usize, low: usize) -> u32 {
    let r = ((parent >> 8) & 15) * 16 + ((low >> 8) & 15);
    let g = ((parent >> 4) & 15) * 16 + ((low >> 4) & 15);
    let b = (parent & 15) * 16 + (low & 15);
    ((r << 16) | (g << 8) | b) as u32
}
impl SparseColours {
    fn collect(pixels: &[u32], bins: &[Bin], count: usize) -> Option<Self> {
        let parents: Vec<usize> = bins.iter().enumerate().filter_map(|(i, b)| (b.weight != 0).then_some(i)).collect();
        if parents.len() >= count || count > palette::SLOTS {
            return None;
        }
        let mut lookup = [u8::MAX; BINS];
        for (slot, &parent) in parents.iter().enumerate() {
            *lookup.get_mut(parent)? = u8::try_from(slot).ok()?;
        }
        let mut counts = vec![0u64; parents.len() * BINS];
        let mut occupied = vec![0u64; parents.len() * LOW_WORDS];
        let mut unique = [0u16; palette::SLOTS];
        for rgb in pixels.iter().copied().filter_map(admitted) {
            // The complete first pass supplied the occupied parent list.
            let parent = usize::from(*lookup.get(bin(rgb))?);
            let low = low_bin(rgb);
            let weight = counts.get_mut(parent * BINS + low)?;
            if *weight == 0 {
                *occupied.get_mut(parent * LOW_WORDS + low / LOW_WORD_BITS)? |= 1u64 << (low % LOW_WORD_BITS);
                *unique.get_mut(parent)? += 1; // at most 4096 distinct low codes
            }
            *weight = weight.saturating_add(1);
        }
        Some(Self { parents, counts, occupied, unique })
    }

    fn entries(&self) -> impl Iterator<Item = Option<(u32, u64)>> + '_ {
        self.counts
            .as_chunks::<BINS>()
            .0
            .iter()
            .zip(self.parents.iter().copied())
            .zip(self.occupied.as_chunks::<LOW_WORDS>().0.iter())
            .zip(self.unique.iter().copied())
            .flat_map(|(((counts, parent), occupied), unique)| {
                // Only one path visits storage for this parent. Both use
                // the previous ascending low-bin order, and parents are
                // still in ascending coarse-bin order.
                let (words, dense): (&[u64], &[u64]) =
                    if usize::from(unique) <= BITMAP_DENSE_AT { (occupied, &[]) } else { (&[], counts) };
                let bitmap = words
                    .iter()
                    .copied()
                    .enumerate()
                    .flat_map(|(word, mut bits)| {
                        #[cfg(test)]
                        note_sparse_entry_work(0);
                        std::iter::from_fn(move || {
                            if bits == 0 {
                                return None;
                            }
                            let bit = bits.trailing_zeros() as usize;
                            bits &= bits - 1;
                            Some(word * LOW_WORD_BITS + bit)
                        })
                    })
                    .map(move |low| {
                        #[cfg(test)]
                        note_sparse_entry_work(1);
                        counts.get(low).map(|&weight| (full_rgb(parent, low), weight))
                    });
                let linear = dense
                    .iter()
                    .copied()
                    .enumerate()
                    .filter(|&(_, weight)| {
                        #[cfg(test)]
                        note_sparse_entry_work(2);
                        weight != 0
                    })
                    .map(move |(low, weight)| Some((full_rgb(parent, low), weight)));
                bitmap.chain(linear)
            })
    }
}
/// Retain high channel bits, successively splitting each occupied box
/// into at most eight finer boxes. Stop at the FIRST density with enough
/// real candidate boxes; all prior levels have fewer than count, so at
/// most 8*(count-1) boxes are ever constructed. No per-pixel Oklab array.
fn refined_key(rgb: u32, shift: u32) -> u32 {
    let mask = (0xffu32 << shift) & 255;
    rgb & (mask << 16 | mask << 8 | mask)
}
fn sparse_refined_points(pixels: &[u32], bins: &[Bin], count: usize) -> Vec<Point> {
    let Some(exact) = SparseColours::collect(pixels, bins, count) else { return Vec::new() };
    for shift in (0..=3).rev() {
        let mut groups = BTreeMap::<u32, (Bin, [f64; 3])>::new();
        for entry in exact.entries() {
            let Some((rgb, weight)) = entry else { return Vec::new() };
            groups.entry(refined_key(rgb, shift)).or_default().0.add_weighted(rgb, weight);
        }
        debug_assert!(groups.len() <= 8 * (count - 1));
        if groups.len() < count && shift != 0 {
            continue;
        }
        for (bin, mean) in groups.values_mut() {
            *mean = bin.mean();
        }
        for entry in exact.entries() {
            let Some((rgb, _)) = entry else { return Vec::new() };
            let Some((b, mean)) = groups.get_mut(&refined_key(rgb, shift)) else { return Vec::new() };
            b.consider(rgb, *mean);
        }
        // At the exact final resolution, the actual overflow histogram
        // has more than MAX_EXACT unique codes and necessarily enough
        // distinct points. Representatives always belong to their own box.
        debug_assert!(groups.len() >= count);
        return groups
            .into_values()
            .filter_map(|(b, _)| b.representative.map(|(_, rgb)| Point::new(rgb, b.weight)))
            .collect();
    }
    Vec::new()
}

/// Actual admitted, interpreted sRGB pixel representatives. Small sets
/// are exact; large sets use bounded histograms of actual sources,
/// refining only underoccupied boxes. No per-pixel Lab storage.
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
        None if bins.iter().filter(|b| b.weight != 0).take(count).count() < count => {
            sparse_refined_points(pixels, &bins, count)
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
    fn sparse_source() -> Vec<u32> {
        let mut pixels = Vec::new();
        for r in 0x60..=0x6fu32 {
            for g in 0x80..=0x8fu32 {
                for b in 0x90..=0x9fu32 {
                    let alpha = if (r + g + b) % 2 == 0 { 0xff } else { 0x81 };
                    pixels
                        .extend(std::iter::repeat_n(alpha << 24 | r << 16 | g << 8 | b, 1 + (r + g + b) as usize % 3));
                }
            }
        }
        pixels.extend([0xff_cc0000, 0x80_cc0001, 0x00_123456]);
        pixels
    }
    fn coarse_bins(pixels: &[u32]) -> Vec<Bin> {
        let mut bins = vec![Bin::default(); BINS];
        for rgb in pixels.iter().copied().filter_map(admitted) {
            bins[bin(rgb)].add(rgb);
        }
        bins
    }
    fn counted_sparse_entries<T>(run: impl FnOnce() -> T) -> (T, [usize; 3]) {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                SPARSE_ENTRY_WORK.with(|work| work.set(None));
            }
        }
        SPARSE_ENTRY_WORK.with(|work| {
            assert!(work.get().is_none());
            work.set(Some([0; 3]));
        });
        let _reset = Reset;
        let value = run();
        let work = SPARSE_ENTRY_WORK.with(|work| work.get().unwrap());
        (value, work)
    }

    /// The literal earlier contiguous low-counter iterator and its probes.
    fn legacy_sparse_entries(exact: &SparseColours) -> (Vec<(u32, u64)>, usize) {
        let mut visits = 0;
        let mut entries = Vec::new();
        for (counts, &parent) in exact.counts.as_chunks::<BINS>().0.iter().zip(&exact.parents) {
            for (low, &weight) in counts.iter().enumerate() {
                visits += 1;
                if weight != 0 {
                    entries.push((full_rgb(parent, low), weight));
                }
            }
        }
        (entries, visits)
    }

    /// Same literal first-density stop, weighted means and source-candidate
    /// comparator, driven by the former complete ordered counter scan.
    fn legacy_sparse_points(entries: &[(u32, u64)], count: usize) -> Vec<Point> {
        for shift in (0..=3).rev() {
            let mut groups = BTreeMap::<u32, (Bin, [f64; 3])>::new();
            for &(rgb, weight) in entries {
                groups.entry(refined_key(rgb, shift)).or_default().0.add_weighted(rgb, weight);
            }
            if groups.len() < count && shift != 0 {
                continue;
            }
            for (bin, mean) in groups.values_mut() {
                *mean = bin.mean();
            }
            for &(rgb, _) in entries {
                let (b, mean) = groups.get_mut(&refined_key(rgb, shift)).unwrap();
                b.consider(rgb, *mean);
            }
            return groups
                .into_values()
                .filter_map(|(b, _)| b.representative.map(|(_, rgb)| Point::new(rgb, b.weight)))
                .collect();
        }
        panic!("legacy refinement exhausted the RGB levels")
    }

    #[test]
    fn sparse_histogram_refuses_mismatched_parents_without_a_partial_palette() {
        let pixels = [0xff000000, 0xffffffff];
        let partial = coarse_bins(&[pixels[0]]);
        assert!(SparseColours::collect(&pixels, &partial, 2).is_none());
        assert!(sparse_refined_points(&pixels, &partial, 2).is_empty());
        let bins = coarse_bins(&pixels);
        assert!(SparseColours::collect(&pixels, &bins, 2).is_none());
        assert!(SparseColours::collect(&pixels, &bins, palette::SLOTS + 1).is_none());
    }

    #[test]
    fn native_perceptual_sparse_candidate_occupancy_keeps_exact_dense_order_and_bounds_work() {
        let count = palette::SLOTS;
        assert_eq!(LOW_WORDS, 64);
        let sparse = (0..29).map(|n| ((n * 137 + 13) & (BINS - 1), 143)).collect::<Vec<_>>();
        // Both sides of the adaptive threshold occur in this mixed fixture,
        // in addition to one fully dense and one almost empty parent.
        let mixed = vec![(0xabc, BINS), (0x123, 1), (0x456, BITMAP_DENSE_AT), (0x789, BITMAP_DENSE_AT + 1)];
        let dense = vec![(0x021, BINS), (0xfed, BINS)];
        for (case, parents) in [("sparse", sparse), ("mixed", mixed), ("dense", dense)] {
            let mut pixels = Vec::new();
            for &(parent, unique) in &parents {
                for k in 0..unique {
                    // An odd permutation reaches every bit position, spans
                    // zero and nonzero words, and makes original input order
                    // deliberately unlike the required low-bin order.
                    let low = (k * 2053 + 63) & (BINS - 1);
                    let rgb = full_rgb(parent, low);
                    let alpha = if k % 2 == 0 { 0x81_000000 } else { 0xff_000000 };
                    pixels.extend(std::iter::repeat_n(alpha | rgb, 1 + k % 3));
                }
                // Both excluded alphas must not create an occupied bit or
                // change a real candidate's weight, even within a parent.
                pixels.extend([0x80_000000 | full_rgb(parent, 64), full_rgb(parent, 1023)]);
            }
            pixels.extend([0x80_ffffff, 0x00_abcdef]);
            let original = pixels.clone();
            let bins = coarse_bins(&pixels);
            let hist = SparseColours::collect(&pixels, &bins, count).unwrap();
            let mut direct = BTreeMap::<u32, u64>::new();
            for rgb in pixels.iter().copied().filter_map(admitted) {
                *direct.entry(rgb).or_default() += 1;
            }
            assert!(direct.len() > MAX_EXACT && parents.len() < count);
            let mut independent = direct.iter().map(|(&rgb, &w)| (rgb, w)).collect::<Vec<_>>();
            independent.sort_unstable_by_key(|&(rgb, _)| (bin(rgb), low_bin(rgb)));
            let (former, probes) = legacy_sparse_entries(&hist);
            let (entries, work) = counted_sparse_entries(|| hist.entries().collect::<Option<Vec<_>>>().unwrap());
            assert_eq!(entries, former, "{case}");
            assert_eq!(entries, independent, "{case}");
            assert_eq!(probes, parents.len() * BINS);
            assert_eq!(hist.counts.len(), parents.len() * BINS);
            assert_eq!(hist.occupied.len(), parents.len() * LOW_WORDS);
            assert!(hist.occupied.len() * std::mem::size_of::<u64>() <= (palette::SLOTS - 1) * 512);
            assert_eq!(hist.unique.iter().map(|&n| usize::from(n)).sum::<usize>(), direct.len());

            let (mut words, mut sparse_reads, mut dense_reads) = (0, 0, 0);
            for &(_, unique) in &parents {
                if unique <= BITMAP_DENSE_AT {
                    words += LOW_WORDS;
                    sparse_reads += unique;
                } else {
                    dense_reads += BINS;
                }
            }
            assert_eq!(work, [words, sparse_reads, dense_reads], "{case}");
            if case == "dense" {
                assert_eq!(work, [0, 0, probes]);
            } else {
                assert!(words + sparse_reads + dense_reads < probes);
            }
            if case == "sparse" {
                assert_eq!(probes, 118_784);
                assert_eq!(words + sparse_reads, 6003);
            }

            let mut reference = legacy_sparse_points(&former, count);
            let (points, total) = counted_sparse_entries(|| sparse_refined_points(&pixels, &bins, count));
            let bits = |points: &[Point]| {
                points.iter().map(|p| (p.rgb, p.weight, p.lab.map(f64::to_bits))).collect::<Vec<_>>()
            };
            assert_eq!(bits(&points), bits(&reference), "{case}");
            let level = (0..=3)
                .rev()
                .find(|&shift| {
                    direct.keys().map(|&rgb| refined_key(rgb, shift)).collect::<std::collections::BTreeSet<_>>().len()
                        >= count
                })
                .unwrap();
            let passes = 5 - level as usize; // one per level plus final representative scan
            assert_eq!(total, work.map(|n| n * passes));
            reference.sort_unstable_by_key(|p| p.rgb);
            let expected = palette::main_colours(&representatives(&reference, count), count);
            assert_eq!(extract(&pixels, count), expected);
            assert_eq!(expected.len(), count);
            assert!(expected.iter().all(|rgb| direct.contains_key(rgb)));
            assert_eq!(pixels, original);
            pixels.reverse();
            let reversed = SparseColours::collect(&pixels, &coarse_bins(&pixels), count).unwrap();
            assert_eq!(reversed.entries().collect::<Option<Vec<_>>>().unwrap(), independent);
            assert_eq!(extract(&pixels, count), expected);
            pixels.rotate_left(137);
            assert_eq!(extract(&pixels, count), expected);
        }

        // A deliberate equal-distance source pair in one sparsely occupied
        // parent. The midpoint exists only below the admitted alpha cut.
        let low = full_rgb(0x123, 0);
        let middle = full_rgb(0x123, 1);
        let high = full_rgb(0x123, 2);
        let mut tie = (0..BINS).map(|k| 0xff_000000 | full_rgb(0xabc, k)).collect::<Vec<_>>();
        tie.extend([0x81_000000 | high, 0x80_000000 | middle, 0xff_000000 | low, middle]);
        let bins = coarse_bins(&tie);
        let points = sparse_refined_points(&tie, &bins, count);
        let chosen = points.iter().find(|p| bin(p.rgb) == 0x123).unwrap();
        assert_eq!((chosen.rgb, chosen.weight), (low, 2));
        let before = extract(&tie, count);
        tie.reverse();
        assert_eq!(extract(&tie, count), before);
        assert!(before.iter().all(|&rgb| rgb != middle));
    }

    #[test]
    fn sparse_large_perceptual_palette_refines_minimally_and_retains_real_frequency_candidates() {
        let mut pixels = sparse_source();
        let input = pixels.iter().copied().filter_map(admitted).collect::<Vec<_>>();
        let unique = input.iter().copied().collect::<std::collections::BTreeSet<_>>();
        assert_eq!(unique.len(), MAX_EXACT + 1);
        let bins = coarse_bins(&pixels);
        assert_eq!(bins.iter().filter(|b| b.weight != 0).count(), 2);
        // Demonstrate the actual old path collapse, not a synthetic flag.
        let mut old = bins.clone();
        select_bin_representatives::<true>(&pixels, &mut old);
        let old =
            old.iter().filter_map(|b| b.representative.map(|(_, rgb)| Point::new(rgb, b.weight))).collect::<Vec<_>>();
        assert_eq!(representatives(&old, 30).len(), 2);
        let exact = SparseColours::collect(&pixels, &bins, 30).unwrap();
        assert_eq!(exact.counts.len(), 2 * BINS);
        let recovered: BTreeMap<u32, u64> = exact.entries().collect::<Option<_>>().unwrap();
        let mut direct = BTreeMap::<u32, u64>::new();
        for &rgb in &input {
            *direct.entry(rgb).or_default() += 1;
        }
        assert_eq!(recovered, direct);
        let points = sparse_refined_points(&pixels, &bins, 30);
        let first_level = unique.iter().map(|&rgb| rgb & 0xF8F8F8).collect::<std::collections::BTreeSet<_>>();
        assert_eq!(first_level.len(), 9);
        // Direct independent per-pixel grouping with literal 6-bit mask.
        // This deliberately bypasses the packed sparse histogram and
        // weighted accumulation route under test.
        let mut groups = BTreeMap::<u32, Vec<u32>>::new();
        for &rgb in &input {
            groups.entry(rgb & 0xFCFCFC).or_default().push(rgb);
        }
        assert_eq!(groups.len(), 65);
        assert_eq!(points.len(), groups.len());
        assert_eq!(points.iter().map(|p| p.weight).sum::<u64>(), input.len() as u64);
        for p in &points {
            let source = &groups[&(p.rgb & 0xFCFCFC)];
            let mut sum = [0u64; 3];
            for &rgb in source {
                for (i, n) in [(rgb >> 16) & 255, (rgb >> 8) & 255, rgb & 255].into_iter().enumerate() {
                    sum[i] += u64::from(n);
                }
            }
            let mean = sum.map(|v| v as f64 / source.len() as f64);
            let nearest = source
                .iter()
                .copied()
                .min_by(|&a, &b| {
                    let metric = |rgb: u32| {
                        let [r, g, b] = [(rgb >> 16) & 255, (rgb >> 8) & 255, rgb & 255].map(f64::from);
                        let [x, y, z] = mean;
                        (r - x) * (r - x) + (g - y) * (g - y) + (b - z) * (b - z)
                    };
                    metric(a).total_cmp(&metric(b)).then(a.cmp(&b))
                })
                .unwrap();
            assert_eq!((p.rgb, p.weight), (nearest, source.len() as u64));
        }
        let selected = extract(&pixels, 30);
        assert_eq!(selected.len(), 30);
        assert_eq!(selected.iter().copied().collect::<std::collections::BTreeSet<_>>().len(), 30);
        assert!(selected.iter().all(|c| unique.contains(c)));
        assert!(!selected.contains(&0xcc0001) && !selected.contains(&0x123456));
        pixels.reverse();
        assert_eq!(extract(&pixels, 30), selected);
        pixels.rotate_left(137);
        assert_eq!(extract(&pixels, 30), selected);
        // A two-slot request already has sufficient coarse boxes, so
        // preserve the exact original representatives/order there.
        assert_eq!(extract(&pixels, 2), palette::main_colours(&representatives(&old, 2), 2));
        eprintln!("NATIVE SPARSE PERCEPTUAL PALETTE 2 TO 65 CANDIDATES AND 30 SOURCE SWATCHES EXECUTED");
    }
    #[test]
    fn native_sparse_perceptual_palette_owner_persists_thirty_actual_swatches() {
        let path = std::env::temp_dir().join(format!(
            "menrva-sparse-palette-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
                let mut lock = self.0.as_os_str().to_os_string();
                lock.push(".lock");
                let _ = std::fs::remove_file(lock);
            }
        }
        let _scratch = Scratch(path.clone());
        let name = path.to_string_lossy().into_owned();
        let owner = crate::Palettes::open(name.clone());
        owner.choose_default(1);
        let before = owner.list();
        let source = sparse_source();
        assert!(owner.add_from_pixels_perceptual(&source));
        let kept = owner.list();
        assert_eq!(&kept[..before.len()], before.as_slice());
        assert_eq!(kept.len(), before.len() + 1);
        let values = kept.last().unwrap().colors.iter().flatten().copied().collect::<Vec<_>>();
        assert_eq!(values, extract(&source, 30));
        assert_eq!(values.len(), 30);
        assert_eq!(owner.default_palette(), 1);
        assert!(owner.take_failure().is_none());
        drop(owner);
        let reopened = crate::Palettes::open(name);
        assert_eq!(reopened.list(), kept);
        assert_eq!(reopened.default_palette(), 1);
    }
    #[test]
    fn large_histogram_is_bounded_exact_source_and_order_independent() {
        let mut pixels = Vec::new();
        for r in 0..17 {
            for g in 0..17 {
                for b in 0..17 {
                    pixels.push(0xFF000000 | (r * 15) << 16 | (g * 15) << 8 | (b * 15));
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
