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

fn transfer_counted<R>(former: bool, run: impl FnOnce() -> R) -> (R, ByteTransferProbe) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            BYTE_TRANSFER_PROBE.with(|probe| probe.set(None));
        }
    }
    // Initialization really calls the original decode once per byte code,
    // shared by all consumers. Measure only the warm transfer traversal.
    let _ = std::sync::LazyLock::force(&SRGB8_LINEAR);
    BYTE_TRANSFER_PROBE.with(|probe| {
        assert!(probe.get().is_none());
        probe.set(Some(ByteTransferProbe { former, ..Default::default() }));
    });
    let _reset = Reset;
    let result = run();
    let measured = BYTE_TRANSFER_PROBE.with(|probe| probe.get().unwrap());
    (result, measured)
}
fn paired_transfer<R>(mut run: impl FnMut() -> R) -> ((R, R), (ByteTransferProbe, ByteTransferProbe)) {
    let (a, new) = transfer_counted(false, &mut run);
    let (b, old) = transfer_counted(true, &mut run);
    ((a, b), (new, old))
}
fn exact_node_transfer(px: [u8; 4], encoding: Encoding, alpha: AlphaPolicy, neutral: f64) {
    let a = node_with_byte_table::<true>(px, encoding, alpha, neutral).unwrap();
    let b = node_with_byte_table::<false>(px, encoding, alpha, neutral).unwrap();
    assert_eq!((a.weight, a.area), (b.weight, b.area));
    assert_eq!(a.sum.map(f64::to_bits), b.sum.map(f64::to_bits));
    assert_eq!(a.rgb().map(f64::to_bits), b.rgb().map(f64::to_bits));
}

#[test]
fn scientific_byte_transfer_exact_table_every_code_valid_alpha_and_refusal() {
    let table = std::sync::LazyLock::force(&SRGB8_LINEAR);
    assert_eq!(std::mem::size_of_val(table), 2048);
    for code in 0u8..=255 {
        assert_eq!(table[usize::from(code)].to_bits(), decode(f64::from(code) / 255.).to_bits());
    }
    let policies = [
        (AlphaPolicy::ExcludeTransparent, 0.),
        (AlphaPolicy::CompositeOnNeutral(0), decode(0.)),
        (AlphaPolicy::CompositeOnNeutral(117), decode(117. / 255.)),
        (AlphaPolicy::CompositeOnNeutral(255), decode(1.)),
    ];
    let mut straight_pairs = 0;
    let mut premult_pairs = 0;
    for a in 0u8..=255 {
        for v in 0u8..=255 {
            for &(policy, neutral) in &policies {
                // All source codes including hidden RGB at alpha zero.
                exact_node_transfer([v, 255 - v, v.rotate_left(3), a], Encoding::SrgbStraightRgba8, policy, neutral);
                straight_pairs += 1;
                if v <= a {
                    // Every valid encoded premultiplied channel/alpha pair,
                    // including non-byte-grid unassociated RGB.
                    exact_node_transfer([v, a - v, v / 2, a], Encoding::SrgbPremultipliedRgba8, policy, neutral);
                    premult_pairs += 1;
                }
            }
        }
    }
    assert_eq!((straight_pairs, premult_pairs), (262144, 131584));

    // Refusal is checked before the transparent shortcut or any transfer.
    // Sweep every invalid byte/alpha pair in each of the three positions.
    let ((), work) = transfer_counted(false, || {
        for a in 0u8..255 {
            for v in a + 1..=255 {
                for channel in 0..3 {
                    let mut px = [0, 0, 0, a];
                    px[channel] = v;
                    for &(policy, neutral) in &policies {
                        assert!(matches!(
                            node(px, Encoding::SrgbPremultipliedRgba8, policy, neutral),
                            Err(AnalysisError::InvalidPremultiplication)
                        ));
                        assert!(matches!(
                            node_with_byte_table::<false>(px, Encoding::SrgbPremultipliedRgba8, policy, neutral),
                            Err(AnalysisError::InvalidPremultiplication)
                        ));
                    }
                }
            }
        }
    });
    assert_eq!((work.direct_calls, work.table_channels), (0, 0));
    eprintln!("SCIENTIFIC EXACT 256 BYTE TABLE + ALL STRAIGHT/PREMULT ALPHA PAIR F64 BITS AND INVALID REFUSAL");
}
fn source_transfer_counts(bytes: &[u8], width: u32, roi: Region, encoding: Encoding) -> (usize, usize) {
    let (mut table, mut direct) = (0, 0);
    for y in roi.y..roi.y + roi.height {
        for x in roi.x..roi.x + roi.width {
            let a = bytes[((y * width + x) * 4 + 3) as usize];
            if a == 0 {
                continue;
            }
            if encoding == Encoding::SrgbPremultipliedRgba8 && a != 255 {
                direct += 3;
            } else {
                table += 3;
            }
        }
    }
    (table, direct)
}
fn assert_transfer_counts(counts: (ByteTransferProbe, ByteTransferProbe), table: usize, direct: usize, extra: usize) {
    let (new, old) = counts;
    assert_eq!((new.table_channels, new.direct_calls), (table, direct + extra));
    assert_eq!((old.table_channels, old.direct_calls), (0, table + direct + extra));
}
fn axis_bits(a: structure::Axis) -> [Option<u64>; 4] {
    [
        Some(a.support.to_bits()),
        a.signed_mean.map(f64::to_bits),
        a.y_energy.map(f64::to_bits),
        a.chroma_energy.map(f64::to_bits),
    ]
}

