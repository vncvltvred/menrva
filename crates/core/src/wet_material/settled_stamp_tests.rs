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
        builder.with_continuous_oil_contact_controls(model, settings.ribbon_strain, settings.bundle_cohesion).unwrap()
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
    let modes = [(false, 0, 0), (true, 0, 0), (true, 736, 0), (true, 0, 768), (true, 736, 768)];
    let mut a = samples();
    a.insert(7, Sample::at(Vec2::new(f32::NAN, 0.), 0.7, 123.));
    // Engine skips a nonfinite input in both sinks; native Pending separately
    // refuses invalid mapped real input. Filtering/streamline may also hold
    // the entire short input until finish, so add() need not emit a stamp.
    let mut filtered_provisional = [0usize; 5];
    let mut filtered_final = [0usize; 5];
    let mut cases = 0;
    for bristle in WetBristle::ALL {
        for (mode, (enabled, strain, cohesion)) in modes.into_iter().enumerate() {
            for pointer in [Pointer::Stylus, Pointer::Finger, Pointer::Mouse] {
                let settings = WetSettings {
                    bristle,
                    continuous_contact: enabled,
                    ribbon_strain: strain,
                    bundle_cohesion: cohesion,
                    ..WetSettings::default()
                };
                let (provisional, settled) = compare_settled_engine_fixture(settings, pointer, input.clone(), &a);
                filtered_provisional[mode] += provisional;
                filtered_final[mode] += settled;
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 45, "every original layout, mode and pointer combination");
    assert!(filtered_final.into_iter().all(|n| n > 0), "each mode has real final contact");

    // Independent positive controls for avoided work: a longer moving pen
    // with ordinary default input smoothing emits provisional output in each
    // mode. Keep the same exact final-field, count and footprint comparisons.
    let long: Vec<_> =
        (0..72).map(|i| Sample::at(Vec2::new(20. + i as f32 * 1.6, 46.), 0.85, 100. + i as f64 * 8.)).collect();
    let mut controls = [0usize; 5];
    for (mode, (enabled, strain, cohesion)) in modes.into_iter().enumerate() {
        let settings = WetSettings {
            bristle: WetBristle::Round,
            continuous_contact: enabled,
            ribbon_strain: strain,
            bundle_cohesion: cohesion,
            ..WetSettings::default()
        };
        let (provisional, settled) =
            compare_settled_engine_fixture(settings, Pointer::Stylus, InputSettings::default(), &long);
        assert!(provisional > 0 && settled > 0, "long positive control mode {mode}");
        controls[mode] = provisional;
    }
    eprintln!(
        "WET QUIET: 45 exact engine fixtures; filtered provisional {:?}, final {:?}; positive controls {:?}",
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

#[test]
fn actual_wet_bristle_guidance_redirects_motion_without_creating_material() {
    let gpu = gpu().expect("native bristle drag guidance requires GPU"); // i18n: literal
    let s = new_canvas(&gpu, 96, 96);
    let extent = planes::Extent::new(96, 96).unwrap();
    let deposit = WetSettings {
        continuous_contact: true,
        stroke_load: 350_000,
        pickup: 0,
        deposit: 320,
        viscosity: 0,
        drag: 0,
        leveling: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.8);
    let brush = s.current_brush();
    let colour = s.color();
    let points: Vec<_> = native_samples(0.)
        .into_iter()
        .enumerate()
        .map(|(i, p)| PenSample { x: 28. + i as f32 * 1.1, y: 32. + i as f32 * 0.9, ..p })
        .collect();
    // Actual native material deposit seeds the finite inventory; neither
    // compared later stroke introduces, picks up or deposits fresh stock.
    assert!(s.set_wet_material_settings(Some(deposit)));
    draw_native(&s, &points, false, false);
    assert!(s.wet_material_receipt().unwrap().deposited > 0);
    let before = actual(&s);
    let stock = planes::validate_full(extent, before.raw.as_ref().unwrap()).unwrap();
    let motion = WetSettings { stroke_load: 0, deposit: 0, drag: t::ONE, ..deposit };
    let pass = |strength| {
        assert!(s.set_wet_material_settings(Some(WetSettings { bristle_drag_guidance: strength, ..motion })));
        draw_native(&s, &points, false, true);
        let r = s.wet_material_receipt().unwrap();
        assert!(r.moved > 0 && r.continuous_dabs > 0);
        assert_eq!((r.introduced, r.returned, r.picked, r.deposited, r.fixed), (0, 0, 0, 0, 0));
        let after = actual(&s);
        let retained = planes::validate_full(extent, after.raw.as_ref().unwrap()).unwrap();
        assert_eq!(retained, stock);
        assert_eq!(s.current_brush(), brush);
        assert_eq!(s.color(), colour);
        (after, r)
    };
    let neutral = pass(0);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), before);
    let guided = pass(t::ONE);
    assert_ne!(guided.0.raw, neutral.0.raw);
    assert_ne!(guided.0.visible, neutral.0.visible);
    assert_eq!(guided.1.continuous_dabs, neutral.1.continuous_dabs);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), before);
    assert!(s.redo().is_some());
    assert_eq!(actual(&s), guided.0);
    // Guidance alone is not a flow source and cannot spend a disabled
    // drag or an uncharged stroke. Preserve exact previous owner and history.
    assert!(s.set_wet_material_settings(Some(WetSettings { drag: 0, bristle_drag_guidance: t::ONE, ..motion })));
    let history = s.shared.lock().canvas.as_ref().unwrap().history_at();
    draw_native(&s, &points, false, false);
    assert_eq!(actual(&s), guided.0);
    assert_eq!(s.shared.lock().canvas.as_ref().unwrap().history_at(), history);
    assert_eq!(gpu.errors(), 0);
}

