//! Same-artifact former repeated base Lab versus one shared traversal.
//! The scientific formula, f64 row-major mean and exact f32 report stay
//! identical. Count actual transforms separately from test timings.
use super::*;
use std::hint::black_box;
use std::time::{Duration, Instant};

fn counted<R>(run: impl FnOnce() -> R) -> (R, usize) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            LAB_CALLS.with(|n| n.set(None));
        }
    }
    LAB_CALLS.with(|n| {
        assert!(n.get().is_none());
        n.set(Some(0));
    });
    let _reset = Reset;
    let result = run();
    let count = LAB_CALLS.with(|n| n.get().unwrap());
    (result, count)
}

fn contrast_bits(c: Contrast) -> [u32; 10] {
    [
        c.mean_luminance,
        c.min_luminance,
        c.max_luminance,
        c.rms_luminance,
        c.rms_contrast,
        c.mean_luma_edge,
        c.mean_chroma_edge,
        c.mean_oklab[0],
        c.mean_oklab[1],
        c.mean_oklab[2],
    ]
    .map(f32::to_bits)
}
fn float_bits(a: &[f32], b: &[f32]) {
    assert_eq!(a.len(), b.len());
    assert!(a.iter().zip(b).all(|(a, b)| a.to_bits() == b.to_bits()));
}
fn exact_report(a: &Report, b: &Report) {
    assert_eq!(a, b);
    assert_eq!(contrast_bits(a.contrasts), contrast_bits(b.contrasts));
    float_bits(&a.quantiles, &b.quantiles);
    for (a, b) in a.bands.iter().zip(&b.bands) {
        assert_eq!([a.lower.to_bits(), a.upper.to_bits()], [b.lower.to_bits(), b.upper.to_bits()]);
    }
    for (a, b) in a.levels.iter().zip(&b.levels) {
        float_bits(&a.luminance, &b.luminance);
        float_bits(&a.coverage, &b.coverage);
        float_bits(&a.luma_edge, &b.luma_edge);
        float_bits(&a.chroma_edge, &b.chroma_edge);
    }
}
fn input(w: u32, h: u32, encoding: Encoding, opaque: bool) -> Vec<u8> {
    (0..w * h)
        .flat_map(|i| {
            let a = if opaque { 255 } else { [0, 1, 17, 127, 128, 191, 254, 255][(i % 8) as usize] };
            let rgb = [(i * 29 + i / 7 * 11) as u8, (i * 47 + i / 5 * 43) as u8, (i * 97 + i / 3 * 7) as u8];
            let [r, g, b] = if encoding == Encoding::SrgbPremultipliedRgba8 {
                rgb.map(|v| ((u16::from(v) * u16::from(a) + 127) / 255) as u8)
            } else {
                rgb
            };
            [r, g, b, a]
        })
        .collect()
}
fn fixture(w: u32, h: u32, bytes: &[u8], encoding: Encoding, options: &AnalysisOptions) -> (usize, usize) {
    let (a, new) = counted(|| analyze(w, h, bytes, encoding, options).unwrap());
    let (b, old) = counted(|| analyze_using::<false>(w, h, bytes, encoding, options).unwrap());
    exact_report(&a, &b);
    let rendered_nodes = a.levels.iter().map(|level| level.luminance.len()).sum::<usize>();
    assert_eq!(new, rendered_nodes);
    assert_eq!(old, new + a.included as usize);

    let (summary, new_summary) = counted(|| analyze_summary(w, h, bytes, encoding, options).unwrap());
    let (reference, old_summary) = counted(|| analyze_summary_using::<false>(w, h, bytes, encoding, options).unwrap());
    assert_eq!(summary, reference);
    assert_eq!(summary.included, a.included);
    assert_eq!(contrast_bits(summary.contrasts), contrast_bits(reference.contrasts));
    assert_eq!(contrast_bits(summary.contrasts), contrast_bits(a.contrasts));
    assert_eq!(new_summary, options.roi.width as usize * options.roi.height as usize);
    assert_eq!(old_summary, new_summary + a.included as usize);
    (new + new_summary, old + old_summary)
}

