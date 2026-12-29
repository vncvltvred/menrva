//! Actual settled pen, retained seven planes, native relief bytes and
//! history. Synthetic native pen input, not a hardware force calibration.
use super::*;
use crate::history_size_tests::{folder, gpu, new_canvas, opened, text};

#[derive(Debug, PartialEq, Eq)]
struct Artifact {
    visible: Vec<u8>,
    raw: Vec<Vec<u8>>,
    binding: Option<MaterialBinding>,
}
fn read(s: &CanvasSession) -> Artifact {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    st.flush();
    let id = st.doc.current();
    let (c, g) = (st.canvas.as_ref().unwrap(), st.gpu.as_ref().unwrap());
    let store = c.store(id).expect("actual retained material");
    Artifact {
        visible: c.read_layer(g, id).unwrap(),
        raw: store.planes.iter().map(|&p| c.read_layer(g, p).unwrap()).collect(),
        binding: store.material.clone(),
    }
}
fn write(s: &CanvasSession, pressure: f32, from: f32, to: f32, time: f64) {
    let sample = |i: u32| PenSample {
        x: from + (to - from) * i as f32 / 12.,
        y: 44.,
        pressure,
        tilt: 0.5,
        orientation: 0.7,
        roll: 0.,
        time_ms: time + f64::from(i) * 5.,
    };
    s.stroke_begin(PointerKind::Stylus, vec![sample(0)]);
    s.stroke_predict(vec![PenSample { x: 91., y: 90., pressure: 1., ..sample(2) }]);
    s.stroke_add((1..=12).map(sample).collect());
    s.stroke_end(Vec::new());
}
fn case(mode: Option<bool>) {
    let tag = match mode {
        None => "plain",
        Some(false) => "bound",
        Some(true) => "aged",
    };
    let gpu = gpu().expect("actual pressure squeeze requires native GPU");
    let s = new_canvas(&gpu, 96, 96);
    let extent = planes::Extent::new(96, 96).unwrap();
    let palette = mode.map(|_| crate::oil_render::spectral_fixture_pair()[0].clone());
    let cure = (mode == Some(true)).then(CureSettings::default);
    let activate = |r| {
        if mode.is_none() {
            s.set_wet_material_settings(Some(r))
        } else {
            s.set_bound_wet_material_settings(r, palette.clone(), cure)
        }
    };
    let seed = WetSettings {
        continuous_contact: true,
        drag: 0,
        leveling: 0,
        pressure_squeeze: 0,
        viscosity: 0,
        pickup: 0,
        deposit: t::ONE,
        stroke_load: 350_000,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.8);
    assert!(activate(seed));
    write(&s, 0.9, 27., 62., 100.);
    assert!(s.wet_material_receipt().unwrap().deposited > 0);
    if mode == Some(true) {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 8 * 24));
    } else if mode.is_none() {
        assert!(s.apply_wet_setting_target(8192));
    }
    let before = read(&s);
    let stock = planes::validate_full(extent, &before.raw).unwrap();
    assert!(stock.mobile.iter().sum::<u64>() > 0);
    let brush = s.current_brush();
    let colour = s.color();
    let flow = WetSettings { stroke_load: 0, deposit: 0, ..seed };
    assert!(activate(flow));
    let steps = |s: &CanvasSession| s.shared.lock().canvas.as_ref().unwrap().steps_made();
    let base_steps = steps(&s);
    let base_receipt = s.wet_material_receipt();
    write(&s, 0.9, 38., 48., 200.);
    assert_eq!(steps(&s), base_steps);
    assert_eq!(read(&s), before, "disabled pressure squeeze is an exact identity");
    assert_eq!(s.wet_material_receipt(), base_receipt);

    let selected = WetSettings { pressure_squeeze: t::ONE, ..flow };
    assert!(activate(selected));
    assert!(!activate(WetSettings { pressure_squeeze: t::ONE + 1, ..selected }));
    assert!(!activate(WetSettings { continuous_contact: false, ..selected }));
    assert_eq!(s.wet_material_settings(), Some(selected));
    write(&s, 0., 38., 48., 300.);
    assert_eq!(steps(&s), base_steps);
    assert_eq!(read(&s), before);
    assert_eq!(s.wet_material_receipt(), base_receipt);
    assert!(activate(WetSettings { yield_threshold: t::ONE, ..selected }));
    write(&s, 0.9, 38., 48., 400.);
    assert_eq!(steps(&s), base_steps);
    assert_eq!(read(&s), before);
    assert!(activate(selected));

    let draw = |pressure, time| {
        write(&s, pressure, 38., 48., time);
        let artifact = read(&s);
        let receipt = s.wet_material_receipt().expect("actual committed squeeze");
        assert!(receipt.moved > 0 && receipt.continuous_dabs > 0);
        assert_eq!(
            (receipt.introduced, receipt.returned, receipt.picked, receipt.deposited, receipt.fixed),
            (0, 0, 0, 0, 0)
        );
        assert_ne!(artifact.raw, before.raw);
        assert_ne!(artifact.visible, before.visible);
        assert_eq!(planes::validate_full(extent, &artifact.raw).unwrap(), stock);
        match (&before.binding, &artifact.binding) {
            (None, None) => assert!(mode.is_none()),
            (Some(a), Some(b)) => {
                assert_eq!(b.palette(), a.palette());
                assert_eq!(b.revision(), a.revision() + 1);
                match (a.cohorts(), b.cohorts()) {
                    (Some(old), Some(new)) => {
                        let old = crate::oil_curing_cohorts::Layer::decode(old.bytes().unwrap()).unwrap();
                        let new = crate::oil_curing_cohorts::Layer::decode(new.bytes().unwrap()).unwrap();
                        assert_eq!(new.cohorts(), old.cohorts());
                        assert_eq!(new.custody(), old.custody());
                        assert_eq!(new.clock(), old.clock());
                    }
                    (None, None) => assert_eq!(mode, Some(false)),
                    _ => panic!("material age identity changed"),
                }
            }
            _ => panic!("material binding identity changed"),
        }
        if mode == Some(true) {
            assert!(s.wet_cohort_receipt().unwrap().flow.as_ref().is_some_and(|flow| flow.moved == receipt.moved));
        }
        (artifact, receipt)
    };
    let (low, low_receipt) = draw(0.2, 500.);
    assert!(s.undo().is_some());
    assert_eq!(read(&s), before);
    assert!(activate(selected));
    let (high, high_receipt) = draw(0.9, 600.);
    assert_ne!(high.raw, low.raw, "real changing pressure changes the retained native result");
    // Fixed-geometry monotonicity is independently tested in the direct
    // native raster fixture; whole live bristle geometry also changes.
    assert!(low_receipt.moved > 0 && high_receipt.moved > 0);
    assert_eq!(s.current_brush(), brush);
    assert_eq!(s.color(), colour);
    let dir = folder(&format!("pressure-squeeze-{tag}"));
    assert!(s.save_if_idle(text(&dir)).unwrap());
    drop(s);
    let peer = opened(&dir, &gpu);
    assert!(peer.wet_material_settings().is_none(), "the squeeze control is explicit session state");
    assert_eq!(read(&peer), high);
    assert!(peer.undo().is_some());
    assert_eq!(read(&peer), before);
    assert!(peer.redo().is_some());
    assert_eq!(read(&peer), high);
    assert_eq!(gpu.errors(), 0);
    drop(peer);
    std::fs::remove_dir_all(&dir).unwrap();
}
#[test]
fn actual_native_pressure_squeeze_plain_material_history() {
    case(None);
}
#[test]
#[ignore = "requires actual native GPU and original CIE reference files"]
fn actual_native_pressure_squeeze_bound_material_history() {
    case(Some(false));
}
#[test]
#[ignore = "requires actual native GPU and original CIE reference files"]
fn actual_native_pressure_squeeze_aged_material_history() {
    case(Some(true));
}