fn native_bundle_cohesion_fixture(mode: Option<bool>) {
    let gpu = gpu().expect("native paired bundle contact requires GPU"); // i18n: literal
    let s = new_canvas(&gpu, 96, 96);
    let extent = planes::Extent::new(96, 96).unwrap();
    let palette = mode.map(|_| crate::oil_render::spectral_fixture_pair()[0].clone());
    let cure = (mode == Some(true)).then(CureSettings::default);
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 850_000,
        deposit: 32,
        mobility: 0,
        drag: 0,
        leveling: 0,
        pickup: 0,
        ..WetSettings::default()
    };
    let active = |r| {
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
    let initial = actual(&s);
    let steps = || s.shared.lock().canvas.as_ref().unwrap().steps_made();
    let before = steps();
    assert!(initial.raw.is_none());
    assert!(!active(WetSettings { continuous_contact: false, bundle_cohesion: 1, ..recipe }));
    assert!(!active(WetSettings { bundle_cohesion: 1025, ..recipe }));
    assert_eq!(actual(&s), initial);
    assert_eq!(steps(), before);

    let points = native_samples(0.);
    let finish = || {
        let result = actual(&s);
        let r = s.wet_material_receipt().unwrap();
        assert!(r.deposited > 0 && r.returned > 0 && r.continuous_dabs > 0);
        assert_eq!((r.picked, r.moved, r.fixed), (0, 0, 0));
        assert_eq!(r.introduced, recipe.stroke_load);
        let stock = planes::validate_full(extent, result.raw.as_ref().unwrap()).unwrap();
        for i in 0..t::CHANNELS {
            assert_eq!(stock.mobile[i] + stock.fixed[i] + u64::from(r.returned_stock[i]), u64::from(r.source[i]));
        }
        assert_eq!(r.deposited + u64::from(r.returned), u64::from(r.introduced));
        assert!((82..96).all(|y| (82..96).all(|x| result.visible[(y * 96 + x) * 4 + 3] == 0)));
        assert_eq!(s.current_brush(), brush);
        assert_eq!(s.color(), colour);
        if let Some(p) = &palette {
            let info = s.bound_wet_material_info().unwrap();
            assert_eq!(info.palette.id(), p.id());
            assert_eq!(info.aged, mode.unwrap());
        }
        (result, r, s.wet_cohort_receipt())
    };

    assert!(active(recipe));
    draw_native(&s, &points, false, false);
    let plain = finish();
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), initial);
    let chosen = WetSettings { bundle_cohesion: 1024, ..recipe };
    assert!(active(chosen));
    draw_native(&s, &points, false, true);
    let cohesive = finish();
    assert_ne!(plain.0.raw, cohesive.0.raw);
    assert_ne!(plain.0.visible, cohesive.0.visible);
    assert_eq!(plain.1.source, cohesive.1.source);
    assert_eq!(plain.1.continuous_dabs, cohesive.1.continuous_dabs);
    let after = steps();
    let zero = PenSample { pressure: 0., time_ms: 300., ..points[0] };
    s.stroke_begin(PointerKind::Stylus, vec![zero]);
    s.stroke_end(Vec::new());
    assert_eq!(steps(), after);
    assert_eq!(actual(&s), cohesive.0);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), initial);

    // Genuine same native input, deliberately partitioned. A different
    // recipe cannot replace the actual pen-down owner; predicted input
    // from the earlier run did not enter settled native material.
    assert!(active(chosen));
    s.stroke_begin(PointerKind::Stylus, vec![points[0]]);
    {
        let mut st = s.shared.lock();
        s.shared.take_queued_input(&mut st);
        assert_eq!(st.wet_pending.as_ref().unwrap().settings, chosen);
    }
    assert!(!active(recipe));
    for p in &points[1..] {
        s.stroke_add(vec![*p]);
    }
    s.stroke_end(Vec::new());
    assert_eq!(finish(), cohesive);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), initial);
    assert!(s.redo().is_some());
    assert_eq!(actual(&s), cohesive.0);
    assert_eq!(gpu.errors(), 0);
}