#[test]
fn scientific_byte_transfer_same_artifact_report_summary_swatches_ground_and_structure_bits() {
    let (w, h) = (17, 13);
    for encoding in [Encoding::SrgbStraightRgba8, Encoding::SrgbPremultipliedRgba8] {
        for opaque in [false, true] {
            let bytes = input(w, h, encoding, opaque);
            let saved = bytes.clone();
            for roi in [Region { x: 0, y: 0, width: w, height: h }, Region { x: 3, y: 2, width: 11, height: 7 }] {
                let (table, direct) = source_transfer_counts(&bytes, w, roi, encoding);
                for alpha in [AlphaPolicy::ExcludeTransparent, AlphaPolicy::CompositeOnNeutral(117)] {
                    let options = AnalysisOptions { roi, alpha, bands: vec![0.01, 0.2158605, 0.4, 0.72, 0.99] };
                    let extra = usize::from(matches!(alpha, AlphaPolicy::CompositeOnNeutral(_)));
                    let ((now, old), counts) = paired_transfer(|| analyze(w, h, &bytes, encoding, &options).unwrap());
                    exact_report(&now, &old);
                    assert_transfer_counts(counts, table, direct, extra);
                    let ((now, old), counts) =
                        paired_transfer(|| analyze_summary(w, h, &bytes, encoding, &options).unwrap());
                    assert_eq!(now, old);
                    assert_eq!(contrast_bits(now.contrasts), contrast_bits(old.contrasts));
                    assert_transfer_counts(counts, table, direct, extra);
                    let ((now, old), counts) =
                        paired_transfer(|| region_swatches(w, h, &bytes, encoding, &options, 4).unwrap());
                    assert_eq!(now, old);
                    assert!(now.iter().zip(&old).all(|(a, b)| a.delta_e00.to_bits() == b.delta_e00.to_bits()));
                    assert_transfer_counts(counts, table, direct, extra);
                    let ((now, old), counts) = paired_transfer(|| {
                        structure::analyze(w, h, &bytes, encoding, &options, &structure::Options::default()).unwrap()
                    });
                    assert_eq!(now, old);
                    for (a, b) in now.levels.iter().zip(&old.levels) {
                        assert_eq!(axis_bits(a.x), axis_bits(b.x));
                        assert_eq!(axis_bits(a.y), axis_bits(b.y));
                    }
                    assert_transfer_counts(counts, table, direct, extra);
                }
                let options = ground::Options { roi, grounds: [17, 238], threshold: 0.05 };
                let ((now, old), counts) = paired_transfer(|| ground::prove(w, h, &bytes, encoding, options).unwrap());
                assert_eq!(now, old);
                assert_eq!(now.ground_y.map(f64::to_bits), old.ground_y.map(f64::to_bits));
                assert_eq!(now.mean_y.map(f64::to_bits), old.mean_y.map(f64::to_bits));
                assert_eq!(
                    [now.mean_delta_y, now.mean_abs_delta_y].map(f64::to_bits),
                    [old.mean_delta_y, old.mean_abs_delta_y].map(f64::to_bits)
                );
                // Two direct ground-code decodes remain exactly as before.
                assert_transfer_counts(counts, table, direct, 2);
            }
            assert_eq!(bytes, saved);
        }
    }

    let opt = AnalysisOptions::new(Region { x: 0, y: 0, width: 2, height: 1 });
    let good = [255, 0, 0, 255, 0, 0, 0, 0];
    let bad = [0, 0, 0, 0, 6, 0, 0, 5];
    let clear = [255, 0, 0, 0, 0, 255, 0, 0];
    let mut malformed = opt.clone();
    malformed.bands = vec![0.8, 0.2];
    for (w, h, bytes, enc, o, why) in [
        (2, 1, good.as_slice(), Encoding::DisplayP3Rgba8, &opt, AnalysisError::UnsupportedEncoding),
        (2, 1, &good[..7], Encoding::SrgbStraightRgba8, &opt, AnalysisError::InvalidLength),
        (2, 1, good.as_slice(), Encoding::SrgbStraightRgba8, &malformed, AnalysisError::InvalidBands),
        (2, 1, bad.as_slice(), Encoding::SrgbPremultipliedRgba8, &opt, AnalysisError::InvalidPremultiplication),
        (2, 1, clear.as_slice(), Encoding::SrgbStraightRgba8, &opt, AnalysisError::Empty),
    ] {
        let ((a, b), _) = paired_transfer(|| analyze(w, h, bytes, enc, o));
        assert_eq!((a.unwrap_err(), b.unwrap_err()), (why, why));
        let ((a, b), _) = paired_transfer(|| analyze_summary(w, h, bytes, enc, o));
        assert_eq!((a.unwrap_err(), b.unwrap_err()), (why, why));
        let ((a, b), _) = paired_transfer(|| region_swatches(w, h, bytes, enc, o, 4));
        assert_eq!((a.unwrap_err(), b.unwrap_err()), (why, why));
        let ((a, b), _) = paired_transfer(|| structure::analyze(w, h, bytes, enc, o, &structure::Options::default()));
        assert_eq!(
            (a.unwrap_err(), b.unwrap_err()),
            (structure::StructureError::Analysis(why), structure::StructureError::Analysis(why))
        );
    }
    let options = ground::Options { roi: opt.roi, grounds: [0, 255], threshold: 0.05 };
    let ((a, b), counts) = paired_transfer(|| ground::prove(2, 1, &bad, Encoding::SrgbPremultipliedRgba8, options));
    assert_eq!(
        (a.unwrap_err(), b.unwrap_err()),
        (
            ground::Error::Source(AnalysisError::InvalidPremultiplication),
            ground::Error::Source(AnalysisError::InvalidPremultiplication)
        )
    );
    assert_transfer_counts(counts, 0, 0, 2);
    eprintln!("SCIENTIFIC SHARED BYTE TRANSFER EXACT REPORT/SUMMARY/SWATCH/BACKING/STRUCTURE FLOAT BITS AND ERRORS");
}

