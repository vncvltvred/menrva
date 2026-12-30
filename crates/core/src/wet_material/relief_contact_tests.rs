//! Real CanvasSession opt-in with an exactly admitted controlled material
//! relief and actual settled continuous stylus tap. The seed is a synthetic
//! native raw fixture, not a simulated hardware pressure measurement.
use super::*;
use crate::history_size_tests::{gpu, new_canvas};
use menrva_engine::geom::IRect;

#[derive(Debug, PartialEq, Eq)]
struct Artifact {
    visible: Vec<u8>,
    raw: Vec<Vec<u8>>,
}
fn actual(s: &CanvasSession) -> Artifact {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    st.flush();
    let layer = st.doc.current();
    let (c, g) = (st.canvas.as_ref().unwrap(), st.gpu.as_ref().unwrap());
    let store = c.store(layer).expect("native relief fixture store"); // i18n: literal
    assert_eq!(store.kind, menrva_gpu::STORE_OIL_MATERIAL);
    assert!(store.material.is_none());
    Artifact {
        visible: c.read_layer(g, layer).unwrap(),
        raw: store.planes.iter().map(|&id| c.read_layer(g, id).unwrap()).collect(),
    }
}
fn tap(s: &CanvasSession, p: f32, time: f64) {
    let pen = PenSample { x: 48., y: 48., pressure: p, tilt: 0.5, orientation: 0.7, roll: 0., time_ms: time };
    s.stroke_begin(PointerKind::Stylus, vec![pen]);
    s.stroke_predict(vec![PenSample { x: 91., y: 90., pressure: 1., time_ms: time + 5., ..pen }]);
    s.stroke_end(Vec::new());
}
#[test]
fn actual_native_relief_skimming_plain_material_exact_history_and_full_load_identity() {
    let gpu = gpu().expect("native relief contact requires GPU"); // i18n: literal
    let s = new_canvas(&gpu, 96, 96);
    let extent = planes::Extent::new(96, 96).unwrap();
    let ridge = t::Cell::new(t::Stock::EMPTY, t::Stock::new([2048, 0, 0, 0, 2048]).unwrap()).unwrap();
    // Exact synthetic prior relief, committed through the existing native
    // owner/renderer transaction, not invented from a visible RGB layer.
    let seed = |x: usize, y: usize| {
        Some(if (36..=60).contains(&x) && (36..=60).contains(&y) && (x + y).is_multiple_of(2) {
            ridge
        } else {
            t::Cell::default()
        })
    };
    let initial = crate::oil_render::Renderer::default()
        .region([96, 96], crate::oil_render::Rect { x: 36, y: 36, w: 25, h: 25 }, seed)
        .unwrap();
    let rr = initial.rect;
    let rect = planes::Rect::new(extent, rr.x as u32, rr.y as u32, rr.w as u32, rr.h as u32).unwrap();
    let cells = (0..rr.h).flat_map(|j| (0..rr.w).map(move |i| seed(rr.x + i, rr.y + j).unwrap())).collect();
    let raw = planes::Region::of_film(rect, &t::Film::from_cells(rr.w, rr.h, cells).unwrap()).unwrap();
    {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        st.flush();
        let layer = st.doc.current();
        let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        let id = c.id();
        let v = c.layer_version(layer);
        let r = IRect::new(rr.x as i32, rr.y as i32, (rr.x + rr.w) as i32, (rr.y + rr.h) as i32);
        assert!(c.commit_oil_material_region(g, &st.doc, layer, id, v, r, &initial.rgba, raw.planes()).unwrap());
    }
    let before = actual(&s);
    let prior = planes::validate_full(extent, &before.raw).unwrap();
    let baseline = WetSettings {
        material: WetPigment::DeepBlue,
        continuous_contact: true,
        relief_contact: 0,
        stroke_load: 90_000,
        drag: 0,
        leveling: 0,
        pickup: 0,
        deposit: t::ONE,
        viscosity: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.8);
    let brush = s.current_brush();
    let colour = s.color();
    let run = |settings: WetSettings, p: f32, time: f64| {
        assert!(s.set_wet_material_settings(Some(settings)));
        tap(&s, p, time);
        let artifact = actual(&s);
        let receipt = s.wet_material_receipt().expect("actual settled material tap"); // i18n: literal
        assert_eq!(receipt.continuous_dabs, 1);
        assert!(receipt.deposited > 0);
        assert_eq!((receipt.moved, receipt.picked, receipt.fixed), (0, 0, 0));
        assert_eq!(receipt.introduced, settings.stroke_load);
        let now = planes::validate_full(extent, &artifact.raw).unwrap();
        assert_eq!(now.fixed, prior.fixed);
        for i in 0..t::CHANNELS {
            assert_eq!(
                now.mobile[i] + now.fixed[i] + u64::from(receipt.returned_stock[i]),
                prior.mobile[i] + prior.fixed[i] + u64::from(receipt.source[i])
            );
        }
        assert_eq!(receipt.deposited + u64::from(receipt.returned), u64::from(receipt.introduced));
        assert_eq!(s.current_brush(), brush);
        assert_eq!(s.color(), colour);
        assert!((82..96).all(|y| (82..96).all(|x| artifact.visible[(y * 96 + x) * 4 + 3] == 0)));
        let mut valley = 0u64;
        let mut peak = 0u64;
        for (old, new) in
            planes::full_cells(extent, &before.raw).unwrap().zip(planes::full_cells(extent, &artifact.raw).unwrap())
        {
            let (old, new) = (old.unwrap(), new.unwrap());
            let blue = u64::from(new.mobile().units()[1] - old.mobile().units()[1]);
            if old.height() == 0 {
                valley += blue;
            } else {
                peak += blue;
            }
        }
        (artifact, receipt, valley, peak)
    };
    let old = run(baseline, 0.2, 100.);
    // Positive witness: the ordinary geometry genuinely contacts both
    // previous raised and unraised cells on the same actual tap.
    assert!(old.2 > 0 && old.3 > 0);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), before);
    let skim = WetSettings { relief_contact: t::ONE, ..baseline };
    assert!(s.set_wet_material_settings(Some(skim)));
    assert!(!s.set_wet_material_settings(Some(WetSettings { continuous_contact: false, ..skim })));
    assert!(!s.set_wet_material_settings(Some(WetSettings { relief_contact: t::ONE + 1, ..skim })));
    assert_eq!(s.wet_material_settings(), Some(skim));
    let steps = s.shared.lock().canvas.as_ref().unwrap().steps_made();
    tap(&s, 0., 200.);
    assert_eq!(s.shared.lock().canvas.as_ref().unwrap().steps_made(), steps);
    assert_eq!(actual(&s), before);
    let light = run(skim, 0.2, 300.);
    assert_eq!(light.2, 0);
    assert!(light.3 > 0);
    assert_ne!(old.0.raw, light.0.raw);
    assert_ne!(old.0.visible, light.0.visible);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), before);
    assert!(s.redo().is_some());
    assert_eq!(actual(&s), light.0);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), before);
    let full = run(baseline, 1., 400.);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), before);
    let full_skim = run(skim, 1., 500.);
    assert_eq!(full.0, full_skim.0, "full settled load retains exact native raw/visible identity");
    assert_eq!(full.1, full_skim.1);
    assert_eq!(gpu.errors(), 0);
}