#[test]
fn native_wet_paired_bundle_cohesion_changes_contact_not_stock_authority() {
    native_bundle_cohesion_fixture(None);
}
#[test]
#[ignore = "requires native GPU and original CIE D65 and 1931 2 degree source files"] // i18n: literal
fn native_bound_wet_paired_bundle_cohesion_changes_contact_not_stock_authority() {
    native_bundle_cohesion_fixture(Some(false));
    native_bundle_cohesion_fixture(Some(true));
}

// A genuine chronology limit must refuse after accepted earlier dabs
// without consuming a preexisting redo, publishing working raw planes, or
// replacing last committed receipts. The exact same native settled dabs
// are independently replayed against the same input/book before lift.
fn late_age_book(snapshot: &Actual, layer: LayerId, extent: planes::Extent) -> crate::oil_curing_cohorts::Layer {
    let binding = snapshot.binding.as_ref().unwrap();
    let owner = planes::Owner::new(layer.0, binding.revision(), extent, planes::PALETTE_LAYOUT).unwrap();
    crate::oil_curing_cohorts::Layer::decode_checked(
        owner,
        binding.cohorts().unwrap().bytes().unwrap(),
        snapshot.raw.as_ref().unwrap(),
    )
    .unwrap()
}

fn late_age_snapshot(s: &CanvasSession) -> (Actual, crate::oil_curing_cohorts::Layer) {
    let snapshot = actual(s);
    let (layer, extent) = {
        let st = s.shared.lock();
        (st.doc.current(), planes::Extent::new(st.doc.width(), st.doc.height()).unwrap())
    };
    let book = late_age_book(&snapshot, layer, extent);
    (snapshot, book)
}

