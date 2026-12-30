//! Actual native transparent binder and visible-only clipboard fixture.
use super::*;
use crate::{
    PenSample, PointerKind,
    history_size_tests::{folder, new_canvas, opened, text},
    oil_render::spectral_fixture_pair,
    oil_transport_planes as planes,
    wet_material::{CureSettings, WetSettings},
};
use menrva_gpu::{Gpu, LayerStore, STORE_OIL_BOUND, STORE_OIL_MATERIAL};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Actual {
    visible: Vec<u8>,
    store: LayerStore,
    raw: Vec<Vec<u8>>,
}
fn actual(s: &CanvasSession, id: u64) -> Actual {
    let mut g = s.shared.lock();
    let st = &mut *g;
    let (c, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    c.render_finished(gpu, &mut st.doc);
    let id = LayerId(id);
    let store = c.store(id).expect("actual native material owner").clone();
    let raw = store.planes.iter().map(|&p| c.read_layer(gpu, p).unwrap()).collect();
    Actual { visible: c.read_layer(gpu, id).unwrap(), store, raw }
}
fn steps(s: &CanvasSession) -> u64 {
    s.shared.lock().canvas.as_ref().unwrap().steps_made()
}
fn current(s: &CanvasSession) -> u64 {
    s.shared.lock().doc.current().0
}
fn run(p: Option<Arc<crate::spectral_palette::Palette>>) {
    let g = Gpu::headless().expect("actual native GPU");
    let s = new_canvas(&g, 64, 64);
    let id = current(&s);
    let bound = p.is_some();
    let settings = WetSettings {
        binder_share: 1024,
        stroke_load: 2_000_000,
        drag: 0,
        leveling: 0,
        mobility: 0,
        pickup: 0,
        deposit: 1024,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.8);
    assert!(if bound {
        s.set_bound_wet_material_settings(settings, p, Some(CureSettings::default()))
    } else {
        s.set_wet_material_settings(Some(settings))
    });
    let sample = |i: u32| PenSample {
        x: 16. + 32. * i as f32 / 16.,
        y: 32.,
        pressure: 0.85,
        tilt: 0.4,
        orientation: 0.6,
        roll: 0.,
        time_ms: 100. + f64::from(i) * 4.,
    };
    s.stroke_begin(PointerKind::Stylus, vec![sample(0)]);
    s.stroke_add((1..16).map(sample).collect());
    s.stroke_end(vec![sample(16)]);
    assert!(s.wet_material_receipt().is_some_and(|r| r.deposited > 0));
    let before = actual(&s, id);
    let before_steps = steps(&s);
    let extent = planes::Extent::new(64, 64).unwrap();
    let custody = planes::validate_full(extent, &before.raw).unwrap();
    assert_eq!(custody.mobile[..4], [0; 4]);
    assert_eq!(custody.fixed[..4], [0; 4]);
    assert!(custody.mobile[4] + custody.fixed[4] > 0);
    assert_eq!(before.store.kind, if bound { STORE_OIL_BOUND } else { STORE_OIL_MATERIAL });
    if bound {
        assert!(before.store.material.as_ref().unwrap().cohorts().is_some());
        assert!(before.visible.iter().all(|&v| v == 0), "ideal spectral binder is clear, not absent");
    } else {
        assert!(
            before.visible.as_chunks::<4>().0.iter().any(|p| p[3] > 0),
            "intentional legacy virtual binder sheen remains visible"
        );
    }
    let copy = s.copy_layer().unwrap();
    assert_eq!(copy.rgba, before.visible);
    assert!(s.raster_clipboard_notice(None, false, false).is_some());
    assert!(s.raster_clipboard_notice(Some(id), false, true).is_some());
    assert!(s.raster_clipboard_notice(None, true, false).is_some());
    assert!(s.cut_layer().is_none(), "raster clipboard cannot carry raw oil stock");
    assert_eq!(actual(&s, id), before);
    assert_eq!(steps(&s), before_steps);

    // Select Contents is exact display alpha, not a new material-mass
    // selection. Legacy gloss and ideal clear spectral binder differ.
    assert!(s.select_layer_contents(id));
    let _ = actual(&s, id);
    let alpha = s.shared.lock().selection.as_ref().map(|m| m.data.clone()).unwrap_or_else(|| vec![0; 64 * 64]);
    assert_eq!(alpha, before.visible.as_chunks::<4>().0.iter().map(|p| p[3]).collect::<Vec<_>>());
    if bound {
        // The ordinary selection owner removes an empty alpha mask.
        assert!(!s.has_selection());
        // Explicit geometric ROI covering the actual invisible stock is
        // still a visible raster selection, not material-volume authority.
        s.select_shape(false, 8., 16., 56., 48., crate::SelectionJoin::Add);
        assert!(s.has_selection());
    } else {
        assert!(s.has_selection());
    }
    let alpha = s.shared.lock().selection.as_ref().unwrap().data.clone();
    let selected = s.copy_layer().unwrap();
    let expected = before
        .visible
        .as_chunks::<4>()
        .0
        .iter()
        .zip(alpha.iter())
        .flat_map(|(p, &a)| {
            let a = u16::from(a);
            p.iter().map(move |&v| ((u16::from(v) * a + 127) / 255) as u8)
        })
        .collect::<Vec<_>>();
    assert_eq!(selected.rgba, expected);
    let selected_steps = steps(&s);
    assert!(s.cut_layer().is_none());
    assert_eq!(actual(&s, id), before);
    assert_eq!(steps(&s), selected_steps);
    s.select_none();
    let _ = actual(&s, id);

    // A positive RGBA source and an empty transparent one both require a
    // different ordinary layer: no covert overwrite/flatten of clear stock.
    let red = ThumbnailImage { width: 64, height: 64, rgba: [255, 0, 0, 255].repeat(64 * 64) };
    for (i, source) in
        [red.clone(), ThumbnailImage { width: 64, height: 64, rgba: vec![0; 64 * 64 * 4] }].into_iter().enumerate()
    {
        let pasted = s.paste(source.clone()).unwrap();
        assert_ne!(pasted, id);
        assert_eq!(s.copy_layer_contents(pasted).unwrap(), source);
        assert_eq!(actual(&s, id), before);
        assert!(s.shared.lock().canvas.as_ref().unwrap().store(LayerId(pasted)).is_none());
        assert!(s.undo().is_some());
        assert_eq!(current(&s), id);
        assert_eq!(actual(&s, id), before);
        assert!(s.redo().is_some());
        assert_eq!(s.copy_layer_contents(pasted).unwrap(), source);
        assert_eq!(actual(&s, id), before);
        assert!(s.undo().is_some());
        assert_eq!(current(&s), id);
        if i == 0 {
            assert!(s.raster_clipboard_notice(None, false, false).is_some());
        }
    }
    let inserted = s.insert_image(red.clone(), false).unwrap();
    assert_ne!(inserted, id);
    assert_eq!(actual(&s, id), before);
    let dir = folder(if bound { "transparent-binder-clipboard" } else { "legacy-binder-clipboard" });
    assert!(s.save_if_idle(text(&dir)).unwrap());
    drop(s);
    let s = opened(&dir, &g);
    assert_eq!(actual(&s, id), before);
    assert_eq!(s.copy_layer_contents(inserted).unwrap(), red);
    assert!(s.undo().is_some());
    assert_eq!(current(&s), id);
    assert_eq!(actual(&s, id), before);
    assert!(s.redo().is_some());
    assert_eq!(actual(&s, id), before);
    drop(s);
    std::fs::remove_dir_all(dir).unwrap();

    // Negative control: a genuinely empty ordinary layer is still reused
    // by paste; ordinary Cut returns the exact original RGBA and clears it.
    let s = new_canvas(&g, 64, 64);
    let id = current(&s);
    assert!(s.raster_clipboard_notice(None, false, true).is_none());
    assert_eq!(s.paste(red.clone()), Some(id));
    assert_eq!(s.cut_layer(), Some(red));
    assert!(s.copy_layer().unwrap().rgba.iter().all(|&v| v == 0));
    assert!(s.undo().is_some());
    assert!(s.copy_layer().unwrap().rgba.iter().any(|&v| v > 0));
    assert_eq!(g.errors(), 0);
    eprintln!(
        "NATIVE BINDER CLIPBOARD CUSTODY EXECUTED bound={bound}: actual raw-only/legacy sheen, alpha selection, refusal, raster paste, history"
    );
}
#[test]
fn actual_legacy_binder_raster_clipboard_keeps_oil_owner() {
    run(None);
}
#[test]
#[ignore = "requires native GPU and original local CIE D65/1931 source files"]
fn actual_ideal_aged_binder_raster_clipboard_keeps_hidden_owner() {
    let [palette, _] = spectral_fixture_pair();
    run(Some(palette));
}
