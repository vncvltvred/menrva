//! Exact final-engine and actual native owner witness for discarded
//! provisional Stamp output. The reference calls the original add() for
//! every sample; the only production difference is the quiet sample sink.
use super::*;
use crate::history_size_tests::{gpu, new_canvas};

fn builder(settings: WetSettings, diameter: f32, pointer: Pointer, input: InputSettings) -> StrokeBuilder {
    let preset = settings.bristle.preset();
    let mut brush = live_oil::brush(preset);
    if settings.continuous_contact {
        brush.shape.follow = 0.;
    }
    let model = menrva_engine::oil_bristle::BrushContact::new(preset.bristle_parameters().unwrap()).unwrap();
    let builder = StrokeBuilder::with_seed(brush, diameter, pointer, 17)
        .scaled(1.0)
        .with_input(input)
        .on_view_turned(0.13)
        .on_canvas_made_turned(1);
    if settings.continuous_contact {
        builder.with_continuous_oil_ribbon(model, settings.ribbon_strain).unwrap()
    } else {
        builder.with_oil_bristle(model)
    }
}
fn bits(s: &Stamp) -> [u32; 6] {
    [s.center.x, s.center.y, s.radius, s.roundness, s.angle, s.alpha].map(f32::to_bits)
}
fn samples() -> Vec<Sample> {
    (0..34)
        .map(|i| Sample {
            pos: if i < 17 {
                Vec2::new(28. + i as f32 * 1.7, 46.)
            } else {
                Vec2::new(55.2, 46. + (i - 16) as f32 * 1.5)
            },
            pressure: if i < 8 {
                0.2
            } else if i < 16 {
                0.9
            } else if i < 21 {
                0.4
            } else {
                0.8
            },
            tilt: 0.15 + (i % 8) as f32 * 0.13,
            azimuth: 0.7 + (i % 5) as f32 * 0.2,
            roll: 0.04 * i as f32,
            time_ms: 100. + f64::from(i / 2) * 8., // duplicate times and actual order
        })
        .collect()
}
fn compare_settled_engine_fixture(
    settings: WetSettings,
    pointer: Pointer,
    input: InputSettings,
    a: &[Sample],
) -> (usize, usize) {
    let mut earlier = builder(settings, 14., pointer, input.clone());
    let mut quiet = builder(settings, 14., pointer, input);
    let (mut prior_counts, mut actual_counts) = (Vec::new(), Vec::new());
    let mut provisional = 0usize;
    let before = settled_material_stamps(&mut earlier, a, |b, s| {
        assert_eq!(s.len(), 1);
        provisional += b.add(s).len();
        prior_counts.push(b.stamp_count());
    })
    .unwrap();
    let after = settled_material_stamps(&mut quiet, a, |b, s| {
        assert_eq!(s.len(), 1);
        b.add_quietly(s);
        actual_counts.push(b.stamp_count());
    })
    .unwrap();
    assert_eq!(prior_counts, actual_counts);
    assert_eq!(prior_counts.len(), a.len());
    assert_eq!(before, after);
    assert_eq!(before.iter().map(bits).collect::<Vec<_>>(), after.iter().map(bits).collect::<Vec<_>>());
    assert_eq!(quiet.bounds(), earlier.bounds());
    assert_eq!(quiet.length().to_bits(), earlier.length().to_bits());
    if settings.continuous_contact {
        assert_eq!(earlier.settled_oil_footprints().unwrap(), quiet.settled_oil_footprints().unwrap());
    }
    (provisional, before.len())
}