#[test]
fn scientific_byte_transfer_max_opaque_source_uses_only_exact_table_lookups() {
    let (w, h) = (512, 512);
    let opt = AnalysisOptions::new(Region { x: 0, y: 0, width: w, height: h });
    for encoding in [Encoding::SrgbStraightRgba8, Encoding::SrgbPremultipliedRgba8] {
        let bytes = input(w, h, encoding, true);
        let ((new, old), counts) = paired_transfer(|| analyze_summary(w, h, &bytes, encoding, &opt).unwrap());
        assert_eq!(new, old);
        assert_eq!(contrast_bits(new.contrasts), contrast_bits(old.contrasts));
        assert_transfer_counts(counts, 786432, 0, 0);
        if encoding == Encoding::SrgbStraightRgba8 {
            let ((new, old), counts) = paired_transfer(|| analyze(w, h, &bytes, encoding, &opt).unwrap());
            exact_report(&new, &old);
            assert_transfer_counts(counts, 786432, 0, 0);
        }
    }
    eprintln!("SCIENTIFIC 512x512 OPAQUE DIRECT DECODE CALLS 786432 -> 0; CHANNEL LOOKUPS 0 -> 786432");
}

fn rank_counted<R>(run: impl FnOnce() -> R) -> (R, RegionRankWork) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            REGION_RANK_PROBE.with(|p| p.set(None));
        }
    }
    REGION_RANK_PROBE.with(|p| {
        assert!(p.get().is_none());
        p.set(Some(RegionRankWork::default()));
    });
    let _reset = Reset;
    let value = run();
    let work = REGION_RANK_PROBE.with(|p| p.get().unwrap());
    (value, work)
}
fn assert_same_ranked_swatches(a: &[RegionSwatch], b: &[RegionSwatch]) {
    assert_eq!(a, b);
    assert!(a.iter().zip(b).all(|(a, b)| a.delta_e00.to_bits() == b.delta_e00.to_bits()));
}
fn assert_bounded_rank(work: RegionRankWork, distinct: usize, limit: usize) {
    let keep = limit.clamp(1, 8).min(distinct);
    assert_eq!(work.distinct, distinct);
    assert_eq!(work.peak_len, keep);
    // Instrument the actual capacity throughout insertion. No growth is
    // permitted even on a winner replacing a full eight-entry buffer.
    assert_eq!(work.initial_capacity, keep);
    assert_eq!(work.final_capacity, work.initial_capacity);
    assert_eq!(work.growths, 0);
}
#[test]
fn scientific_region_rank_exact_bounded_top_eight_all_tie_and_replacement_orders() {
    use std::collections::BTreeMap;
    let mut comparisons = 0;
    // All nine-entry ascending/scrambled weight patterns over three
    // positive weights; count is deliberately NOT correlated with weight.
    for case in 0..3u32.pow(9) {
        let mut pattern = case;
        let counts = (0..9u32)
            .map(|i| {
                let w = 1 + pattern % 3;
                pattern /= 3;
                (0x010101 * i, (17 - i, u64::from(w)))
            })
            .collect::<BTreeMap<_, _>>();
        for keep in [1, 3, 8] {
            let new = rank_region_counts::<true>(counts.clone(), keep);
            let old = rank_region_counts::<false>(counts.clone(), keep);
            assert_eq!(new.as_slice(), &old[..keep]);
            comparisons += 1;
        }
    }
    assert_eq!(comparisons, 59049);

    // Force a replacement on every subsequent entry while the buffer is
    // already full. Pop before insert must preserve the allocation.
    let counts = (0..512u32).map(|i| (i, (512 - i, u64::from(i) + 1))).collect::<BTreeMap<_, _>>();
    let (actual, work) = rank_counted(|| rank_region_counts::<true>(counts.clone(), 8));
    let (former, old_work) = rank_counted(|| rank_region_counts::<false>(counts, 8));
    assert_eq!(actual.as_slice(), &former[..8]);
    assert_eq!(actual.iter().map(|(rgb, _)| *rgb).collect::<Vec<_>>(), (504..512).rev().collect::<Vec<_>>());
    assert_bounded_rank(work, 512, 8);
    assert_eq!(work.replaced, 504);
    assert_eq!(old_work.peak_len, 512);
    assert!(old_work.final_capacity >= 512);
    eprintln!("SCIENTIFIC REGION RANK 59049 EXACT TIE ORDER CONTROLS; FULL REPLACEMENTS WITHOUT GROWTH");
}

