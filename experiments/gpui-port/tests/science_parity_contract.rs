//! Scientific public-API acceptance for the shared core used by the GPUI port.
//! No new colour model, panel, numerical algorithm, fabricated native receipt,
//! native renderer, user project, ICC installation, or physical measurement.
#![cfg(feature = "core-adapter")]

mod numerical {
    use menrva_core::{
        colour_education::{HarmonyPattern, compare_over, harmony_targets},
        munsell::{self, Reference, measurement as measure},
        scientific_analysis::{self as science, AlphaPolicy, AnalysisError, AnalysisOptions, Encoding, Region},
        viewing_conditions::{self as viewing, Surround, ViewingConditions},
    };
    use menrva_gpui_experiment::parity_fixtures::sha256;
    use std::collections::BTreeSet;

    const TABLE: &str = include_str!("../../../crates/core/src/munsell-real.tsv");
    const ATLAS_SHA: &str = "ad40ee5821ffd586485ba0abc721f5895c8e93d8f790e41ece299410f5d8bfe5";
    const LICENSE: &str = include_str!("../../../crates/core/src/munsell-data-LICENSE.txt");
    const LICENSE_SHA: &str = "cd9efcd4b6ac5218189d90ffc25f9766f8411e62c5526c452145e1cc8b19baf7";
    fn close(got: f64, want: f64, limit: f64) {
        assert!(got.is_finite() && (got - want).abs() < limit, "{got:.15e} != {want:.15e} (<{limit})");
    }
    // Only called by these acceptance tests; fail at the missing fixture.
    #[track_caller]
    #[allow(clippy::expect_used)]
    fn chip(notation: &str) -> usize {
        munsell::lookup_notation(notation).expect("actual sparse source entry")
    }
    fn roi(w: u32, h: u32) -> AnalysisOptions {
        AnalysisOptions::new(Region { x: 0, y: 0, width: w, height: h })
    }

    #[test]
    fn exact_atlas_source_hash_and_all_raw_rows_round_trip_without_invented_chips() {
        assert_eq!(sha256(TABLE.as_bytes()).as_deref(), Some(ATLAS_SHA));
        assert_eq!(sha256(LICENSE.as_bytes()).as_deref(), Some(LICENSE_SHA));
        let atlas = munsell::chips();
        assert_eq!((munsell::CHROMATIC_COUNT, munsell::NEUTRAL_COUNT, atlas.len()), (2734, 11, 2745));
        let mut pages = BTreeSet::new();
        let mut coordinates = BTreeSet::new();
        let mut count = 0;
        // Independently parse the actual pinned numeric table (not the core
        // parser) and compare every stored raw source measurement and identity.
        for line in TABLE.lines().filter(|s| !s.starts_with('#') && !s.trim().is_empty()) {
            let fields: Vec<_> = line.split_ascii_whitespace().collect();
            let [h, v, c, x, y, raw] = fields.as_slice() else {
                panic!("malformed pinned row");
            };
            let h: u8 = h.parse().unwrap();
            let v: u8 = v.parse().unwrap();
            let c: u8 = c.parse().unwrap();
            let x: f64 = x.parse().unwrap();
            let y: f64 = y.parse().unwrap();
            let raw: f64 = raw.parse().unwrap();
            let index = 11 + count;
            let row = &atlas[index];
            let metrics = munsell::source_metrics(index).unwrap();
            assert!(coordinates.insert((h, v, c)));
            pages.insert(h);
            assert_eq!((row.hue, row.value_tenths, row.chroma), (Some(h), v, c));
            assert_eq!(munsell::lookup_notation(&munsell::notation(row)), Some(index));
            assert_eq!(metrics.illuminant_c_xy, [x, y]);
            assert_eq!(metrics.illuminant_c_sample_xy(), Some([x, y]));
            assert_eq!(metrics.raw_y_percent_mgo, Some(raw));
            // Documented single MgO correction, not a reconstructed colour conversion.
            close(metrics.normalized_y_percent, raw * 0.975, 1e-12);
            assert!(metrics.d65_xyz.iter().all(|x| x.is_finite() && *x >= 0.));
            assert!(metrics.d65_lab.iter().all(|x| x.is_finite()));
            count += 1;
        }
        assert_eq!((count, pages.len()), (2734, 40));
        let neutrals = [
            0x000000, 0x1c1c1c, 0x313131, 0x484848, 0x606060, 0x797979, 0x939393, 0xadadad, 0xc8c8c8, 0xe3e3e3,
            0xffffff,
        ];
        for (v, rgb) in neutrals.into_iter().enumerate() {
            let n = &atlas[v];
            assert_eq!((n.hue, n.value_tenths, n.chroma, n.rgb, n.in_gamut), (None, (v * 10) as u8, 0, rgb, true));
            assert_eq!(munsell::lookup_notation(&format!("N {v}/")), Some(v));
            assert_eq!(munsell::source_metrics(v).unwrap().raw_y_percent_mgo, None);
        }
        let black = munsell::source_metrics(chip("N 0/")).unwrap();
        assert_eq!(black.illuminant_c_sample_xy(), None);
        assert_eq!(black.d65_xyz, [0.; 3]);
        assert_eq!(black.normalized_y_percent, 0.);
        assert!(munsell::source_metrics(usize::MAX).is_none());
        for invalid in ["2.5R 0/2", "10RP 1/99", "5R 4/6\n", "N 5/2", "5R 4/6 extra", "NaN"] {
            assert!(munsell::lookup_notation(invalid).is_none(), "{invalid}");
        }
        assert_eq!(munsell::lookup_notation("0R 4/6"), munsell::lookup_notation("10RP 4/6"));
        assert_eq!(munsell::lookup_notation("0BG 4/6"), munsell::lookup_notation("10G 4/6"));
    }

