//! Public colour pipeline acceptance for the experimental native port.
//! Actual source gradient sampling, CPU study swatches and detached profile
//! diagnostics; no replacement algorithms, display calibration or GPU proof.
#![cfg(feature = "core-adapter")]

mod numerical {
    use menrva_core::{
        GradientInfo, GradientSampler, GradientStop, ViewStudy, gradient_colour_at, gradient_preview_row,
    };

    fn gradient(a: u32, b: u32, mode: u32) -> GradientInfo {
        // Deliberately preserve authored order (not library migration).
        GradientInfo {
            name: "synthetic asymmetric test".to_owned(),
            stops: vec![GradientStop { position: 1., rgb: b }, GradientStop { position: 0., rgb: a }],
            interpolation: mode,
        }
    }

    // Independently generated encoded RGB8 references: IEC sRGB transfer,
    // D65 primary-derived sRGB↔P3 matrices, published rectangular OKLab
    // forward matrices and their independent double-precision inverses.
    // Legacy preview uses existing truncation, not renderer-table rounding.
    const ASYMMETRIC: [[u32; 7]; 4] = [
        [0x23c7a9, 0x39b39e, 0x50a093, 0x7d7a7d, 0xaa5467, 0xc1415c, 0xd82e51],
        [0x23c7a9, 0x59bca1, 0x77b099, 0xa09586, 0xbf7070, 0xcc5762, 0xd82e51],
        [0x23c7a9, 0x64b99e, 0x83aa93, 0xab8b7d, 0xc56667, 0xcf4f5c, 0xd82e51],
        [0x23c7a9, 0x5fba9e, 0x7eac93, 0xa68e7d, 0xc26967, 0xce515c, 0xd82e51],
    ];
    const PRIMARY: [[u32; 7]; 4] = [
        [0xff0000, 0xdf001f, 0xbf003f, 0x7f007f, 0x3f00bf, 0x1f00df, 0x0000ff],
        [0xff0000, 0xf00063, 0xe10089, 0xbc00bc, 0x8900e1, 0x6300f0, 0x0000ff],
        [0xff0000, 0xe2384b, 0xc6496d, 0x8c53a2, 0x5147d2, 0x3036e8, 0x0000ff],
        [0xff0000, 0xe33a49, 0xc84c6b, 0x9156a0, 0x574ad0, 0x3638e8, 0x0000ff],
    ];
    const SAMPLES: [usize; 7] = [0, 32, 64, 128, 192, 224, 256];

    #[test]
    fn actual_opaque_gradient_sampler_all_modes_and_independent_asymmetric_vectors() {
        for (a, b, wants) in [(0x23c7a9, 0xd82e51, ASYMMETRIC), (0xff0000, 0x0000ff, PRIMARY)] {
            for (mode, want) in wants.into_iter().enumerate() {
                let g = gradient(a, b, mode as u32);
                let original = g.clone();
                let sampler = GradientSampler::new(&g);
                let row = gradient_preview_row(g.clone()).unwrap();
                assert_eq!((row.len(), row[0], row[256]), (257, a, b));
                for (i, &value) in row.iter().enumerate() {
                    let p = i as f32 / 256.;
                    assert_eq!(sampler.colour_at(p), value, "mode {mode}, sample {i}");
                    assert_eq!(gradient_colour_at(&g, p), value, "mode {mode}, sample {i}");
                }
                for (i, expected) in SAMPLES.into_iter().zip(want) {
                    assert_eq!(row[i], expected, "endpoint {a:06x}->{b:06x}, mode {mode}, sample {i}");
                }
                assert_eq!(sampler.colour_at(-0.1), a);
                assert_eq!(sampler.colour_at(1.1), b);
                assert_eq!(g, original);
            }
        }
        // Preserve exact historical preview truncation rather than silently
        // swapping in a different encoded interpolation or renderer grid.
        for (mode, midpoint) in [(0, 0x7f7f7f), (1, 0xbcbcbc), (2, 0x636363), (3, 0x636363)] {
            let g = gradient(0, 0xffffff, mode);
            let row = gradient_preview_row(g.clone()).unwrap();
            assert_eq!((row[0], row[128], row[256]), (0, midpoint, 0xffffff));
            assert_eq!(gradient_colour_at(&g, 0.5), midpoint);
        }
    }