#[test]
fn scientific_region_rank_actual_swatches_atlas_weights_and_errors_exact() {
    let (w, h) = (17, 13);
    let roi = Region { x: 2, y: 1, width: 11, height: 9 };
    for encoding in [Encoding::SrgbStraightRgba8, Encoding::SrgbPremultipliedRgba8] {
        let bytes = input(w, h, encoding, false);
        for alpha in [AlphaPolicy::ExcludeTransparent, AlphaPolicy::CompositeOnNeutral(117)] {
            let options = AnalysisOptions { roi, alpha, bands: vec![0.2, 0.5, 0.8] };
            for limit in [0, 1, 3, 8, 99] {
                let (current, work) =
                    rank_counted(|| region_swatches(w, h, &bytes, encoding, &options, limit).unwrap());
                let (former, old) = rank_counted(|| {
                    region_swatches_with_ranking::<false>(w, h, &bytes, encoding, &options, limit).unwrap()
                });
                assert_same_ranked_swatches(&current, &former);
                assert_bounded_rank(work, old.distinct, limit);
                assert_eq!(old.peak_len, old.distinct);
                assert_eq!(current.len(), limit.clamp(1, 8).min(old.distinct));
            }
        }
    }
    let actual = [255, 0, 0, 100, 255, 0, 0, 100, 0, 0, 255, 200, 0, 255, 0, 255, 125, 186, 99, 0];
    let opt = AnalysisOptions::new(Region { x: 0, y: 0, width: 5, height: 1 });
    let (new, work) = rank_counted(|| region_swatches(5, 1, &actual, Encoding::SrgbStraightRgba8, &opt, 8).unwrap());
    let (old, former) = rank_counted(|| {
        region_swatches_with_ranking::<false>(5, 1, &actual, Encoding::SrgbStraightRgba8, &opt, 8).unwrap()
    });
    assert_same_ranked_swatches(&new, &old);
    assert_eq!(former.distinct, 3);
    assert_bounded_rank(work, 3, 8);
    // Equal exact coverage, but blue's smaller numeric RGB takes priority
    // over red's higher sample count. Transparent hidden RGB has no rank.
    assert_eq!(
        new.iter().map(|e| (e.rgb, e.count, e.weight)).collect::<Vec<_>>(),
        [(0x00ff00, 1, 255), (0x0000ff, 1, 200), (0xff0000, 2, 200)]
    );

    let clear = [255, 22, 99, 0, 0, 255, 1, 0];
    let invalid = [0, 0, 0, 0, 2, 0, 0, 1];
    let opt = AnalysisOptions::new(Region { x: 0, y: 0, width: 2, height: 1 });
    for (w, h, bytes, encoding, why) in [
        (2, 1, clear.as_slice(), Encoding::SrgbStraightRgba8, AnalysisError::Empty),
        (2, 1, invalid.as_slice(), Encoding::SrgbPremultipliedRgba8, AnalysisError::InvalidPremultiplication),
        (2, 1, clear.as_slice(), Encoding::DisplayP3Rgba8, AnalysisError::UnsupportedEncoding),
        (2, 1, &clear[..7], Encoding::SrgbStraightRgba8, AnalysisError::InvalidLength),
        (0, 0, &[], Encoding::SrgbStraightRgba8, AnalysisError::InvalidDimensions),
    ] {
        let (a, new) = rank_counted(|| region_swatches(w, h, bytes, encoding, &opt, 0));
        let (b, old) = rank_counted(|| region_swatches_with_ranking::<false>(w, h, bytes, encoding, &opt, 0));
        assert_eq!((a.unwrap_err(), b.unwrap_err()), (why, why));
        assert_eq!(new, RegionRankWork::default());
        assert_eq!(old, RegionRankWork::default());
    }
    eprintln!("SCIENTIFIC REGION RANK EXACT ATLAS IDS, SWATCH DELTA E F64 BITS, ALPHA COVERAGE AND REFUSALS");
}