// Reconstruct the actual cached-tip settled dabs from Pending using the
// identical production builder parameters and stamp filtering. This does
// not inject dabs in CanvasSession or publish either shadow result. It
// establishes that actual early dabs deposit stock, and the complete same
// stroke specifically fails inside the chronological book when the local
// fifth cohort would be introduced. No different tip or synthetic opacity.
fn late_age_shadow(
    s: &CanvasSession,
    old: &crate::oil_curing_cohorts::Layer,
    points: usize,
    refuse: bool,
) -> (Option<path::cohort_path::CohortMaterialEdit>, Vec<Stamp>) {
    use crate::oil_curing_cohorts as age;
    let mut st = s.shared.lock();
    s.shared.take_queued_input(&mut st);
    let p = st.wet_pending.as_ref().unwrap();
    assert_eq!(p.samples.len(), points);
    assert!(!p.refused && !p.settings.continuous_contact);
    assert!(p.paper.is_none() && p.settings.relief_contact == 0);
    assert!(!p.settings.rates().flow_enabled());
    assert_eq!(p.settings.pickup, 0);
    let preset = p.settings.bristle.preset();
    let bank = preset.contact_bank().unwrap().1;
    let model = menrva_engine::oil_bristle::BrushContact::new(preset.bristle_parameters().unwrap()).unwrap();
    let builder = StrokeBuilder::with_seed(live_oil::brush(preset), p.diameter, p.pointer, 17)
        .scaled(p.scale)
        .with_input(p.input.clone())
        .on_view_turned(p.rotation)
        .on_canvas_made_turned(p.turns)
        .with_oil_bristle(model);
    let mut builder = p.pressed(builder);
    let stamps = settled_material_stamps(&mut builder, &p.samples, StrokeBuilder::add_quietly).unwrap();
    let dabs: Vec<_> = stamps
        .iter()
        .filter(|s| s.alpha > 0.)
        .map(|s| path::ContactDab {
            dab: planes::Dab {
                center: [s.center.x, s.center.y],
                radius: s.radius,
                roundness: s.roundness,
                angle: s.angle,
                alpha: s.alpha,
                opacity: p.opacity,
                flip: s.flip,
            },
            tip: planes::Tip::new(64, &bank.images[s.tip as usize]).unwrap(),
        })
        .collect();
    assert!(dabs.len() > 3);
    let prep = p.preparation.as_ref().unwrap();
    let cure = prep.curing.unwrap();
    let brush = p.settings.brush().unwrap();
    let fresh =
        old.fresh_supply(brush.stock(), cure.formulation, cure.depth, cure.initial_oxygen, cure.conditioning).unwrap();
    let extent = old.owner().extent();
    let before = old.encode();
    let run = |dabs: &[path::ContactDab<'_>]| {
        let bounds = path::bounds(extent, dabs).unwrap().unwrap();
        let raw = old.projection(bounds.captured).unwrap();
        let mut renderer = Renderer::for_palette(prep.palette.clone());
        path::cohort_path::cohort_stroke(
            extent,
            bounds,
            &raw,
            old,
            old.owner(),
            Some(&fresh),
            brush.capacity(),
            dabs,
            p.settings.rates(),
            &mut renderer,
        )
    };
    let original_cells = old.fragments().len();
    assert!(original_cells < age::MAX_FRAGMENTS / 8 && old.cohorts().len() == 4);
    let raster_cells: usize =
        dabs.iter().filter_map(|d| planes::dab_roi(extent, d.dab).unwrap()).map(|r| r.pixels()).sum();
    let work_bound = raster_cells as u64 * 256 + dabs.len() as u64 * 384;
    assert!(dabs.len() <= age::stroke::MAX_DABS && raster_cells <= age::stroke::MAX_CONTACT_CELLS);
    assert!(work_bound < age::stroke::MAX_STROKE_WORK);
    // Both layouts contain the same four chronological identities globally.
    // Their sole difference for contact is whether the fourth is in the
    // later target or far outside the stroke. Check actual raster locality.
    let mut first_saturated = None;
    for (i, d) in dabs.iter().enumerate() {
        let Some(rect) = planes::dab_roi(extent, d.dab).unwrap() else { continue };
        let (x, y, w, _) = rect.xywh();
        let allowed = vec![true; rect.pixels()];
        let contact = planes::raster_contact(extent, rect, d.dab, d.tip, &allowed, t::Motion::default()).unwrap();
        if contact.touch().iter().enumerate().any(|(j, &q)| {
            let cell = old.index(x + j as u32 % w, y + j as u32 / w).unwrap();
            q > 0 && old.cell_fragments(cell).unwrap().len() == age::MAX_COHORTS_PER_CELL
        }) {
            first_saturated = Some(i);
            break;
        }
    }
    let prefix_len = if refuse {
        let i = first_saturated.unwrap();
        assert!(i > 2 && i < dabs.len());
        i
    } else {
        assert!(first_saturated.is_none());
        3
    };
    let early = run(&dabs[..prefix_len]).unwrap().unwrap();
    let receipt = early.prepared.receipt();
    assert!(receipt.pulses >= 2 && receipt.deposited > 0);
    assert!(receipt.returned_fresh.iter().sum::<u32>() > 0);
    assert_eq!(early.prepared.after().cohorts().len(), 5);
    assert_ne!(early.prepared.after().encode(), before);
    assert_eq!(old.encode(), before);
    assert_eq!(fresh.stock(), brush.stock());
    // Late failure in the exact full path (not a bounds/stale/render error).
    // The corresponding three-local-cohort control succeeds with the same
    // global age count, actual input and recipe, excluding a preflight limit.
    let full = run(&dabs);
    let result = if refuse {
        assert!(matches!(full, Err(path::cohort_path::Error::Book(age::Error::Limit))));
        None
    } else {
        let full = full.unwrap().unwrap();
        assert!(full.prepared.receipt().pulses >= receipt.pulses);
        assert!(full.prepared.receipt().deposited > receipt.deposited);
        assert_eq!(full.prepared.after().cohorts().len(), 5);
        Some(full)
    };
    assert_eq!(old.encode(), before);
    assert_eq!(fresh.stock(), brush.stock());
    (result, stamps)
}