    #[test]
    fn repeated_stops_stable_order_and_bounded_preview_refuses_alpha_and_invalid_input() {
        for mode in 0..=3 {
            let g = GradientInfo {
                name: "duplicate stops".to_owned(),
                interpolation: mode,
                stops: vec![
                    GradientStop { position: 1., rgb: 0xabcdef },
                    GradientStop { position: 0.5, rgb: 0x123456 },
                    GradientStop { position: 0., rgb: 0x000000 },
                    GradientStop { position: 0.5, rgb: 0x654321 },
                ],
            };
            let old = g.clone();
            let sampler = GradientSampler::new(&g);
            let row = gradient_preview_row(g.clone()).unwrap();
            // First stop in stable source order at an exact duplicate.
            assert_eq!(gradient_colour_at(&g, 0.5), 0x123456);
            assert_eq!(sampler.colour_at(0.5), 0x123456);
            assert_eq!(row[128], 0x123456);
            // Just after that exact stop, the second duplicate owns the interval.
            assert_ne!(row[129], 0x123456);
            assert_eq!(row[129], sampler.colour_at(129. / 256.));
            assert_eq!(g, old);
            let mut sorted = g.clone();
            sorted.stops.sort_by(|a, b| a.position.total_cmp(&b.position));
            assert_eq!(gradient_preview_row(sorted), Some(row));
        }
        let base = gradient(0x123456, 0xabcdef, 1);
        let mut bad = base.clone();
        bad.interpolation = 99;
        assert!(gradient_preview_row(bad.clone()).is_none());
        // The compatibility scalar function intentionally resolves an
        // unknown interpolation code as encoded. Never use it as UI validation.
        assert_eq!(gradient_colour_at(&bad, 0.5), gradient_colour_at(&gradient(0x123456, 0xabcdef, 0), 0.5));
        for position in [f32::NAN, f32::INFINITY, -0.01, 1.01] {
            let mut invalid = base.clone();
            invalid.stops[0].position = position;
            assert!(gradient_preview_row(invalid).is_none());
        }
        for value in [0x01000000, 0xff123456, 0xffffffff] {
            let mut invalid = base.clone();
            invalid.stops[0].rgb = value;
            assert!(gradient_preview_row(invalid).is_none(), "ARGB is not an opaque RGB stop: {value:08x}");
        }
        let mut bad = base.clone();
        bad.stops.clear();
        assert!(gradient_preview_row(bad.clone()).is_none());
        bad.stops.push(GradientStop { position: 0.5, rgb: 0 });
        assert!(gradient_preview_row(bad.clone()).is_none());
        bad.stops.resize(4097, GradientStop { position: 0.5, rgb: 0 });
        assert!(gradient_preview_row(bad).is_none());
        assert_eq!(base, gradient(0x123456, 0xabcdef, 1));
    }

    #[test]
    fn actual_view_only_cpu_value_studies_use_equal_munsell_value_not_encoded_rgb_bins() {
        let neutral = [0, 28, 49, 72, 96, 121, 147, 173, 200, 227, 255];
        for (i, n) in neutral.into_iter().enumerate() {
            assert_eq!(ViewStudy::Value11.reference(i), Some((i as f64, n)));
            assert_eq!(ViewStudy::Value11.swatch([n; 3]), [n; 3]);
        }
        assert_eq!(ViewStudy::Value3.reference(1), Some((5., 121)));
        assert_eq!(ViewStudy::Value5.reference(1), Some((2.5, 60)));
        assert_eq!(ViewStudy::Value5.reference(3), Some((7.5, 187)));
        for mode in [ViewStudy::Value3, ViewStudy::Value5, ViewStudy::Value11] {
            assert!(mode.reference(mode.bands().unwrap()).is_none());
            assert_eq!(mode.swatch([0; 3]), [0; 3]);
            assert_eq!(mode.swatch([255; 3]), [255; 3]);
            let sample = mode.swatch([237, 23, 181]);
            assert_eq!(sample, [sample[0]; 3]);
        }
        assert_eq!(ViewStudy::Off.swatch([237, 23, 181]), [237, 23, 181]);
        assert!(ViewStudy::Off.reference(0).is_none());
    }