    #[test]
    fn gamut_flags_lower_chroma_and_target_vs_display_reference_are_exact() {
        let atlas = munsell::chips();
        // Independent NumPy atlas oracle, pinned source dataset; canonical
        // zero-based indices including 11 ideal neutrals. Its D65 Lab target
        // distances differ from clipped/quantized display distances.
        for (notation, source, rgb, in_gamut, target, target_de, display, display_de, lower) in [
            ("10RP 1/12", 2684, 0x52002f, false, 2455, 8.097408438463756, 2617, 3.28902481672406, 2681),
            ("7.5PB 1/38", 1887, 0x5900d6, false, 1555, 17.309319687552577, 1918, 3.070066683220685, 1874),
            ("10P 4/18", 2387, 0xae009d, false, 2386, 2.2200590024264892, 2386, 2.137931211032397, 2386),
            ("2.5YR 2/8", 271, 0x5f1700, true, 271, 0., 271, 0., 270),
            ("5GY 1/4", 715, 0x102100, false, 769, 3.0801117364680413, 769, 2.82644218914606, 714),
            ("2.5G 1/8", 906, 0x002906, false, 833, 10.198016669050782, 769, 3.479350737528546, 903),
        ] {
            assert_eq!(chip(notation), source);
            assert_eq!((atlas[source].rgb, atlas[source].in_gamut), (rgb, in_gamut));
            let (target_id, d) = munsell::nearest_in_gamut_reference(source).unwrap();
            assert_eq!(target_id, target);
            close(d, target_de, 1e-6); // predeclared independent earlier oracle tolerance
            let (display_id, d) = munsell::nearest(atlas[source].rgb).unwrap();
            assert_eq!(display_id, display);
            close(d, display_de, 1e-6);
            close(munsell::display_difference(rgb, atlas[display].rgb), display_de, 1e-6);
            assert_eq!(munsell::lower_chroma_in_gamut(source), Some(lower));
            let row = &atlas[lower];
            assert!(row.in_gamut && row.chroma < atlas[source].chroma);
            assert_eq!((row.hue, row.value_tenths), (atlas[source].hue, atlas[source].value_tenths));
        }
        let actual_in_gamut = atlas.iter().enumerate().filter(|(_, r)| r.in_gamut).collect::<Vec<_>>();
        assert_eq!(actual_in_gamut.len(), 1537);
        assert_eq!(atlas.len() - actual_in_gamut.len(), 1208);
        for (index, _) in actual_in_gamut {
            assert_eq!(munsell::nearest_in_gamut_reference(index), Some((index, 0.)));
        }
        assert!(munsell::nearest_in_gamut_reference(usize::MAX).is_none());
        assert!(munsell::lower_chroma_in_gamut(usize::MAX).is_none());
        assert_eq!(munsell::display_difference(0xff_52002f, 0x52002f), 0.);
    }