#[test]
fn scientific_region_rank_max_distinct_source_has_eight_unchanged_winners_and_no_growth() {
    let side = 512;
    let bytes = (0..side * side).flat_map(|i: u32| [i as u8, (i >> 8) as u8, (i >> 16) as u8, 255]).collect::<Vec<_>>();
    let opt = AnalysisOptions::new(Region { x: 0, y: 0, width: side, height: side });
    let (new, work) =
        rank_counted(|| region_swatches(side, side, &bytes, Encoding::SrgbStraightRgba8, &opt, 8).unwrap());
    let (old, former) = rank_counted(|| {
        region_swatches_with_ranking::<false>(side, side, &bytes, Encoding::SrgbStraightRgba8, &opt, 8).unwrap()
    });
    assert_same_ranked_swatches(&new, &old);
    assert_eq!(former.distinct, 262144, "all actual interpreted RGB source values survive this fixture");
    assert_eq!(former.peak_len, 262144);
    assert!(former.final_capacity >= 262144);
    assert_bounded_rank(work, 262144, 8);
    assert_eq!(work.replaced, 0, "ascending RGB already owns all equal-weight winners");
    assert_eq!(new.iter().map(|e| e.rgb).collect::<Vec<_>>(), [0, 1, 2, 3, 0x100, 0x101, 0x102, 0x103]);
    assert!(new.iter().all(|e| e.count == 1 && e.weight == 255));
    eprintln!(
        "SCIENTIFIC REGION RANK 512x512 DISTINCT ACTUAL SOURCE: PEAK RANK ENTRIES 262144 -> 8 (HISTOGRAM UNCHANGED)"
    );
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
