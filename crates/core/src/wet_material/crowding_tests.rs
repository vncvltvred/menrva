//! Real CanvasSession original raw deposit and actual cached-tip settled
//! pickup. The checkerboard is a controlled synthetic old film, not a
//! measured paint sample; composition is independent of the current brush.
use super::*;
use crate::history_size_tests::{gpu, new_canvas};
use menrva_engine::geom::IRect;

#[derive(Debug, PartialEq, Eq)]
struct Artifact {
    visible: Vec<u8>,
    raw: Vec<Vec<u8>>,
}
fn read(s: &CanvasSession) -> Artifact {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    st.flush();
    let layer = st.doc.current();
    let (c, g) = (st.canvas.as_ref().unwrap(), st.gpu.as_ref().unwrap());
    let store = c.store(layer).unwrap();
    assert_eq!(store.kind, STORE_OIL_MATERIAL);
    Artifact {
        visible: c.read_layer(g, layer).unwrap(),
        raw: store.planes.iter().map(|&id| c.read_layer(g, id).unwrap()).collect(),
    }
}

#[test]
fn actual_native_crowding_retains_pigment_rich_old_mix_without_opacity_or_history_change() {
    let gpu = gpu().expect("native crowding fixture requires GPU"); // i18n: literal
    let s = new_canvas(&gpu, 96, 96);
    let extent = planes::Extent::new(96, 96).unwrap();
    let rich = t::Cell::new(t::Stock::new([96, 0, 0, 0, 32]).unwrap(), t::Stock::EMPTY).unwrap();
    let binder_rich = t::Cell::new(t::Stock::new([32, 0, 0, 0, 96]).unwrap(), t::Stock::EMPTY).unwrap();
    let seed = |x: usize, y: usize| {
        Some(if (38..=58).contains(&x) && (38..=58).contains(&y) {
            if (x + y).is_multiple_of(2) { rich } else { binder_rich }
        } else {
            t::Cell::default()
        })
    };
    let initial = crate::oil_render::Renderer::default()
        .region([96, 96], crate::oil_render::Rect { x: 38, y: 38, w: 21, h: 21 }, seed)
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
    let before = read(&s);
    let prior = planes::validate_full(extent, &before.raw).unwrap();
    let base = WetSettings {
        continuous_contact: false,
        stroke_load: 0,
        mobility: t::ONE,
        viscosity: 0,
        drag: 0,
        leveling: 0,
        pickup: t::ONE,
        deposit: 0,
        pigment_crowding: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(1.);
    let brush = s.current_brush();
    let color = s.color();
    let run = |settings: WetSettings, time| {
        assert!(s.set_wet_material_settings(Some(settings)));
        let pen = PenSample { x: 48., y: 48., pressure: 1., tilt: 0., orientation: 0., roll: 0., time_ms: time };
        s.stroke_begin(PointerKind::Stylus, vec![pen]);
        s.stroke_predict(vec![PenSample { x: 91., y: 90., pressure: 1., time_ms: time + 5., ..pen }]);
        s.stroke_end(Vec::new());
        let result = read(&s);
        let receipt = s.wet_material_receipt().unwrap();
        assert!(receipt.picked > 0);
        assert_eq!(
            (receipt.introduced, receipt.deposited, receipt.fixed, receipt.moved, receipt.continuous_dabs),
            (0, 0, 0, 0, 0)
        );
        assert_eq!(receipt.picked, u64::from(receipt.returned));
        let now = planes::validate_full(extent, &result.raw).unwrap();
        for i in 0..t::CHANNELS {
            assert_eq!(now.mobile[i] + u64::from(receipt.returned_stock[i]), prior.mobile[i]);
        }
        assert_eq!(now.fixed, prior.fixed);
        assert_eq!(s.current_brush(), brush);
        assert_eq!(s.color(), color);
        let (mut rp, mut bp) = (0u64, 0u64);
        for (a, b) in
            planes::full_cells(extent, &before.raw).unwrap().zip(planes::full_cells(extent, &result.raw).unwrap())
        {
            let (a, b) = (a.unwrap(), b.unwrap());
            let picked = u64::from(a.mobile().volume() - b.mobile().volume());
            if a == rich {
                rp += picked;
            } else if a == binder_rich {
                bp += picked;
            } else {
                assert_eq!(a, b);
            }
        }
        assert_eq!(rp + bp, receipt.picked);
        (result, receipt, rp, bp)
    };
    let neutral = run(base, 100.);
    assert!(neutral.2 > 0 && neutral.3 > 0);
    assert!(s.undo().is_some());
    assert_eq!(read(&s), before);
    let opt = WetSettings { pigment_crowding: t::ONE, ..base };
    assert!(s.set_wet_material_settings(Some(opt)));
    assert!(!s.set_wet_material_settings(Some(WetSettings { pigment_crowding: t::ONE + 1, ..opt })));
    assert_eq!(s.wet_material_settings(), Some(opt));
    let reduced = run(opt, 200.);
    assert!(reduced.2 > 0 && reduced.3 > 0);
    assert!(reduced.2 < neutral.2 && reduced.3 < neutral.3);
    assert!(reduced.2 * neutral.3 < reduced.3 * neutral.2);
    assert_ne!(reduced.0.raw, neutral.0.raw);
    assert_ne!(reduced.0.visible, neutral.0.visible);
    assert!(s.undo().is_some());
    assert_eq!(read(&s), before);
    assert!(s.redo().is_some());
    assert_eq!(read(&s), reduced.0);
    assert!(s.undo().is_some());
    assert_eq!(read(&s), before);
    let same = run(opt, 300.);
    assert_eq!(same.0, reduced.0);
    assert_eq!(same.1, reduced.1);
    assert_eq!(gpu.errors(), 0);
}