    #[test]
    fn discrete_harmony_and_distinct_layer_context_leave_atlas_and_reference_identity_unchanged() {
        let anchor = chip("5R 4/6");
        let before = munsell::chips().to_vec();
        for (kind, name) in [
            (Reference::AdjacentHueLower, "2.5R 4/6"),
            (Reference::AdjacentHueHigher, "7.5R 4/6"),
            (Reference::OppositeHue, "5BG 4/6"),
            (Reference::NeutralAtValue, "N 4/"),
        ] {
            assert_eq!(munsell::reference_indices(anchor, kind), vec![chip(name)]);
        }
        let a = harmony_targets(anchor, HarmonyPattern::Complementary).unwrap();
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].sample, Some(chip("5BG 4/6")));
        assert_eq!(a[0].target_notation(), "5BG 4/6");
        let extreme = chip("7.5PB 1/38");
        let missing = harmony_targets(extreme, HarmonyPattern::Complementary).unwrap();
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0].sample, None);
        assert_eq!(missing[0].chroma, 38);
        assert!(harmony_targets(chip("N 5/"), HarmonyPattern::Triadic).is_none());
        assert!(harmony_targets(usize::MAX, HarmonyPattern::Analogous).is_none());
        let foreground = 0xff0000;
        let blue = compare_over(foreground, 0x0000ff, 50).unwrap();
        assert_eq!(
            (blue.foreground, blue.background, blue.opacity_percent, blue.encoded, blue.linear),
            (foreground, 0x0000ff, 50, 0x800080, 0xbc00bc)
        );
        let same = compare_over(foreground, foreground, 50).unwrap();
        assert_eq!((same.encoded, same.linear), (foreground, foreground));
        let gray = compare_over(0xffffff, 0, 50).unwrap();
        assert_eq!((gray.encoded, gray.linear), (0x808080, 0xbcbcbc));
        for opacity in [0, 100] {
            let x = compare_over(foreground, 0x0000ff, opacity).unwrap();
            let expected = if opacity == 0 { 0x0000ff } else { foreground };
            assert_eq!((x.encoded, x.linear), (expected, expected));
        }
        for (f, b, o) in [(0x1000000, 0, 50), (0, 0x1000000, 50), (0, 0, 101)] {
            assert!(compare_over(f, b, o).is_none());
        }
        assert_eq!(harmony_targets(anchor, HarmonyPattern::Complementary), Some(a));
        assert_eq!(munsell::chips(), before);
    }

    #[test]
    fn public_display_cam16_matches_independent_vectors_and_preserves_condition_semantics() {
        let rgb = 0xc37a39;
        let default = ViewingConditions::default();
        assert_eq!(
            default,
            ViewingConditions {
                adapting_luminance: 64.,
                background_luminance: 20.,
                surround: Surround::Average,
                discount_illuminant: false
            }
        );
        let cases = [
            (
                default,
                [
                    48.76030925975316,
                    41.98877631128675,
                    57.826076385400484,
                    151.55760645980516,
                    38.185256938970326,
                    50.19483022737294,
                ],
            ),
            (
                ViewingConditions { adapting_luminance: 300., ..default },
                [
                    48.960704380810085,
                    42.45247043708556,
                    57.43848569519032,
                    209.03553321705667,
                    43.91139556584413,
                    45.833029199841214,
                ],
            ),
            (
                ViewingConditions { background_luminance: 70., ..default },
                [
                    42.172729647425896,
                    40.24292737200468,
                    57.826076385400484,
                    112.74526350576681,
                    36.59755431508618,
                    56.974022010092824,
                ],
            ),
            (
                ViewingConditions { surround: Surround::Dark, ..default },
                [
                    57.89062110724889,
                    36.62870518607904,
                    58.89861089568455,
                    216.903736238085,
                    33.31072352533058,
                    39.18848880743631,
                ],
            ),
            (
                ViewingConditions { surround: Surround::Dim, ..default },
                [
                    54.10601126891892,
                    39.797833252126836,
                    58.35587540053377,
                    186.65040110321686,
                    36.19277868639057,
                    44.03484782135267,
                ],
            ),
            (
                ViewingConditions { discount_illuminant: true, ..default },
                [
                    48.76393656603131,
                    42.42785049978231,
                    57.32829200391292,
                    151.608545874573,
                    38.58455794690339,
                    50.448112670338894,
                ],
            ),
        ];
        // Li et al. Appendix A via existing independent 65-digit mpmath
        // oracle, decoded sRGB/D65 source. Public RGB entry, not private XYZ.
        let baseline = viewing::appearance(rgb, default).unwrap();
        for (i, (conditions, want)) in cases.into_iter().enumerate() {
            let got = viewing::appearance(rgb, conditions).unwrap();
            for (got, want) in [got.j, got.c, got.h.unwrap(), got.q, got.m, got.s].into_iter().zip(want) {
                close(got, want, 1e-6);
            }
            if i != 0 {
                assert_ne!(got, baseline);
            }
            assert_eq!(viewing::appearance(rgb | 0xff000000, conditions), Some(got));
        }
        assert_eq!(viewing::appearance(rgb, default), Some(baseline));
        let neutral =
            viewing::appearance(0x808080, ViewingConditions { discount_illuminant: true, ..default }).unwrap();
        assert_eq!((neutral.c, neutral.m, neutral.s, neutral.h), (0., 0., 0., None));
        let gray = viewing::appearance(0x808080, default).unwrap();
        close(gray.c, 1.1353614443750526, 1e-6);
        assert!(gray.h.is_some());
        let black = viewing::appearance(0, default).unwrap();
        assert_eq!((black.j, black.c, black.h, black.q, black.m, black.s), (0., 0., None, 0., 0., 0.));
        close(viewing::appearance(0xffffff, default).unwrap().j, 100., 1e-6);
        let small = viewing::appearance(0x010101, ViewingConditions { adapting_luminance: 1000., ..default }).unwrap();
        close(small.c, 1.752615897068644e-5, 1e-10);
        close(small.m, 2.0041685694916936e-5, 1e-10);
        assert_eq!(viewing::compact_correlate(small.c), "1.75e-5");
        assert_eq!(viewing::compact_correlate(small.m), "2.00e-5");
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0., -1., 1000.01] {
            assert!(viewing::appearance(rgb, ViewingConditions { adapting_luminance: bad, ..default }).is_none());
        }
        for bad in [f64::NAN, f64::INFINITY, 0., -1., 100.01] {
            assert!(viewing::appearance(rgb, ViewingConditions { background_luminance: bad, ..default }).is_none());
        }
        for la in [1., 1000.] {
            for yb in [1., 100.] {
                assert!(
                    viewing::appearance(
                        rgb,
                        ViewingConditions { adapting_luminance: la, background_luminance: yb, ..default }
                    )
                    .is_some()
                );
            }
        }
    }

    #[test]
    fn published_ciede2000_pairs_and_object_measurement_condition_custody() {
        use measure::{
            Backing, Condition, Error, Geometry, Illuminant, Input, Measurement, Method, Observer, Origin, Uv,
        };
        let white = Condition::declared(Illuminant::D65, Observer::Cie1931, 95.047, 108.883, "").unwrap();
        let method = Method::new(Geometry::Zero45, Backing::Opaque, Uv::Included, "numerical fixture").unwrap();
        let sample = |name, lab| {
            Measurement::new(name, white.clone(), method.clone(), Input::Lab(lab), Origin::Synthetic, true).unwrap()
        };
        // Sharma, Wu, Dalal (2005), published CIEDE2000 supplementary pairs.
        for (a, b, want) in [
            ([50., 2.6772, -79.7751], [50., 0., -82.7485], 2.0425),
            ([50., 3.1571, -77.2803], [50., 0., -82.7485], 2.8615),
            ([50., 0., 0.], [50., -1., 2.], 2.3669),
        ] {
            let a = sample("A", a);
            let b = sample("B", b);
            let result = measure::compare(&a, &b).unwrap();
            close(result.de00, want, 0.0001);
            close(measure::compare(&b, &a).unwrap().de00, result.de00, 1e-9);
            assert_eq!(measure::compare(&a, &a).unwrap().de00, 0.);
        }
        let a = sample("A", [50., 0., 0.]);
        let b = Measurement::new(
            "B",
            Condition::declared(Illuminant::D50, Observer::Cie1931, 96.42, 82.52, "").unwrap(),
            method.clone(),
            Input::Lab([50., 0., 0.]),
            Origin::Synthetic,
            true,
        )
        .unwrap();
        assert!(matches!(measure::compare(&a, &b), Err(Error::IncompatibleCondition)));
        let b = Measurement::new("B", white.clone(), method.clone(), Input::Lab([50., 0., 0.]), Origin::Declared, true)
            .unwrap();
        assert!(matches!(measure::compare(&a, &b), Err(Error::MixedOrigin)));
        let b = Measurement::new(
            "B",
            white.clone(),
            Method::new(Geometry::D8Sci, Backing::Opaque, Uv::Included, "other").unwrap(),
            Input::Lab([50., 0., 0.]),
            Origin::Synthetic,
            true,
        )
        .unwrap();
        assert!(matches!(measure::compare(&a, &b), Err(Error::IncompatibleMethod)));
        assert!(matches!(
            Measurement::new(
                "scope",
                white.clone(),
                method.clone(),
                Input::Lab([50., 0., 0.]),
                Origin::Synthetic,
                false
            ),
            Err(Error::Scope)
        ));
        assert!(matches!(
            Measurement::new(
                "NaN",
                white.clone(),
                method.clone(),
                Input::Lab([f64::NAN, 0., 0.]),
                Origin::Synthetic,
                true
            ),
            Err(Error::Input)
        ));
        assert!(Condition::declared(Illuminant::D65, Observer::Cie1931, f64::NAN, 108.883, "").is_err());
        let index = chip("10RP 1/12");
        let reference = measure::reference(index).unwrap();
        assert!(!munsell::chips()[index].in_gamut);
        assert!(matches!(measure::compare_reference(&a, index), Err(Error::AtlasCondition)));
        let actual = Measurement::new(
            "exact C/2 synthetic",
            Condition::atlas_c2(),
            method,
            Input::Xyz(reference.xyz),
            Origin::Synthetic,
            true,
        )
        .unwrap();
        let nearest = measure::nearest_reference(&actual).unwrap();
        assert_eq!(nearest.reference.index, index); // object-colorimetry search includes OOG.
        close(nearest.difference.de00, 0., 1e-9);
        assert_eq!(measure::compare_reference(&actual, index).unwrap().reference, reference);
    }

    #[test]
    fn actual_canvas_study_math_coverage_alpha_rank_and_immutable_source() {
        let straight = vec![255, 0, 0, 128, 0, 255, 0, 0, 0, 0, 255, 255];
        let premult = vec![128, 0, 0, 128, 0, 0, 0, 0, 0, 0, 255, 255];
        let before = straight.clone();
        let mut options = roi(3, 1);
        let a = science::analyze(3, 1, &straight, Encoding::SrgbStraightRgba8, &options).unwrap();
        let b = science::analyze(3, 1, &premult, Encoding::SrgbPremultipliedRgba8, &options).unwrap();
        assert_eq!(a, b);
        assert_eq!((a.included, a.contrasts.weight), (2, 383));
        close(f64::from(a.contrasts.mean_luminance), (0.2126 * 128. + 0.0722 * 255.) / 383., 2e-6);
        let summary = science::analyze_summary(3, 1, &straight, Encoding::SrgbStraightRgba8, &options).unwrap();
        assert_eq!((summary.included, summary.contrasts), (a.included, a.contrasts));
        let swatches = science::region_swatches(3, 1, &straight, Encoding::SrgbStraightRgba8, &options, 8).unwrap();
        assert_eq!(
            swatches.iter().map(|s| (s.rgb, s.count, s.weight)).collect::<Vec<_>>(),
            [(0x0000ff, 1, 255), (0xff0000, 1, 128)]
        );
        for swatch in &swatches {
            assert!(munsell::chips()[swatch.nearest].in_gamut);
            assert_eq!(munsell::nearest(swatch.rgb), Some((swatch.nearest, swatch.delta_e00)));
        }
        options.alpha = AlphaPolicy::CompositeOnNeutral(255);
        let white = science::analyze(3, 1, &straight, Encoding::SrgbStraightRgba8, &options).unwrap();
        assert_eq!((white.included, white.contrasts.weight), (3, 765));
        close(f64::from(white.levels[0].luminance[1]), 1., 2e-6);
        close(f64::from(white.levels[0].luminance[0]), 0.2126 * 128. / 255. + 127. / 255., 2e-6);
        assert_ne!(a, white);
        assert_eq!(straight, before);

        let step = [0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255];
        let mut o = roi(4, 1);
        o.bands = vec![0.5];
        let r = science::analyze(4, 1, &step, Encoding::SrgbStraightRgba8, &o).unwrap();
        assert_eq!((r.histogram[0], r.histogram[255]), (2, 2));
        assert_eq!(r.quantiles, [0., 0., 0., 1., 1.]);
        assert_eq!(r.band_indices, [0, 0, 1, 1]);
        close(f64::from(r.contrasts.mean_luminance), 0.5, 2e-6);
        let right = AnalysisOptions::new(Region { x: 2, y: 0, width: 2, height: 1 });
        let left = science::analyze(4, 1, &step, Encoding::SrgbStraightRgba8, &roi(2, 1)).unwrap();
        let right = science::analyze(4, 1, &step, Encoding::SrgbStraightRgba8, &right).unwrap();
        let compare = science::compare_regions(&left, &right);
        assert_eq!((compare.delta_luminance, compare.michelson_mean), (1., 1.));
        assert_eq!(science::compare_regions(&left, &left).mean_oklab_distance, 0.);
    }

    #[test]
    fn unsupported_profile_invalid_numeric_roi_alpha_and_length_refuse_without_mutation() {
        let s = vec![255, 0, 0, 255];
        let before = s.clone();
        let enc = Encoding::SrgbStraightRgba8;
        for encoding in [Encoding::DisplayP3Rgba8, Encoding::Unsupported] {
            assert_eq!(science::analyze(1, 1, &s, encoding, &roi(1, 1)), Err(AnalysisError::UnsupportedEncoding));
            assert_eq!(
                science::region_swatches(1, 1, &s, encoding, &roi(1, 1), 8),
                Err(AnalysisError::UnsupportedEncoding)
            );
        }
        assert_eq!(science::analyze(1, 1, &s[..3], enc, &roi(1, 1)), Err(AnalysisError::InvalidLength));
        assert_eq!(science::analyze(1, 1, &s, enc, &roi(2, 1)), Err(AnalysisError::InvalidRegion));
        let mut options = roi(1, 1);
        for bands in [vec![f32::NAN], vec![0.5, 0.5], vec![1.], vec![0.], vec![0.7, 0.4]] {
            options.bands = bands;
            assert_eq!(science::analyze(1, 1, &s, enc, &options), Err(AnalysisError::InvalidBands));
        }
        assert_eq!(
            science::analyze(1, 1, &[129, 0, 0, 128], Encoding::SrgbPremultipliedRgba8, &roi(1, 1)),
            Err(AnalysisError::InvalidPremultiplication)
        );
        assert_eq!(science::analyze(1, 1, &[255, 0, 0, 0], enc, &roi(1, 1)), Err(AnalysisError::Empty));
        assert_eq!(science::analyze_summary(1, 1, &[255, 0, 0, 0], enc, &roi(1, 1)), Err(AnalysisError::Empty));
        assert_eq!(s, before);
    }
}