#[test]
#[ignore = "requires native GPU and exact original CIE reference files"] // i18n: literal
fn actual_aged_late_fifth_cohort_refusal_preserves_preexisting_redo_and_last_receipts() {
    use crate::oil_curing::Environment;
    use crate::oil_curing_cohorts as age;
    let gpu = gpu().expect("native chronology refusal requires GPU"); // i18n: literal
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    let mut refused_stamps = None;
    for refuse in [true, false] {
        let s = new_canvas(&gpu, 96, 96);
        let extent = planes::Extent::new(96, 96).unwrap();
        s.set_brush_size(0.13);
        s.set_brush_opacity(0.9);
        let original_brush = s.current_brush();
        let original_color = s.color();
        let seed = WetSettings {
            bristle: WetBristle::Round,
            continuous_contact: false,
            stroke_load: 8000,
            binder_share: t::ONE / 2,
            mobility: t::ONE,
            viscosity: 0,
            drag: 0,
            leveling: 0,
            pickup: 0,
            deposit: t::ONE / 2,
            ..WetSettings::default()
        };
        let pen = |x, y, time_ms| PenSample { x, y, pressure: 1., tilt: 0.2, orientation: 0.4, roll: 0., time_ms };
        // Identical native stamps at the target, distinct exact cohort
        // identities by explicit depth. In the control ONLY the fourth
        // identity is deposited on a remote cell, not in the target.
        for (i, depth) in [0.5, 1., 2., 3.].into_iter().enumerate() {
            let cure = CureSettings { depth, initial_oxygen: 1., ..CureSettings::default() };
            assert!(s.set_bound_wet_material_settings(seed, Some(palette.clone()), Some(cure)));
            let (x, y) = if i == 3 && !refuse { (83., 83.) } else { (64., 48.) };
            s.stroke_begin(PointerKind::Stylus, vec![pen(x, y, 100. + i as f64 * 100.)]);
            s.stroke_end(Vec::new());
            let (_, book) = late_age_snapshot(&s);
            assert_eq!(book.cohorts().len(), i + 1);
            assert!(s.wet_material_receipt().unwrap().deposited > 0);
        }
        let (base, base_book) = late_age_snapshot(&s);
        let maximum =
            base_book.fragments().iter().map(|f| base_book.cell_fragments(f.cell()).unwrap().len()).max().unwrap();
        assert_eq!(maximum, if refuse { age::MAX_COHORTS_PER_CELL } else { age::MAX_COHORTS_PER_CELL - 1 });
        assert_eq!(base_book.clock(), 0);

        // Create a real previously committed age-only step, then undo it
        // before the attempted new stroke. Refusal must not discard it.
        assert!(s.advance_bound_wet_material(Environment::default(), 1));
        let (future, future_book) = late_age_snapshot(&s);
        assert_eq!(future_book.clock(), base_book.clock() + 1);
        assert_eq!(future_book.owner().revision(), base_book.owner().revision() + 1);
        assert!(s.undo().is_some());
        assert_eq!(late_age_snapshot(&s).0, base);
        assert!(s.info().can_redo);

        let attempted =
            WetSettings { material: WetPigment::DeepBlue, stroke_load: 350_000, deposit: t::ONE / 32, ..seed };
        let cure = CureSettings { depth: 4., initial_oxygen: 1., ..CureSettings::default() };
        assert!(s.set_bound_wet_material_settings(attempted, Some(palette.clone()), Some(cure)));
        // Capture the actual previously committed receipts AS THEY STAND
        // after undo and explicit activation, not a fabricated redo receipt.
        let prior_receipt = s.wet_material_receipt();
        let prior_age_receipt = s.wet_cohort_receipt();
        assert!(prior_receipt.is_some());
        assert!(prior_age_receipt.as_ref().is_some_and(|r| r.advance.is_some()));
        let _ = s.take_wet_material_notice();
        let before_info = s.info();
        let before_edits = s.edits();
        let history = {
            let st = s.shared.lock();
            let c = st.canvas.as_ref().unwrap();
            (c.history_at(), c.steps_made(), c.steps_ahead(), c.layer_version(st.doc.current()), st.info.strokes)
        };
        assert!(before_info.can_redo && history.2.1 > 0);
        let points: Vec<_> = (0..27).map(|i| pen(18. + 2. * i as f32, 48., 1000. + f64::from(i) * 10.)).collect();
        s.stroke_begin(PointerKind::Stylus, vec![points[0]]);
        s.stroke_predict(vec![pen(91., 90., 1005.)]);
        s.stroke_add(points[1..].to_vec());
        let (expected, stamps) = late_age_shadow(&s, &base_book, points.len(), refuse);
        if refuse {
            refused_stamps = Some(stamps);
        } else {
            assert_eq!(&stamps, refused_stamps.as_ref().unwrap());
        }
        // The actual original native lift runs the same accepted Pending,
        // not the test's independently staged shadows.
        s.stroke_end(Vec::new());
        let (after, after_book) = late_age_snapshot(&s);
        let notice = s.take_wet_material_notice().unwrap();
        assert_eq!(s.wet_material_settings(), Some(attempted));
        assert_eq!(s.wet_cure_settings(), Some(cure));
        if refuse {
            assert_eq!(notice, ("Age-tracked stroke refused: Book(Limit)".to_owned(), true));
            assert_eq!(after, base);
            assert_eq!(after_book.encode(), base_book.encode());
            assert_eq!(s.wet_material_receipt(), prior_receipt);
            assert_eq!(s.wet_cohort_receipt(), prior_age_receipt);
            let after_info = s.info();
            assert_eq!(
                (after_info.revision, after_info.can_undo, after_info.can_redo),
                (before_info.revision, before_info.can_undo, before_info.can_redo)
            );
            assert_eq!(s.edits(), before_edits);
            {
                let st = s.shared.lock();
                let c = st.canvas.as_ref().unwrap();
                assert!(st.wet_pending.is_none());
                assert_eq!(
                    (
                        c.history_at(),
                        c.steps_made(),
                        c.steps_ahead(),
                        c.layer_version(st.doc.current()),
                        st.info.strokes
                    ),
                    history
                );
            }
            assert!(s.redo().is_some());
            let (redone, redone_book) = late_age_snapshot(&s);
            assert_eq!(redone, future);
            assert_eq!(redone_book.encode(), future_book.encode());
            assert!(!s.info().can_redo);
        } else {
            assert!(!notice.1);
            let expected = expected.unwrap();
            assert_eq!(after_book.encode(), expected.prepared.after().encode());
            assert_eq!(after_book.owner().revision(), base_book.owner().revision() + 1);
            assert_eq!(after_book.cohorts().len(), 5);
            let maximum = after_book
                .fragments()
                .iter()
                .map(|f| after_book.cell_fragments(f.cell()).unwrap().len())
                .max()
                .unwrap();
            assert_eq!(maximum, age::MAX_COHORTS_PER_CELL);
            assert_eq!(after_book.custody().fixed, base_book.custody().fixed);
            let ledger = expected.prepared.receipt();
            assert_eq!(ledger.returned_existing, [0; t::CHANNELS]);
            for i in 0..t::CHANNELS {
                assert_eq!(
                    after_book.custody().total()[i] + u64::from(ledger.returned_fresh[i]),
                    base_book.custody().total()[i] + u64::from(ledger.introduced[i])
                );
            }
            let full_rect = planes::Rect::new(extent, 0, 0, 96, 96).unwrap();
            assert_eq!(
                after.raw.as_ref().unwrap(),
                &expected.prepared.after().projection(full_rect).unwrap().into_planes()
            );
            let (x, y, w, h) = expected.raw.rect().xywh();
            let mut visible = base.visible.clone();
            for row in 0..h as usize {
                let start = ((y as usize + row) * 96 + x as usize) * 4;
                let stride = w as usize * 4;
                visible[start..start + stride].copy_from_slice(&expected.visible[row * stride..(row + 1) * stride]);
            }
            assert_eq!(after.visible, visible);
            assert_ne!(after, base);
            assert_eq!(s.wet_cohort_receipt().unwrap().stroke, Some(expected.prepared.receipt()));
            assert_eq!(s.wet_material_receipt().unwrap().deposited, expected.prepared.receipt().deposited);
            assert!(!s.info().can_redo);
            assert_eq!(s.info().revision, before_info.revision + 1);
            assert!(s.undo().is_some());
            assert_eq!(late_age_snapshot(&s).0, base);
            assert!(s.redo().is_some());
            assert_eq!(late_age_snapshot(&s).0, after);
        }
        assert_eq!(s.current_brush(), original_brush);
        assert_eq!(s.color(), original_color);
        assert_eq!(gpu.errors(), 0);
    }
}