// A controlled exact native old film makes depth distinguishable from its
// total relief. A real single settled continuous tap then runs the same
// live pressure/leveling kernel and atomic GPU/history owner as the artist.
#[test]
fn actual_native_mobile_film_depth_changes_thin_level_and_squeeze_but_not_thick_film() {
    use menrva_engine::geom::IRect;
    let g = gpu().expect("native film-depth response requires GPU"); // i18n: literal
    for squeeze in [false, true] {
        for mobile in [2048, 4096] {
            let s = new_canvas(&g, 96, 96);
            let extent = planes::Extent::new(96, 96).unwrap();
            let stock = |n: u32| t::Stock::new([n / 2, 0, 0, 0, n - n / 2]).unwrap();
            let peak = t::Cell::new(stock(mobile), stock(4096 - mobile)).unwrap();
            let seed = |x: usize, y: usize| {
                Some(if (36..=60).contains(&x) && (36..=60).contains(&y) && (x + y).is_multiple_of(2) {
                    peak
                } else {
                    t::Cell::default()
                })
            };
            let image = Renderer::default()
                .region([96, 96], crate::oil_render::Rect { x: 36, y: 36, w: 25, h: 25 }, seed)
                .unwrap();
            let rr = image.rect;
            let rect = planes::Rect::new(extent, rr.x as u32, rr.y as u32, rr.w as u32, rr.h as u32).unwrap();
            let cells = (0..rr.h).flat_map(|j| (0..rr.w).map(move |i| seed(rr.x + i, rr.y + j).unwrap())).collect();
            let raw = planes::Region::of_film(rect, &Film::from_cells(rr.w, rr.h, cells).unwrap()).unwrap();
            {
                let mut guard = s.shared.lock();
                let st = &mut *guard;
                st.flush();
                let layer = st.doc.current();
                let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
                let id = canvas.id();
                let version = canvas.layer_version(layer);
                let region = IRect::new(rr.x as i32, rr.y as i32, (rr.x + rr.w) as i32, (rr.y + rr.h) as i32);
                assert!(
                    canvas
                        .commit_oil_material_region(gpu, &st.doc, layer, id, version, region, &image.rgba, raw.planes())
                        .unwrap()
                );
            }
            let before = read(&s);
            let conserved = planes::validate_full(extent, &before.raw).unwrap();
            let recipe = WetSettings {
                continuous_contact: true,
                stroke_load: 0,
                mobility: t::ONE,
                viscosity: 0,
                drag: 0,
                leveling: if squeeze { 0 } else { t::ONE },
                pressure_squeeze: if squeeze { t::ONE } else { 0 },
                pickup: 0,
                deposit: 0,
                ..WetSettings::default()
            };
            s.set_brush_size(0.19);
            s.set_brush_opacity(0.9);
            let brush = s.current_brush();
            let color = s.color();
            let run = |settings: WetSettings, time_ms| {
                assert!(s.set_wet_material_settings(Some(settings)));
                let pen = PenSample { x: 48., y: 48., pressure: 1., tilt: 0.5, orientation: 0.7, roll: 0., time_ms };
                s.stroke_begin(PointerKind::Stylus, vec![pen]);
                s.stroke_predict(vec![PenSample { x: 92., y: 90., time_ms: time_ms + 5., ..pen }]);
                s.stroke_end(Vec::new());
                let result = read(&s);
                let receipt = s.wet_material_receipt().unwrap();
                assert_eq!(receipt.continuous_dabs, 1);
                assert!(receipt.moved > 0);
                assert_eq!(
                    (receipt.introduced, receipt.returned, receipt.picked, receipt.deposited, receipt.fixed),
                    (0, 0, 0, 0, 0)
                );
                assert_eq!(planes::validate_full(extent, &result.raw).unwrap(), conserved);
                for (a, b) in planes::full_cells(extent, &before.raw)
                    .unwrap()
                    .zip(planes::full_cells(extent, &result.raw).unwrap())
                {
                    assert_eq!(a.unwrap().fixed(), b.unwrap().fixed());
                }
                assert!((82..96).all(|y| (82..96).all(|x| result.visible[(y * 96 + x) * 4 + 3] == 0)));
                assert_eq!(s.current_brush(), brush);
                assert_eq!(s.color(), color);
                (result, receipt)
            };
            let normal = run(recipe, 100.);
            assert!(s.undo().is_some());
            assert_eq!(read(&s), before);
            let selected = WetSettings { film_depth_flow: t::ONE, ..recipe };
            assert!(s.set_wet_material_settings(Some(selected)));
            assert!(!s.set_wet_material_settings(Some(WetSettings { film_depth_flow: t::ONE + 1, ..selected })));
            assert_eq!(s.wet_material_settings(), Some(selected));
            let opt = run(selected, 200.);
            if mobile == 4096 {
                assert_eq!(opt, normal);
            } else {
                assert!(opt.1.moved < normal.1.moved);
                assert_ne!(opt.0.raw, normal.0.raw);
                assert_ne!(opt.0.visible, normal.0.visible);
            }
            assert!(s.undo().is_some());
            assert_eq!(read(&s), before);
            assert!(s.redo().is_some());
            assert_eq!(read(&s), opt.0);
            assert_eq!(g.errors(), 0);
        }
    }
}
