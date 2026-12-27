//! Exact formerly repeated RGB-bin means versus bounded fixed means.
//! Both routes retain the real source scan, candidates and Oklab medoids.
use super::*;
use std::time::{Duration, Instant};

fn counted<T>(run: impl FnOnce() -> T) -> (T, usize) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            BIN_MEAN_CALLS.with(|c| c.set(None));
        }
    }
    BIN_MEAN_CALLS.with(|c| {
        assert!(c.get().is_none());
        c.set(Some(0));
    });
    let _reset = Reset;
    let result = run();
    let n = BIN_MEAN_CALLS.with(|c| c.get().unwrap());
    (result, n)
}

fn source(extra: bool, repetitions: usize) -> Vec<u32> {
    let mut source = Vec::new();
    for j in 0..repetitions {
        for i in 0..BINS {
            // One distinct in-source RGB in each actual 12-bit bin. Equal
            // visibility threshold semantics and uneven frequency.
            let rgb = (((i >> 8) << 20) | (((i >> 4) & 15) << 12) | ((i & 15) << 4)) as u32;
            let alpha = if (i + j) % 2 == 0 { 0xFF_000000 } else { 0x81_000000 };
            source.extend(std::iter::repeat_n(alpha | rgb, 1 + i % 5));
        }
        // Crossing the exact-colour threshold by just one admitted RGB.
        // Bin zero has equal counts of 000000 and 000002, so its true
        // midpoint is 000001. The midpoint is only present with excluded
        // alphas, and the original smaller-RGB tie must win.
        if extra {
            source.push(0xFF_000002);
        }
        source.extend([0x80_000001, 0x00_000001]);
    }
    source
}

fn histogram(pixels: &[u32]) -> Vec<Bin> {
    let mut bins = vec![Bin::default(); BINS];
    for rgb in pixels.iter().copied().filter_map(admitted) {
        bins[bin(rgb)].add(rgb);
    }
    bins
}

fn compare_bins(pixels: &[u32]) {
    let mut actual = histogram(pixels);
    let mut earlier = actual.clone();
    let admitted_count = pixels.iter().copied().filter_map(admitted).count();
    let occupied = actual.iter().filter(|b| b.weight != 0).count();
    let (_, new) = counted(|| select_bin_representatives::<true>(pixels, &mut actual));
    let (_, old) = counted(|| select_bin_representatives::<false>(pixels, &mut earlier));
    assert_eq!(new, occupied);
    assert_eq!(old, admitted_count);
    assert!(new < old);
    for (a, b) in actual.iter().zip(&earlier) {
        assert_eq!(a.weight, b.weight);
        assert_eq!(a.sum, b.sum);
        assert_eq!(
            a.representative.map(|(d, rgb)| (d.to_bits(), rgb)),
            b.representative.map(|(d, rgb)| (d.to_bits(), rgb))
        );
        if a.weight == 0 {
            assert!(a.representative.is_none());
        }
    }
    assert_eq!(actual[0].representative, Some((1.0, 0x000000)));
    assert_eq!(actual.iter().map(|b| b.weight).sum::<u64>(), admitted_count as u64);
}

#[test]
fn perceptual_fixed_bin_mean_exact_threshold_ties_and_weights() {
    let exact = source(false, 1);
    assert_eq!(exact.iter().copied().filter_map(admitted).collect::<std::collections::BTreeSet<_>>().len(), MAX_EXACT);
    let (a, new) = counted(|| extract(&exact, 1));
    let (b, old) = counted(|| extract_using::<false>(&exact, 1));
    assert_eq!(a, b);
    assert_eq!((new, old), (0, 0), "small path never prepares bins");
    assert_eq!(counted(|| extract(&exact, 0)).1, 0);
    assert_eq!(counted(|| extract(&[], 30)).1, 0);
    assert_eq!(counted(|| extract(&[0x80_000001], 30)).1, 0);

    let mut pixels = source(true, 3);
    assert_eq!(
        pixels.iter().copied().filter_map(admitted).collect::<std::collections::BTreeSet<_>>().len(),
        MAX_EXACT + 1
    );
    let initial = pixels.clone();
    compare_bins(&pixels);
    let (known, new) = counted(|| extract(&pixels, usize::MAX));
    let (prior, old) = counted(|| extract_using::<false>(&pixels, usize::MAX));
    assert_eq!(known, prior);
    assert_eq!(known.len(), palette::SLOTS);
    assert_eq!(new, BINS);
    assert_eq!(old, pixels.iter().copied().filter_map(admitted).count());
    assert_eq!(pixels, initial);
    let all = pixels.iter().copied().filter_map(admitted).collect::<std::collections::BTreeSet<_>>();
    assert!(known.iter().all(|c| all.contains(c)));
    assert!(!known.contains(&0x000001));

    // Admitted samples reordered, including equal-distance bin candidates.
    pixels.reverse();
    compare_bins(&pixels);
    assert_eq!(extract(&pixels, palette::SLOTS), known);
    assert_eq!(extract_using::<false>(&pixels, palette::SLOTS), known);
    pixels.rotate_left(17);
    compare_bins(&pixels);
    assert_eq!(extract(&pixels, 1), extract_using::<false>(&pixels, 1));
    assert_eq!(extract(&pixels, palette::SLOTS), known);
    eprintln!("PERCEPTUAL BIN MEANS: {old} former versus {new} fixed; exact candidate bits and selected order");
}