#[test]
fn wet_settled_stamp_quiet_exact_every_engine_field_and_footprint() {
    let input = InputSettings {
        stabilization: 0.18,
        motion_filtering: 0.22,
        pressure_smoothing: 0.26,
        ..InputSettings::default()
    };
    let modes = [(false, 0), (true, 0), (true, 736)];
    let mut a = samples();
    a.insert(7, Sample::at(Vec2::new(f32::NAN, 0.), 0.7, 123.));
    // Engine skips a nonfinite input in both sinks; native Pending separately
    // refuses invalid mapped real input. Filtering/streamline may also hold
    // the entire short input until finish, so add() need not emit a stamp.
    let mut filtered_provisional = [0usize; 3];
    let mut filtered_final = [0usize; 3];
    let mut cases = 0;
    for bristle in WetBristle::ALL {
        for (mode, (enabled, strain)) in modes.into_iter().enumerate() {
            for pointer in [Pointer::Stylus, Pointer::Finger, Pointer::Mouse] {
                let settings = WetSettings {
                    bristle,
                    continuous_contact: enabled,
                    ribbon_strain: strain,
                    ..WetSettings::default()
                };
                let (provisional, settled) = compare_settled_engine_fixture(settings, pointer, input.clone(), &a);
                filtered_provisional[mode] += provisional;
                filtered_final[mode] += settled;
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 27, "every original layout, mode and pointer combination");
    assert!(filtered_final.into_iter().all(|n| n > 0), "each mode has real final contact");

    // Independent positive controls for avoided work: a longer moving pen
    // with ordinary default input smoothing emits provisional output in each
    // mode. Keep the same exact final-field, count and footprint comparisons.
    let long: Vec<_> =
        (0..72).map(|i| Sample::at(Vec2::new(20. + i as f32 * 1.6, 46.), 0.85, 100. + i as f64 * 8.)).collect();
    let mut controls = [0usize; 3];
    for (mode, (enabled, strain)) in modes.into_iter().enumerate() {
        let settings = WetSettings {
            bristle: WetBristle::Round,
            continuous_contact: enabled,
            ribbon_strain: strain,
            ..WetSettings::default()
        };
        let (provisional, settled) =
            compare_settled_engine_fixture(settings, Pointer::Stylus, InputSettings::default(), &long);
        assert!(provisional > 0 && settled > 0, "long positive control mode {mode}");
        controls[mode] = provisional;
    }
    eprintln!(
        "WET QUIET: 27 exact original engine fixtures; filtered provisional {:?}, final {:?}; positive controls {:?}",
        filtered_provisional, filtered_final, controls
    );
}
#[test]
fn wet_settled_stamp_quiet_retains_per_sample_and_raster_sum_admission() {
    let settings = WetSettings { continuous_contact: false, ..WetSettings::default() };
    let mut a = builder(settings, 2., Pointer::Stylus, InputSettings::default());
    let mut b = builder(settings, 2., Pointer::Stylus, InputSettings::default());
    let input: Vec<_> = (0..1400)
        .map(|i| {
            let x = if i % 320 < 160 { i % 160 } else { 159 - i % 160 };
            Sample::at(Vec2::new(40. + x as f32, 40.), 0.9, 100. + i as f64 * 5.)
        })
        .collect();
    let (mut prior_counts, mut actual_counts) = (Vec::new(), Vec::new());
    let old = settled_material_stamps(&mut a, &input, |b, s| {
        let _ = b.add(s);
        prior_counts.push(b.stamp_count());
    });
    let new = settled_material_stamps(&mut b, &input, |b, s| {
        b.add_quietly(s);
        actual_counts.push(b.stamp_count());
    });
    assert_eq!(old, Err("Material stroke exceeds settled dab budget."));
    assert_eq!(new, old);
    assert_eq!(actual_counts, prior_counts);
    assert!(*actual_counts.last().unwrap() > 512);
    assert!(actual_counts.len() < input.len());
    assert!(actual_counts[..actual_counts.len() - 1].iter().all(|&n| n <= 512));
    // The separately enforced native raster work is the sum of actual
    // admitted dab ROIs, not just their tiny union area or final stamp count.
    let extent = planes::Extent::new(256, 256).unwrap();
    let mask = [255u8; 4];
    let tip = planes::Tip::new(2, &mask).unwrap();
    let dab = planes::Dab {
        center: [128.5, 128.5],
        radius: 60.,
        roundness: 1.,
        angle: 0.,
        alpha: 1.,
        opacity: 1.,
        flip: [false; 2],
    };
    let r = planes::dab_roi(extent, dab).unwrap().unwrap();
    let contact = path::ContactDab { dab, tip };
    let n = 1_048_576 / r.pixels();
    assert!(n > 0 && n < 512);
    assert!(path::bounds(extent, &vec![contact; n]).unwrap().is_some());
    assert_eq!(path::bounds(extent, &vec![contact; n + 1]), Err(path::Error::Budget));
    assert!(n * r.pixels() <= 1_048_576 && (n + 1) * r.pixels() > 1_048_576);
}

#[derive(Debug, PartialEq, Eq)]
struct Actual {
    visible: Vec<u8>,
    raw: Option<Vec<Vec<u8>>>,
    binding: Option<MaterialBinding>,
}
fn actual(s: &CanvasSession) -> Actual {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    st.flush();
    let id = st.doc.current();
    let (c, g) = (st.canvas.as_ref().unwrap(), st.gpu.as_ref().unwrap());
    let store = c.store(id);
    Actual {
        visible: c.read_layer(g, id).unwrap(),
        raw: store.map(|v| v.planes.iter().map(|id| c.read_layer(g, *id).unwrap()).collect()),
        binding: store.and_then(|v| v.material.clone()),
    }
}
fn native_samples(offset: f32) -> Vec<PenSample> {
    (0u32..24)
        .map(|i| PenSample {
            x: 27. + offset + i.min(13) as f32 * 1.5,
            y: 38. + i.saturating_sub(13) as f32 * 1.8,
            pressure: if i < 6 {
                0.24
            } else if i < 13 {
                0.92
            } else {
                0.54
            },
            tilt: 0.2 + (i % 6) as f32 * 0.13,
            orientation: 0.5 + i as f32 * 0.038,
            roll: 0.06 * i as f32,
            time_ms: 100. + f64::from(i) * 7.,
        })
        .collect()
}
fn draw_native(s: &CanvasSession, points: &[PenSample], reference: bool, predict: bool) -> usize {
    s.stroke_begin(PointerKind::Stylus, vec![points[0]]);
    if predict {
        s.stroke_predict(vec![PenSample { x: 94., y: 94., pressure: 1., ..points[1] }]);
    }
    // Send every real sample through the public native pen plumbing. The
    // lift contributes none, so the reference can select only its private
    // builder sink after the same accepted Pending input is frozen.
    s.stroke_add(points[1..].to_vec());
    let mut provisional = 0;
    {
        let mut st = s.shared.lock();
        s.shared.take_queued_input(&mut st);
        let p = st.wet_pending.as_ref().expect("actual pending native material input");
        assert_eq!(p.samples.len(), points.len());
        assert!(!p.refused);
        if reference {
            st.wet_end_using(&[], |b, s| {
                provisional += b.add(s).len();
            });
            assert!(st.wet_pending.is_none());
        }
    }
    // On the reference only, Pending has already been consumed by the
    // exact same wet_end_using owner. This public lift just closes the
    // ordinary stroke lifecycle; no second material edit can occur.
    s.stroke_end(Vec::new());
    provisional
}
fn native_fixture(mode: Option<bool>, continuous_contact: bool) {
    let gpu = gpu().expect("native settled material proof requires GPU");
    let s = new_canvas(&gpu, 96, 96);
    let palette = mode.map(|_| crate::oil_render::spectral_fixture_pair()[0].clone());
    let cure = (mode == Some(true)).then(CureSettings::default);
    let recipe = WetSettings {
        continuous_contact,
        ribbon_strain: if continuous_contact { 768 } else { 0 },
        stroke_load: 350_000,
        binder_share: 512,
        pickup: 256,
        deposit: 320,
        drag: 300,
        leveling: 120,
        ..WetSettings::default()
    };
    let activate = |r| {
        if mode.is_some() {
            s.set_bound_wet_material_settings(r, palette.clone(), cure)
        } else {
            s.set_wet_material_settings(Some(r))
        }
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.8);
    let brush = s.current_brush();
    let colour = s.color();
    assert!(activate(recipe));
    draw_native(&s, &native_samples(0.), false, true);
    assert!(s.wet_material_receipt().unwrap().deposited > 0);
    if mode == Some(true) {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 8 * 24));
    }
    let baseline = actual(&s);
    assert!(baseline.raw.is_some());
    let next = WetSettings { material: WetPigment::DeepBlue, ..recipe };
    assert!(activate(next));
    let points = native_samples(2.0);
    assert_eq!(draw_native(&s, &points, false, true), 0);
    let optimized = actual(&s);
    assert_ne!(optimized, baseline);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0 && receipt.picked > 0 && receipt.moved > 0);
    assert_eq!(receipt.continuous_dabs > 0, continuous_contact);
    assert!((82..96).all(|y| (82..96).all(|x| optimized.visible[(y * 96 + x) * 4 + 3] == 0)));
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), baseline);
    assert!(activate(next));
    assert!(draw_native(&s, &points, true, false) > 0);
    assert_eq!(actual(&s), optimized);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    // Refused real input still cannot change material owner or history.
    let history = s.shared.lock().canvas.as_ref().unwrap().history_at();
    s.stroke_begin(PointerKind::Stylus, vec![points[0]]);
    s.stroke_add(vec![PenSample { x: f32::NAN, ..points[1] }]);
    s.stroke_end(Vec::new());
    assert_eq!(actual(&s), optimized);
    assert_eq!(s.shared.lock().canvas.as_ref().unwrap().history_at(), history);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert!(s.take_wet_material_notice().is_some_and(|(n, e)| e && n.contains("refused")));
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), baseline);
    assert!(s.redo().is_some());
    assert_eq!(actual(&s), optimized);
    assert_eq!(s.current_brush(), brush);
    assert_eq!(s.color(), colour);
    assert_eq!(gpu.errors(), 0);
}
#[test]
fn native_wet_settled_stamp_quiet_same_artifact_cached_and_continuous() {
    native_fixture(None, false);
    native_fixture(None, true);
}
#[test]
#[ignore = "requires native GPU and original CIE D65 and 1931 2 degree source files"]
fn native_wet_settled_stamp_quiet_same_artifact_bound_and_aged() {
    native_fixture(Some(false), true);
    native_fixture(Some(true), true);
}
