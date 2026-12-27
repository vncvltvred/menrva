//! Native actual owner tests for structural raster operations. Not fake
//! document/store metadata: paint with the native material owner, inspect
//! real GPU planes and exercise the actual inverse steps and saved history.
use super::*;
use crate::{
    PenSample, PointerKind,
    history_size_tests::{folder, new_canvas, opened, text},
    oil_render::spectral_fixture_pair,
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
fn actual(s: &CanvasSession, id: u64) -> Option<Actual> {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    let id = LayerId(id);
    let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    c.render_finished(g, &mut st.doc);
    assert!(st.doc.layer(id).is_some(), "only a visible document owner is requested");
    let store = c.store(id)?.clone();
    let raw = store.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect();
    Some(Actual { visible: c.read_layer(g, id).unwrap(), store, raw })
}
fn active(s: &CanvasSession) -> Vec<u64> {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    c.render_finished(g, &mut st.doc);
    c.stores().into_iter().filter(|(_, s)| menrva_gpu::is_oil_kind(s.kind)).map(|(id, _)| id.0).collect()
}
fn current(s: &CanvasSession) -> u64 {
    s.shared.lock().doc.current().0
}
fn steps(s: &CanvasSession) -> u64 {
    s.shared.lock().canvas.as_ref().unwrap().steps_made()
}
fn set(s: &CanvasSession, p: &Option<Arc<crate::spectral_palette::Palette>>) {
    let recipe = WetSettings {
        stroke_load: 350_000,
        binder_share: 360,
        drag: 0,
        leveling: 0,
        mobility: 0,
        pickup: 0,
        deposit: 300,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.8);
    assert!(if p.is_some() {
        s.set_bound_wet_material_settings(recipe, p.clone(), Some(CureSettings::default()))
    } else {
        s.set_wet_material_settings(Some(recipe))
    });
}
fn paint(s: &CanvasSession) {
    let sample = |i: u32| PenSample {
        x: 18. + 24. * i as f32 / 12.,
        y: 32.,
        pressure: 0.85,
        tilt: 0.4,
        orientation: 0.6,
        roll: 0.,
        time_ms: 100. + f64::from(i) * 4.,
    };
    s.stroke_begin(PointerKind::Stylus, vec![sample(0)]);
    s.stroke_add((1..12).map(sample).collect());
    s.stroke_end(vec![sample(12)]);
    assert!(s.wet_material_receipt().is_some_and(|r| r.deposited > 0));
}
fn verify_kind(a: &Actual, bound: bool) {
    assert_eq!(a.store.kind, if bound { STORE_OIL_BOUND } else { STORE_OIL_MATERIAL });
    assert_eq!(a.store.material.is_some(), bound);
    if bound {
        assert!(a.store.material.as_ref().unwrap().cohorts().is_some());
    }
    assert!(a.visible.iter().any(|&x| x > 0));
    assert!(a.raw.iter().any(|plane| plane.chunks_exact(4).any(|px| px[..3] != [0, 0, 0])));
}
fn close_assert(s: &CanvasSession) {
    assert!(s.wet_material_settings().is_none());
    assert!(s.wet_prepared_palette().is_none());
    let (message, warning) = s.take_wet_material_notice().expect("explicit material session exit");
    assert!(!warning && message.contains("undo"), "{message}");
}
fn exact_routes(p: Option<Arc<crate::spectral_palette::Palette>>) {
    let gpu = Gpu::headless().expect("native GPU, do not claim a skipped fixture");
    let bound = p.is_some();
    // Real wet upper consumed in a merge, then a different genuinely blank
    // layer can be a new actual material owner while the old one is in undo.
    let s = new_canvas(&gpu, 64, 64);
    let spare = current(&s);
    let lower = s.add_layer();
    let upper = s.add_layer();
    set(&s, &p);
    paint(&s);
    let wet = actual(&s, upper).unwrap();
    verify_kind(&wet, bound);
    let before = steps(&s);
    assert!(s.merge_down(upper));
    assert!(active(&s).is_empty());
    close_assert(&s);
    assert_eq!(steps(&s), before + 1);
    assert_eq!(current(&s), lower);
    assert!(!s.layers().iter().any(|l| l.id == upper));
    assert!(actual(&s, lower).is_none());
    assert!(s.has_private_oil_material_for_export(), "history still retains exact private material");
    assert!(s.undo().is_some());
    assert_eq!(active(&s), vec![upper]);
    assert_eq!(actual(&s, upper), Some(wet.clone()));
    assert!(s.wet_material_settings().is_none(), "undo restores data, not the opt-in session mode");
    // Explicitly resume on restored owner; redo must retire it and close its
    // new active mode as well (not leave a stale prepared owner).
    assert_eq!(current(&s), upper);
    set(&s, &p);
    assert!(s.redo().is_some());
    assert!(active(&s).is_empty());
    close_assert(&s);
    assert!(s.select_layer(spare));
    set(&s, &p);
    paint(&s);
    let new = actual(&s, spare).unwrap();
    verify_kind(&new, bound);
    assert_ne!(new.store.planes, wet.store.planes);
    assert_eq!(active(&s), vec![spare]);
    let dir = folder(if bound { "oil-owner-merge-age" } else { "oil-owner-merge-legacy" });
    assert!(s.save_if_idle(text(&dir)).unwrap());
    drop(s);
    let s = opened(&dir, &gpu);
    assert_eq!(active(&s), vec![spare]);
    assert_eq!(actual(&s, spare), Some(new.clone()));
    assert!(s.undo().is_some());
    assert!(active(&s).is_empty());
    assert!(s.undo().is_some());
    assert_eq!(current(&s), lower); // choose spare
    assert!(s.undo().is_some());
    assert_eq!(active(&s), vec![upper]);
    assert_eq!(actual(&s, upper), Some(wet.clone()));
    assert!(s.redo().is_some());
    assert!(active(&s).is_empty());
    assert!(s.redo().is_some());
    assert_eq!(current(&s), spare);
    assert!(s.redo().is_some());
    assert_eq!(actual(&s, spare), Some(new));
    drop(s);
    std::fs::remove_dir_all(dir).unwrap();

    // Wet lower + completely blank upper (no lower pixel undo snapshot).
    // Explicit raster merge still retires the wet owner in that same step.
    let s = new_canvas(&gpu, 64, 64);
    let bottom = current(&s);
    set(&s, &p);
    paint(&s);
    let wet = actual(&s, bottom).unwrap();
    let empty = s.add_layer();
    let _ = active(&s);
    assert!(s.merge_down(empty));
    assert!(active(&s).is_empty());
    close_assert(&s);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s, bottom), Some(wet.clone()));
    assert!(s.redo().is_some());
    assert!(active(&s).is_empty());

    // Grouping and ungrouping merely change ancestry; the exact wet owner
    // is not physically altered and mode is not ended. Flattening does.
    let s = new_canvas(&gpu, 64, 64);
    let _lower = current(&s);
    let upper = s.add_layer();
    set(&s, &p);
    paint(&s);
    let wet = actual(&s, upper).unwrap();
    let group = s.combine_down(upper).unwrap();
    assert_eq!(active(&s), vec![upper]);
    assert_eq!(actual(&s, upper), Some(wet.clone()));
    assert!(s.wet_material_settings().is_some());
    assert!(s.ungroup(group));
    assert_eq!(actual(&s, upper), Some(wet.clone()));
    assert!(s.wet_material_settings().is_some());
    let group = s.combine_down(upper).unwrap();
    assert_eq!(active(&s), vec![upper]);
    let grouped = s.layers();
    let history = |s: &CanvasSession| s.shared.lock().canvas.as_ref().unwrap().history_at();
    let before = history(&s);
    assert_eq!(before.1, 0);
    let flat = s.flatten_group(group).unwrap();
    assert!(active(&s).is_empty());
    close_assert(&s);
    assert!(actual(&s, flat).is_none());
    let flattened = s.layers();
    let flat_pixels = s.copy_layer_contents(flat).unwrap();
    let made = history(&s);
    assert_eq!(made, (before.0 + 1, 0, before.2 + 1));
    // Flatten used to queue an unnamed GPU step; undo could move history
    // while returning None. Require the actual localized action name as
    // well as the independent step, row and complete material receipts.
    assert_eq!(s.undo().as_deref(), Some("Flatten"));
    assert_eq!(active(&s), vec![upper]);
    assert_eq!(actual(&s, upper), Some(wet.clone()));
    assert_eq!(s.layers(), grouped);
    assert_eq!(history(&s), (before.0, 1, made.2));
    assert_eq!(s.redo().as_deref(), Some("Flatten"));
    assert!(active(&s).is_empty());
    assert_eq!(s.layers(), flattened);
    assert_eq!(s.copy_layer_contents(flat).unwrap(), flat_pixels);
    assert_eq!(history(&s), made);

    // Actual row Delete, and picked group deletion; no material gets
    // transferred merely because a layer next to it has become current.
    for grouped in [false, true] {
        let s = new_canvas(&gpu, 64, 64);
        let _outside = current(&s);
        let _lower = s.add_layer();
        let upper = s.add_layer();
        set(&s, &p);
        paint(&s);
        let wet = actual(&s, upper).unwrap();
        let row = if grouped { s.combine_down(upper).unwrap() } else { upper };
        if grouped {
            assert!(s.select_layer(row));
            assert!(s.delete_picked());
        } else {
            assert!(s.delete_layer(row));
        }
        assert!(active(&s).is_empty());
        close_assert(&s);
        assert!(s.undo().is_some());
        assert_eq!(active(&s), vec![upper]);
        assert_eq!(actual(&s, upper), Some(wet));
        assert!(s.redo().is_some());
        assert!(active(&s).is_empty());
    }
    // Explicit apply mask is an ordinary raster operation, never raw paint
    // multiplication. Exact existing wet store is retained on its inverse.
    let s = new_canvas(&gpu, 64, 64);
    let id = current(&s);
    set(&s, &p);
    paint(&s);
    let wet = actual(&s, id).unwrap();
    let mask = s.add_mask(id).unwrap();
    assert_eq!(active(&s), vec![id]);
    assert!(s.merge_between(mask, id));
    assert!(active(&s).is_empty());
    close_assert(&s);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s, id), Some(wet));
    assert!(s.redo().is_some());
    assert!(active(&s).is_empty());

    // Ordinary no-oil merge remains ordinary, and does not emit an oil notice.
    let s = new_canvas(&gpu, 64, 64);
    let _ = s.add_layer();
    let id = current(&s);
    let before = s.layers();
    assert!(s.merge_down(id));
    assert!(s.take_wet_material_notice().is_none());
    assert!(s.undo().is_some());
    assert_eq!(s.layers(), before);
    assert_eq!(gpu.errors(), 0);
    eprintln!(
        "NATIVE OIL STRUCTURAL CUSTODY EXECUTED bound={bound}: upper/lower, groups, mask, delete, replacement owner, exact reopen/undo/redo"
    );
}
#[test]
fn actual_legacy_oil_structural_owner_retirement_and_history() {
    exact_routes(None);
}
#[test]
#[ignore = "needs actual native GPU and original local CIE D65/1931 fixture files"]
fn actual_aged_oil_structural_owner_retirement_and_history() {
    let [p, _] = spectral_fixture_pair();
    exact_routes(Some(p));
}