// Actual native samples are deliberately inconsistent with the side-bar
// setting. The shared pressure hook, not the raw finger field, owns them.
#[test]
fn actual_wet_finger_pressure_is_frozen_at_pen_down_and_changes_contact() {
    let gpu = gpu().expect("native supplied wet pressure requires GPU"); // i18n: literal
    let run = |continuous_contact: bool, pointer: PointerKind, supplied: bool, slider: f32, raw: f32, change: bool| {
        let s = new_canvas(&gpu, 96, 96);
        let settings = WetSettings {
            continuous_contact,
            drag: 0,
            leveling: 0,
            pickup: 0,
            deposit: t::ONE,
            stroke_load: 350_000,
            ..WetSettings::default()
        };
        assert!(s.set_wet_material_settings(Some(settings)));
        s.set_brush_size(0.19);
        s.set_brush_opacity(0.8);
        s.set_finger_pressure(supplied);
        s.set_brush_pressure(slider);
        let before = actual(&s);
        let before_history = s.shared.lock().canvas.as_ref().unwrap().history_at();
        let pen = PenSample { x: 44., y: 48., pressure: raw, tilt: 0., orientation: 0., roll: 0., time_ms: 100. };
        s.stroke_begin(pointer, vec![pen]);
        let captured = {
            let st = s.shared.lock();
            let p = st.wet_pending.as_ref().unwrap();
            assert_eq!(p.pressing, st.pressing);
            assert_eq!(p.pressing.given, supplied && pointer == PointerKind::Finger);
            assert_eq!(p.samples[0].pressure, if p.pressing.given { slider } else { raw });
            p.pressing
        };
        if change {
            // Preferences may be edited while a real stroke is pending.
            // They govern the next pen down, not the accepted current one.
            s.set_brush_pressure(1.);
            s.set_finger_pressure(false);
        }
        s.shared.set_frames_take_pen(true);
        s.stroke_add(vec![PenSample { x: 48., time_ms: 110., ..pen }]);
        s.stroke_predict(vec![PenSample { x: 91., y: 91., pressure: 1., time_ms: 120., ..pen }]);
        {
            let mut st = s.shared.lock();
            s.shared.take_queued_input(&mut st);
            let p = st.wet_pending.as_ref().unwrap();
            assert_eq!(p.pressing, captured);
            assert_eq!(p.samples.len(), 2);
            assert_eq!(p.samples[1].pressure, if p.pressing.given { slider } else { raw });
        }
        s.shared.set_frames_take_pen(false);
        s.stroke_end(Vec::new());
        let after = actual(&s);
        let receipt = s.wet_material_receipt();
        assert!(s.shared.lock().wet_pending.is_none());
        if supplied && pointer == PointerKind::Finger && slider == 0. {
            assert_eq!(after, before);
            assert!(receipt.is_none());
            assert_eq!(s.shared.lock().canvas.as_ref().unwrap().history_at(), before_history);
        } else {
            let receipt = receipt.unwrap();
            assert!(receipt.deposited > 0);
            assert_eq!((receipt.picked, receipt.moved, receipt.fixed), (0, 0, 0));
            let extent = planes::Extent::new(96, 96).unwrap();
            let stock = planes::validate_full(extent, after.raw.as_ref().unwrap()).unwrap();
            for i in 0..t::CHANNELS {
                assert_eq!(
                    stock.mobile[i] + stock.fixed[i] + u64::from(receipt.returned_stock[i]),
                    u64::from(receipt.source[i])
                );
            }
            assert_eq!(s.shared.lock().canvas.as_ref().unwrap().history_at().0, before_history.0 + 1);
            assert!(s.undo().is_some());
            assert_eq!(actual(&s), before);
            assert!(s.redo().is_some());
            assert_eq!(actual(&s), after);
        }
        (after, receipt)
    };
    for continuous in [false, true] {
        let low = run(continuous, PointerKind::Finger, true, 0.25, 0.77, false);
        assert_eq!(run(continuous, PointerKind::Finger, true, 0.25, 0.77, true), low);
        let full = run(continuous, PointerKind::Finger, true, 1., 0.77, false);
        assert_ne!(low.0, full.0);
        assert!(low.1.unwrap().deposited < full.1.unwrap().deposited);
        assert_eq!(run(continuous, PointerKind::Finger, false, 0.25, 0.77, false), full);
        assert_eq!(
            run(continuous, PointerKind::Mouse, true, 0.25, 0.15, false),
            run(continuous, PointerKind::Mouse, false, 1., 1., false)
        );
        assert_eq!(
            run(continuous, PointerKind::Stylus, true, 0.25, 0.77, false),
            run(continuous, PointerKind::Stylus, false, 1., 0.77, false)
        );
        run(continuous, PointerKind::Finger, true, 0., 0.77, false);
    }
}