// Full shared core only. The standalone numerical runner extracts the exact
// module above, without modifying its tests or the actual numerical functions.
mod full_core_session {
    use menrva_core::{
        CanvasSession, NativeAtlasStudyReference, NativeAtlasStudyRoute, NativeAtlasTarget, ScientificRegionPalette,
        ScientificRoute, ScientificSnapshot, ScientificSnapshotError, ScientificSource, ThumbnailImage, picture_png,
        scientific_analysis::{AlphaPolicy, AnalysisOptions, Encoding, Region},
        viewing_conditions::{ViewingConditions, appearance},
    };
    use std::sync::Arc;

    #[derive(Debug, PartialEq)]
    struct State {
        brush: (u64, u32, u32, String),
        colour: Vec<f32>,
        profile: String,
        dimensions: (u32, u32),
        background: (f32, f32, f32, bool),
        sliders: (f32, f32, f32),
        history: (u64, Option<u64>, bool, bool, u64),
        picture: Option<Vec<u8>>,
    }
    fn state(s: &CanvasSession) -> State {
        let brush = s.current_brush();
        let info = s.info();
        let b = s.background();
        State {
            brush: (brush.id, brush.set, brush.index, brush.name),
            colour: s.color(),
            profile: s.profile(),
            dimensions: (info.width, info.height),
            background: (b.r, b.g, b.b, b.visible),
            sliders: (info.size, info.opacity, s.brush_pressure()),
            history: (s.edits(), s.edits_saved(), info.can_undo, info.can_redo, info.revision),
            picture: s.reference_picture(),
        }
    }