    #[test]
    fn actual_cpu_cvd_swatch_published_linear_srgb_vectors_and_neutral_invariance() {
        // Machado Oliveira Fernandes 2009, source's independently checked
        // published 0.5/1.0 matrices and sRGB EOTF/OETF RGB8 vectors.
        let input = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [125, 70, 200], [128, 128, 128], [255, 255, 255]];
        let comparisons = [
            (ViewStudy::Protan50, [[180, 86, 0], [215, 237, 0], [0, 70, 255], [67, 92, 202], [128; 3], [255; 3]]),
            (ViewStudy::Protan100, [[109, 95, 0], [255, 229, 0], [0, 89, 255], [0, 101, 204], [128; 3], [255; 3]]),
            (ViewStudy::Deutan50, [[195, 118, 0], [205, 229, 46], [0, 54, 253], [69, 92, 198], [128; 3], [255; 3]]),
            (ViewStudy::Deutan100, [[163, 144, 0], [239, 214, 58], [0, 61, 251], [0, 99, 197], [128; 3], [255; 3]]),
            (ViewStudy::Tritan50, [[255, 0, 19], [46, 250, 137], [0, 62, 224], [119, 82, 178], [128; 3], [255; 3]]),
            (ViewStudy::Tritan100, [[255, 0, 15], [0, 247, 217], [0, 107, 150], [108, 100, 129], [128; 3], [255; 3]]),
        ];
        let original = input;
        for (mode, expected) in comparisons {
            for (rgb, want) in input.into_iter().zip(expected) {
                assert_eq!(mode.swatch(rgb), want, "{mode:?} {rgb:?}");
            }
            assert_eq!(mode.swatch([0; 3]), [0; 3]);
            assert!(mode.bands().is_none() && mode.reference(0).is_none());
            assert!(mode.matrix().is_some());
        }
        assert_eq!(input, original);
        // Tritan modes are anomaly numerical approximations, not diagnoses
        // or an individualized/tritanopia perception simulation.
        assert_eq!(ViewStudy::ALL.len(), 10);
    }
}

// Actual public complete-core entrypoints. Never execute these procedures
// against an extracted numerical module or a metadata-only API projection.
mod full_core_session {
    use menrva_core::{
        CanvasSession, GradientInfo, GradientStop, ProfileCapabilityProof, ProfileProof, ThumbnailImage, ViewStudy,
        convert_color, gradient_colour_at, gradient_preview_row, picture_png,
    };

    const SRGB: &str = "sRGB IEC61966-2.1";
    const P3: &str = "Display P3";
    const PRESS: &str = "Generic CMYK";

    #[derive(Debug, PartialEq)]
    struct Authoring {
        brush: (u64, u32, u32, String),
        colour: Vec<f32>,
        profile: String,
        dimensions: (u32, u32),
        background: (f32, f32, f32, bool),
        sliders: (f32, f32, f32),
        history: (u64, Option<u64>, bool, bool, u64),
        picture: Option<Vec<u8>>,
    }
    fn authoring(s: &CanvasSession) -> Authoring {
        let b = s.current_brush();
        let i = s.info();
        let bg = s.background();
        Authoring {
            brush: (b.id, b.set, b.index, b.name),
            colour: s.color(),
            profile: s.profile(),
            dimensions: (i.width, i.height),
            background: (bg.r, bg.g, bg.b, bg.visible),
            sliders: (i.size, i.opacity, s.brush_pressure()),
            history: (s.edits(), s.edits_saved(), i.can_undo, i.can_redo, i.revision),
            picture: s.reference_picture(),
        }
    }