#[test]
fn perceptual_fixed_bin_mean_sparse_occupied_and_large_integer_casts() {
    // Exact actual large path with >4096 unique colours but only a few
    // occupied bins; not all 4096 bins should need division.
    let mut pixels: Vec<u32> = (0..4097).map(|rgb| 0xFF_000000 | rgb).collect();
    pixels.extend([0x80_FFFFFF, 0x00_123456, 0x81_000000]);
    let mut a = histogram(&pixels);
    let mut b = a.clone();
    let occupied = a.iter().filter(|b| b.weight != 0).count();
    assert!(occupied > 0 && occupied < BINS);
    assert_eq!(counted(|| select_bin_representatives::<true>(&pixels, &mut a)).1, occupied);
    assert_eq!(counted(|| select_bin_representatives::<false>(&pixels, &mut b)).1, 4098);
    for (a, b) in a.iter().zip(&b) {
        assert_eq!(a.representative.map(|(d, c)| (d.to_bits(), c)), b.representative.map(|(d, c)| (d.to_bits(), c)));
        assert_eq!(a.weight, b.weight);
    }
    assert_eq!(extract(&pixels, 17), extract_using::<false>(&pixels, 17));

    // The integer cast already rounds above 2^53. Do not change its order
    // or replace three original divisions with multiplication by reciprocal.
    // This synthetic stress is beyond the desktop decoded-pixel cap.
    let mut bins = vec![Bin::default(); BINS];
    bins[0] = Bin { weight: u64::MAX, sum: [u64::MAX, (1u64 << 53) + 1, 0], representative: None };
    bins[0].add(0x000F0F); // saturated count, exact former non-saturated channel sums
    let mut earlier = bins.clone();
    let candidates = [0xFF_000001, 0x81_000002, 0xFF_000F0F, 0x80_000000];
    assert_eq!(counted(|| select_bin_representatives::<true>(&candidates, &mut bins)).1, 1);
    assert_eq!(counted(|| select_bin_representatives::<false>(&candidates, &mut earlier)).1, 3);
    assert_eq!(bins[0].weight, u64::MAX);
    assert_eq!(bins[0].sum, earlier[0].sum);
    assert_eq!(
        bins[0].representative.map(|(d, c)| (d.to_bits(), c)),
        earlier[0].representative.map(|(d, c)| (d.to_bits(), c))
    );
    assert!(bins.iter().skip(1).all(|b| b.representative.is_none()));
}

#[test]
fn native_perceptual_fixed_bin_mean_palette_owner_reopens_exact_order() {
    let path = std::env::temp_dir().join(format!(
        "menrva-palette-fixed-bin-{}-{}.json",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _cleanup = Cleanup(path.clone());
    let path = path.to_string_lossy().into_owned();
    let owner = crate::Palettes::open(path.clone());
    owner.choose_default(1);
    let before = owner.list();
    let pixels = source(true, 2);
    let expected = extract_using::<false>(&pixels, palette::SLOTS);
    assert!(owner.add_from_pixels_perceptual(&pixels));
    let kept = owner.list();
    assert_eq!(kept.len(), before.len() + 1);
    assert_eq!(&kept[..before.len()], &before);
    assert_eq!(kept.last().unwrap().colors.iter().flatten().copied().collect::<Vec<_>>(), expected);
    assert_eq!(owner.default_palette(), 1);
    assert!(owner.take_failure().is_none());
    assert!(!owner.add_from_pixels_perceptual(&[0x80_000001, 0x00_000001]));
    assert_eq!(owner.list(), kept);
    drop(owner);
    let reopened = crate::Palettes::open(path);
    assert_eq!(reopened.list(), kept);
    assert_eq!(reopened.default_palette(), 1);
}

fn measured(run: impl FnOnce() -> Vec<u32>) -> Duration {
    let start = Instant::now();
    drop(std::hint::black_box(run()));
    start.elapsed()
}
fn median(mut durations: Vec<Duration>) -> Duration {
    durations.sort_unstable();
    durations[durations.len() / 2]
}

#[test]
#[ignore = "explicit same-artifact multi-million-source-pixel extraction microbenchmark; no speed assertion"]
fn perceptual_fixed_bin_mean_large_actual_extraction_benchmark() {
    let pixels = source(true, 256);
    let admitted_count = pixels.iter().copied().filter_map(admitted).count();
    assert!(admitted_count > 3_000_000 && pixels.len() <= 32_000_000);
    let run = || extract(std::hint::black_box(&pixels), palette::SLOTS);
    let former = || extract_using::<false>(std::hint::black_box(&pixels), palette::SLOTS);
    let (new, once) = counted(run);
    let (old, repeated) = counted(former);
    assert_eq!(new, old);
    assert_eq!((once, repeated), (BINS, admitted_count));
    let (mut new_times, mut old_times) = (Vec::new(), Vec::new());
    // Same full admitted palette path including the unchanged Oklab medoids
    // and final native palette order. Counters disabled for these timings.
    for i in 0..5 {
        if i % 2 == 0 {
            old_times.push(measured(former));
            new_times.push(measured(run));
        } else {
            new_times.push(measured(run));
            old_times.push(measured(former));
        }
    }
    eprintln!(
        "PERCEPTUAL PALETTE {} admitted pixels: fixed/former occupied mean calls {once}/{repeated}; \
        local test runtime medians {:?}/{:?}",
        admitted_count,
        median(new_times),
        median(old_times)
    );
}