    #[test]
    fn actual_signature_and_builtin_canvas_reference_profile_and_brush_custody() {
        let _: fn(&CanvasSession) -> NativeAtlasTarget = CanvasSession::native_atlas_target;
        let _: fn(&NativeAtlasTarget, u32) -> Option<NativeAtlasStudyReference> = NativeAtlasTarget::study_reference;
        let _: fn(&CanvasSession, u32) -> Option<u32> = CanvasSession::reference_display_rgb_to_canvas;
        let _: fn(&CanvasSession, ScientificSource) -> Result<ScientificSnapshot, ScientificSnapshotError> =
            CanvasSession::scientific_snapshot;
        let _: fn(
            &Arc<CanvasSession>,
            &ScientificSnapshot,
            &AnalysisOptions,
        ) -> Result<ScientificRegionPalette, String> = CanvasSession::prepare_scientific_region_palette;
        let a = CanvasSession::new(8, 8);
        let b = CanvasSession::new(8, 8);
        let raw = 0xa06040;
        let srgb = "sRGB IEC61966-2.1";
        assert!(b.set_new_profile(srgb.to_owned()));
        a.set_color(160. / 255., 96. / 255., 64. / 255.);
        a.set_brush_size(0.2);
        a.set_brush_opacity(0.8);
        for (profile, want, outside) in
            [(srgb, raw, false), ("Display P3", 0xaa5c38, true), ("sRGB v4 ICC Appearance", raw, false)]
        {
            assert!(a.set_new_profile(profile.to_owned()));
            let before = state(&a);
            let owner = a.native_atlas_target();
            let report = owner.study_reference(raw).unwrap();
            assert_eq!((report.encoded_rgb, report.srgb, report.profile.as_str()), (raw, want, profile));
            assert_eq!(report.route, NativeAtlasStudyRoute::BuiltinRgb { outside_srgb: false });
            assert_eq!(
                owner.study_reference(0xff0000).unwrap().route,
                NativeAtlasStudyRoute::BuiltinRgb { outside_srgb: outside }
            );
            assert!(report.icc_whites().is_none() && report.icc_sha256().is_none() && !report.uses_white_override());
            assert!(appearance(report.srgb, ViewingConditions::default()).is_some());
            let converted = a.reference_display_rgb_to_canvas(raw).unwrap();
            assert_eq!(converted, if outside { 0x976346 } else { raw });
            assert!(a.native_atlas_target() == owner);
            assert!(a.native_atlas_target() != b.native_atlas_target());
            assert_eq!(state(&a), before);
        }
        let before = state(&a);
        assert!(matches!(a.scientific_snapshot(ScientificSource::Canvas), Err(ScientificSnapshotError::Unavailable)));
        assert_eq!(state(&a), before);
    }