    #[test]
    fn actual_read_only_soft_proof_distinguishes_conversion_assignment_and_press_custody() {
        let _: fn(&CanvasSession, u32, &str) -> Option<ProfileProof> = CanvasSession::profile_proof;
        let _: fn(&CanvasSession, u32, &str) -> Option<ProfileCapabilityProof> =
            CanvasSession::profile_capability_proof;
        let s = CanvasSession::new(8, 8);
        assert!(s.set_new_profile(SRGB.to_owned()));
        s.set_color(181. / 255., 74. / 255., 37. / 255.);
        s.set_brush_size(0.35);
        s.set_brush_opacity(0.6);
        let rgba = vec![14, 91, 207, 255, 12, 42, 80, 128];
        let png = picture_png(&ThumbnailImage { width: 2, height: 1, rgba }, &[]).unwrap();
        s.set_reference_picture(png.clone());
        let before = authoring(&s);
        let rgb = 0xb54a25;
        let report = s.profile_proof(rgb, P3).unwrap();
        // Independently primary-derived D65 matrix reference for asymmetric RGB.
        assert_eq!(
            (
                report.source_profile.as_str(),
                report.source_encoding.as_str(),
                report.target_profile.as_str(),
                report.input_rgb
            ),
            (SRGB, SRGB, P3, rgb)
        );
        assert_eq!(
            (report.converted_rgb, report.assigned_srgb, report.before_srgb, report.after_srgb),
            (Some(0xa85130), Some(0xc44012), rgb, rgb)
        );
        assert_eq!(report.display_delta_e00, 0.);
        assert!(report.inks.is_none() && report.returned_rgb.is_none());
        let identity = s.profile_proof(rgb, SRGB).unwrap();
        assert_eq!(identity.converted_rgb, Some(rgb));
        assert_eq!(identity.display_delta_e00, 0.);
        assert_eq!(s.profile_proof(rgb | 0xff000000, SRGB), Some(identity));
        assert_eq!(convert_color(rgb, SRGB.to_owned(), P3.to_owned()), 0xa85130);
        assert_eq!(convert_color(rgb, P3.to_owned(), SRGB.to_owned()), 0xc44012);
        // Legacy public conversion intentionally leaves unknown names unchanged;
        // qualification must use actual diagnostic None, never infer success.
        assert_eq!(convert_color(rgb, "unknown profile".to_owned(), P3.to_owned()), rgb);
        assert!(s.profile_proof(rgb, "unknown profile").is_none());
        assert!(s.profile_capability_proof(rgb, "unknown profile").is_none());
        let capability = s.profile_capability_proof(rgb, P3).unwrap();
        assert!(capability.matrix.is_some());
        assert!(!capability.source_rgb.generated_fallback && !capability.target.generated_fallback);
        assert_eq!(capability.source_rgb.pcs_white, [0.9642, 1., 0.8249]);
        assert_eq!(capability.target.pcs_white, [0.9642, 1., 0.8249]);
        assert!(capability.source_rgb.media_white.is_some());
        let press = s.profile_proof(rgb, PRESS).unwrap();
        assert!(press.converted_rgb.is_none() && press.assigned_srgb.is_none());
        assert!(press.inks.unwrap().iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
        assert!(press.returned_rgb.is_some());
        assert!(press.display_delta_e00.is_finite());
        let cap = s.profile_capability_proof(rgb, PRESS).unwrap();
        assert!(cap.matrix.is_none());
        assert_eq!(cap.target.device.channels(), 4);
        assert!(cap.route.contains("no device gamut proof"));
        assert_eq!(authoring(&s), before);

        // Same numeric red in wider P3 lies outside the sRGB matrix cube.
        // This is not a printer or monitor gamut/ICC CLUT boundary claim.
        assert!(s.set_new_profile(P3.to_owned()));
        let before = authoring(&s);
        let cap = s.profile_capability_proof(0xff0000, SRGB).unwrap();
        let matrix = cap.matrix.unwrap();
        assert_eq!((matrix.source.name(), matrix.target.name()), (P3, SRGB));
        assert!(matrix.outside());
        assert_eq!((matrix.above, matrix.below), ([true, false, false], [false, true, true]));
        for (got, want) in
            matrix.target_linear.into_iter().zip([1.2249401762805598, -0.04205695470968803, -0.01963755459033445])
        {
            assert!((f64::from(got) - want).abs() < 1e-6);
        }
        assert!(cap.source_press.is_none());
        assert_eq!(authoring(&s), before);
    }

    #[test]
    fn actual_transient_view_studies_and_gradient_preview_never_change_authoring_state() {
        let _: fn(&CanvasSession, ViewStudy) -> bool = CanvasSession::set_view_study;
        let s = CanvasSession::new(8, 8);
        assert!(s.set_new_profile(P3.to_owned()));
        s.set_color(0.23, 0.63, 0.91);
        s.set_brush_size(0.4);
        s.set_brush_opacity(0.55);
        let picture = picture_png(&ThumbnailImage { width: 1, height: 1, rgba: vec![20, 140, 245, 255] }, &[]).unwrap();
        s.set_reference_picture(picture);
        let before = authoring(&s);
        assert!(s.view_study_available());
        assert_eq!(s.view_study(), ViewStudy::Off);
        s.set_grey_view(true);
        assert!(s.grey_view());
        for mode in ViewStudy::ALL.into_iter().filter(|m| *m != ViewStudy::Off) {
            assert!(s.set_view_study(mode));
            assert_eq!(s.view_study(), mode);
            assert!(!s.grey_view());
            // CPU reference only: does not replace or exercise actual GPU.
            let _ = mode.swatch([20, 140, 245]);
            assert_eq!(authoring(&s), before);
        }
        s.set_grey_view(true);
        assert_eq!(s.view_study(), ViewStudy::Off);
        assert!(s.grey_view());
        s.set_grey_view(false);
        assert!(s.set_view_study(ViewStudy::Off));
        let g = GradientInfo {
            name: "detached model preview".to_owned(),
            stops: vec![GradientStop { position: 0., rgb: 0x23c7a9 }, GradientStop { position: 1., rgb: 0xd82e51 }],
            interpolation: 3,
        };
        let frozen = g.clone();
        assert_eq!(gradient_preview_row(g.clone()).unwrap()[128], gradient_colour_at(&g, 0.5));
        assert_eq!(g, frozen);
        assert_eq!(authoring(&s), before);
    }
}