#[test]
fn actual_wet_given_finger_pressure_obeys_protected_paper_reach() {
    let gpu = gpu().expect("native supplied pressure paper requires GPU"); // i18n: literal
    let s = new_canvas(&gpu, 256, 256);
    // Synthetic source owned by the actual native paper adapter, not a
    // physical measurement. Wide exact plateau isolates the load threshold.
    let tile = (0..256 * 256)
        .map(|i| match i % 256 {
            0..=47 => 0,
            48..=207 => 128,
            _ => 255,
        })
        .collect::<Vec<u8>>();
    s.shared.lock().plugin_paper =
        Some(menrva_gpu::CanvasPaper { tile, scale: 1., strength: 1., tooth: 1., depth: 0., colour: None });
    let settings = WetSettings {
        continuous_contact: true,
        native_paper_contact: true,
        pressure_paper_reach: true,
        drag: 0,
        leveling: 0,
        pickup: 0,
        deposit: t::ONE,
        ..WetSettings::default()
    };
    assert!(s.set_wet_material_settings(Some(settings)));
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.8);
    s.set_finger_pressure(true);
    let before = actual(&s);
    let history = s.shared.lock().canvas.as_ref().unwrap().history_at();
    let pen = PenSample { x: 128., y: 80., pressure: 0.77, tilt: 0.8, orientation: 0.7, roll: 0.3, time_ms: 100. };
    s.set_brush_pressure(0.25);
    s.stroke_begin(PointerKind::Finger, vec![pen]);
    s.set_brush_pressure(1.);
    let (count, min, max) = s.wet_pending_paper_contact_support().unwrap();
    assert!(count > 0, "real positive pre-gate footprint");
    assert_eq!((min, max), (0, 0), "the admitted quarter load cannot reach the original middle plateau");
    s.stroke_end(Vec::new());
    assert_eq!(actual(&s), before);
    assert!(s.wet_material_receipt().is_none());
    assert_eq!(s.shared.lock().canvas.as_ref().unwrap().history_at(), history);
    s.stroke_begin(PointerKind::Finger, vec![PenSample { time_ms: 200., ..pen }]);
    let (count, min, max) = s.wet_pending_paper_contact_support().unwrap();
    assert!(count > 0);
    assert_eq!((min, max), (t::ONE, t::ONE));
    s.stroke_end(Vec::new());
    let after = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    assert!(receipt.deposited > 0 && receipt.continuous_dabs > 0);
    let stock = planes::validate_full(planes::Extent::new(256, 256).unwrap(), after.raw.as_ref().unwrap()).unwrap();
    for i in 0..t::CHANNELS {
        assert_eq!(
            stock.mobile[i] + stock.fixed[i] + u64::from(receipt.returned_stock[i]),
            u64::from(receipt.source[i])
        );
    }
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), before);
    assert!(s.redo().is_some());
    assert_eq!(actual(&s), after);
}