    #[test]
    fn actual_reference_proxy_palette_reads_refuse_tampering_foreign_and_stale_identity() {
        let a = CanvasSession::new(8, 8);
        let b = CanvasSession::new(8, 8);
        let src = ScientificSource::Reference(0);
        let rgba = vec![255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, 50, 60, 70, 255];
        let png = picture_png(&ThumbnailImage { width: 2, height: 2, rgba: rgba.clone() }, &[]).unwrap();
        let before = state(&a);
        assert!(a.prepare_reference_picture_png(b"not png".to_vec()).is_none());
        let staged = a.prepare_reference_picture_png(png.clone()).unwrap();
        assert_eq!(state(&a), before);
        assert!(!b.commit_prepared_reference_picture_at(0, Arc::clone(&staged)));
        assert!(a.commit_prepared_reference_picture_at(0, Arc::clone(&staged)));
        assert!(!a.commit_prepared_reference_picture_at(0, staged));
        let receipt = a.reference_picture_snapshot_at(0).unwrap();
        assert_eq!(receipt.png(), png);
        let stamp = a.scientific_stamp(src).unwrap();
        let before = state(&a);
        let captured = a.scientific_snapshot(src).unwrap();
        assert_eq!(captured.stamp, stamp);
        assert_eq!(
            (captured.stamp.route, captured.encoding, captured.source_dimensions),
            (ScientificRoute::ReferenceProxySrgb, Encoding::SrgbStraightRgba8, [2, 2])
        );
        assert_eq!((captured.pixels.width, captured.pixels.height), (2, 2));
        assert_eq!(captured.pixels.rgba, rgba);
        let o = AnalysisOptions::new(Region { x: 0, y: 0, width: 2, height: 2 });
        let draft = a.prepare_scientific_region_palette(&captured, &o).unwrap();
        assert_eq!(draft.source_encoding(), Encoding::SrgbStraightRgba8);
        assert_eq!(draft.alpha_policy(), AlphaPolicy::ExcludeTransparent);
        assert_eq!(
            draft.entries().iter().map(|e| (e.rgb, e.count, e.weight)).collect::<Vec<_>>(),
            [(0x323c46, 1, 255), (0xff0000, 1, 255), (0x00ff00, 1, 128)]
        );
        let mut changed = captured.clone();
        changed.pixels.rgba[0] ^= 1;
        assert!(a.prepare_scientific_region_palette(&changed, &o).is_err());
        let mut changed = captured.clone();
        changed.source_dimensions = [1, 4];
        assert!(a.prepare_scientific_region_palette(&changed, &o).is_err());
        let mut changed = captured.clone();
        changed.encoding = Encoding::SrgbPremultipliedRgba8;
        assert!(a.prepare_scientific_region_palette(&changed, &o).is_err());
        let mut changed = captured.clone();
        changed.stamp.profile.push('X');
        assert!(a.prepare_scientific_region_palette(&changed, &o).is_err());
        assert!(a.reference_picture_snapshot_matches_at(0, Arc::clone(&receipt)));
        b.set_reference_picture(png.clone());
        assert!(!b.reference_picture_snapshot_matches_at(0, Arc::clone(&receipt)));
        assert!(b.prepare_scientific_region_palette(&captured, &o).is_err());
        assert_eq!(state(&a), before);
        // Identical replacement is a new owner receipt; stale copied data
        // cannot be retitled as a fresh scientific palette.
        a.set_reference_picture(png);
        assert!(!a.reference_picture_snapshot_matches_at(0, receipt));
        assert!(a.prepare_scientific_region_palette(&captured, &o).is_err());
        assert_ne!(a.scientific_stamp(src).unwrap(), stamp);
        let after = state(&a);
        assert!(matches!(
            a.scientific_snapshot(ScientificSource::Reference(99)),
            Err(ScientificSnapshotError::Unavailable)
        ));
        assert_eq!(state(&a), after);
    }
}