#[test]
fn scientific_base_lab_one_traversal_bitwise_report_and_summary() {
    let (w, h) = (37, 29);
    let mut work = (0, 0);
    for encoding in [Encoding::SrgbStraightRgba8, Encoding::SrgbPremultipliedRgba8] {
        for opaque in [false, true] {
            let bytes = input(w, h, encoding, opaque);
            let saved = bytes.clone();
            for alpha in [
                AlphaPolicy::ExcludeTransparent,
                AlphaPolicy::CompositeOnNeutral(0),
                AlphaPolicy::CompositeOnNeutral(127),
                AlphaPolicy::CompositeOnNeutral(255),
            ] {
                for roi in [
                    Region { x: 0, y: 0, width: w, height: h },
                    Region { x: 3, y: 2, width: 17, height: 13 },
                    Region { x: 7, y: 6, width: 1, height: 11 },
                    Region { x: 8, y: 9, width: 13, height: 1 },
                    Region { x: 1, y: 0, width: 1, height: 1 },
                ] {
                    for bands in [vec![], vec![0.01, 0.2, 0.4, 0.449, 0.8, 0.99]] {
                        let mut opt = AnalysisOptions::new(roi);
                        opt.alpha = alpha;
                        opt.bands = bands;
                        let (a, b) = fixture(w, h, &bytes, encoding, &opt);
                        work.0 += a;
                        work.1 += b;
                    }
                }
            }
            assert_eq!(bytes, saved);
        }
    }
    // Matched near-isoluminant chromatic edge and explicit incomplete
    // coverage: no substitution of f32 luminance or edge values for mean.
    let bytes = [255, 0, 0, 255, 0, 148, 0, 255, 0, 0, 255, 0, 0, 0, 100, 128];
    let opt = AnalysisOptions::new(Region { x: 0, y: 0, width: 4, height: 1 });
    fixture(4, 1, &bytes, Encoding::SrgbStraightRgba8, &opt);
    let report = analyze(4, 1, &bytes, Encoding::SrgbStraightRgba8, &opt).unwrap();
    assert!(report.levels[0].luma_edge[0] < 0.005 && report.levels[0].chroma_edge[0] > 0.25);
    assert_eq!(report.levels[0].luma_edge[2], 0.);
    assert!(work.0 < work.1);
    eprintln!(
        "SCIENTIFIC BASE LAB transforms in 160 same-artifact report/summary pairs: fused {}, former {}",
        work.0, work.1
    );
}

fn with_first_level_allocation<R>(run: impl FnOnce() -> R) -> (R, FirstLevelAllocation) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            FIRST_LEVEL_ALLOCATION.with(|probe| probe.set(None));
        }
    }
    FIRST_LEVEL_ALLOCATION.with(|probe| {
        assert!(probe.get().is_none());
        probe.set(Some(FirstLevelAllocation::default()));
    });
    let _reset = Reset;
    let value = run();
    let measured = FIRST_LEVEL_ALLOCATION.with(|probe| probe.get().unwrap());
    (value, measured)
}

#[test]
fn scientific_quantile_owner_released_before_full_resolution_level_arrays() {
    fn compare(w: u32, h: u32, encoding: Encoding, opaque: bool, alpha: AlphaPolicy) {
        let bytes = input(w, h, encoding, opaque);
        let mut options = AnalysisOptions::new(Region { x: 0, y: 0, width: w, height: h });
        options.alpha = alpha;
        let saved = bytes.clone();
        let (new, before_level) = with_first_level_allocation(|| analyze(w, h, &bytes, encoding, &options).unwrap());
        let (old, old_overlap) = with_first_level_allocation(|| {
            analyze_with_quantile_release::<true, false>(w, h, &bytes, encoding, &options).unwrap()
        });
        // Same actual fused computation in both, including every exact f32 bit,
        // band index, rank, alpha weighting, edge and pyramid level.
        exact_report(&new, &old);
        assert_eq!(bytes, saved);
        let cells = (w * h) as usize;
        assert!(before_level.quantile_allocated >= cells * std::mem::size_of::<(f64, u64)>());
        assert_eq!(before_level.quantile_allocated, old_overlap.quantile_allocated);
        assert_eq!(before_level.quantile_live, 0);
        assert_eq!(old_overlap.quantile_live, old_overlap.quantile_allocated);
        assert_eq!(before_level.retained_report_owners, old_overlap.retained_report_owners);
        assert_eq!(before_level.level_arrays, old_overlap.level_arrays);
        assert!(
            before_level.level_arrays >= cells * (4 * std::mem::size_of::<f32>() + std::mem::size_of::<[f64; 2]>())
        );
        let first_level_bytes = |a: FirstLevelAllocation| a.quantile_live + a.retained_report_owners + a.level_arrays;
        assert_eq!(first_level_bytes(old_overlap) - first_level_bytes(before_level), before_level.quantile_allocated);
        if (w, h) == (512, 512) {
            assert_eq!(new.included, 512 * 512);
            assert_eq!(std::mem::size_of::<(f64, u64)>(), 16);
            assert!(before_level.quantile_allocated >= 4 * 1024 * 1024);
        }
        eprintln!(
            "SCIENTIFIC FIRST LEVEL scoped Vec capacities {}×{}: actual sampled buffer released {} bytes, concurrent former {} / released {}",
            w,
            h,
            before_level.quantile_allocated,
            first_level_bytes(old_overlap),
            first_level_bytes(before_level)
        );
    }
    // Maximum full resolution and odd, partially transparent real source ROIs.
    // No allocator replacement or timing assertion; measure these live owners only.
    compare(512, 512, Encoding::SrgbStraightRgba8, true, AlphaPolicy::ExcludeTransparent);
    compare(17, 13, Encoding::SrgbPremultipliedRgba8, false, AlphaPolicy::ExcludeTransparent);
    compare(17, 13, Encoding::SrgbPremultipliedRgba8, false, AlphaPolicy::CompositeOnNeutral(127));
}

#[test]
fn scientific_base_lab_preserves_exact_refusals_before_any_result() {
    let opt = AnalysisOptions::new(Region { x: 0, y: 0, width: 2, height: 1 });
    let good = [255, 0, 0, 255, 0, 0, 0, 0];
    let transparent = [255, 0, 0, 0, 0, 255, 0, 0];
    let bad_premult = [1, 1, 1, 255, 6, 0, 0, 5];
    let mut bad_region = opt.clone();
    bad_region.roi.x = 2;
    let mut bad_bands = opt.clone();
    bad_bands.bands = vec![0.9, 0.2];
    let mut huge = opt.clone();
    huge.roi.width = 513;
    let large = vec![0; 513 * 4];
    let s = Encoding::SrgbStraightRgba8;
    for (w, h, bytes, encoding, o, why) in [
        (2, 1, good.as_slice(), Encoding::DisplayP3Rgba8, &opt, AnalysisError::UnsupportedEncoding),
        (0, 1, &[], s, &opt, AnalysisError::InvalidDimensions),
        (2, 1, &good[..7], s, &opt, AnalysisError::InvalidLength),
        (2, 1, good.as_slice(), s, &bad_region, AnalysisError::InvalidRegion),
        (2, 1, good.as_slice(), s, &bad_bands, AnalysisError::InvalidBands),
        (2, 1, bad_premult.as_slice(), Encoding::SrgbPremultipliedRgba8, &opt, AnalysisError::InvalidPremultiplication),
        (2, 1, transparent.as_slice(), s, &opt, AnalysisError::Empty),
        (513, 1, large.as_slice(), s, &huge, AnalysisError::RegionTooLarge),
    ] {
        assert_eq!(analyze(w, h, bytes, encoding, o).unwrap_err(), why);
        assert_eq!(analyze_using::<false>(w, h, bytes, encoding, o).unwrap_err(), why);
        assert_eq!(analyze_summary(w, h, bytes, encoding, o).unwrap_err(), why);
        assert_eq!(analyze_summary_using::<false>(w, h, bytes, encoding, o).unwrap_err(), why);
    }
}

fn timed<R>(run: impl FnOnce() -> R) -> Duration {
    let t = Instant::now();
    black_box(run());
    t.elapsed()
}
fn median(mut t: Vec<Duration>) -> Duration {
    t.sort_unstable();
    t[t.len() / 2]
}

#[test]
#[ignore = "explicit full 512x512 same-artifact CPU analysis microbenchmark; no speed assertion"]
fn scientific_base_lab_max_region_same_artifact_benchmark() {
    let w = 512;
    let h = 512;
    let encoding = Encoding::SrgbStraightRgba8;
    let bytes = input(w, h, encoding, true);
    let opt = AnalysisOptions::new(Region { x: 0, y: 0, width: w, height: h });
    // First, qualify exact output and actual transform count on every
    // admitted source cell, including the complete pyramid.
    let work = fixture(w, h, &bytes, encoding, &opt);
    assert_eq!(work, (349525 + 262144, 611669 + 524288));
    let full = || analyze(w, h, black_box(&bytes), encoding, &opt).unwrap();
    let old = || analyze_using::<false>(w, h, black_box(&bytes), encoding, &opt).unwrap();
    let summary = || analyze_summary(w, h, black_box(&bytes), encoding, &opt).unwrap();
    let prior = || analyze_summary_using::<false>(w, h, black_box(&bytes), encoding, &opt).unwrap();
    let (mut new_full, mut old_full, mut new_summary, mut old_summary) = (vec![], vec![], vec![], vec![]);
    // Alternate order to reduce systematic warm-cache bias. Counting is
    // disabled here; the test build still contains dormant instrumentation.
    for i in 0..7 {
        if i % 2 == 0 {
            old_full.push(timed(old));
            new_full.push(timed(full));
            old_summary.push(timed(prior));
            new_summary.push(timed(summary));
        } else {
            new_full.push(timed(full));
            old_full.push(timed(old));
            new_summary.push(timed(summary));
            old_summary.push(timed(prior));
        }
    }
    eprintln!(
        "512² source transforms fused/former {:?}; test runtime medians report {:?}/{:?}, summary {:?}/{:?}",
        work,
        median(new_full),
        median(old_full),
        median(new_summary),
        median(old_summary)
    );
}
