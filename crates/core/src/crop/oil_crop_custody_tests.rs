//! Actual native private oil owner and retained-history crop admission.
//! The current renderer cannot remap conserved 7-plane stock/cohort owners
//! through arbitrary geometry. A failed request cannot flatten them.
use super::*;
use crate::{
    PenSample, PointerKind,
    history_size_tests::{folder, new_canvas, opened, text},
    oil_render::spectral_fixture_pair,
    oil_transport_planes as planes,
    wet_material::{CureSettings, WetSettings},
};
use menrva_engine::document::{Document, LayerId};
use menrva_gpu::{Gpu, LayerStore};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
struct Actual {
    visible: Vec<u8>,
    store: LayerStore,
    raw: Vec<Vec<u8>>,
}
#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    doc: Document,
    actual: Actual,
    canvas: u64,
    version: u64,
    plane_versions: Vec<u64>,
    counts: (usize, usize, u64),
    crop: (bool, bool, bool),
    revision: u64,
}
fn snapshot(s: &CanvasSession, id: LayerId) -> Snapshot {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    c.render_finished(g, &mut st.doc);
    let store = c.store(id).expect("actual native material owner").clone();
    let raw = store.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect();
    let plane_versions = store.planes.iter().map(|p| c.layer_version(*p)).collect();
    Snapshot {
        doc: st.doc.clone(),
        actual: Actual { visible: c.read_layer(g, id).unwrap(), store, raw },
        canvas: c.id(),
        version: c.layer_version(id),
        plane_versions,
        counts: c.history_at(),
        crop: (st.crop_undo.is_some(), st.crop_redo.is_some(), st.opened_crop.is_some()),
        revision: st.revision,
    }
}
fn current(s: &CanvasSession) -> LayerId {
    s.shared.lock().doc.current()
}
fn set(s: &CanvasSession, p: &Option<Arc<crate::spectral_palette::Palette>>) {
    // Binder-only deposits are intentionally transparent in the fully
    // spectral owner, yet nonempty in the physical store. The old virtual
    // renderer has a distinct binder sheen, which must remain unchanged.
    let recipe = WetSettings {
        stroke_load: 350_000,
        binder_share: 1024,
        mobility: 0,
        viscosity: 0,
        drag: 0,
        leveling: 0,
        pickup: 0,
        deposit: 500,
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
fn sample(i: u32) -> PenSample {
    PenSample {
        x: 15. + 22. * i as f32 / 12.,
        y: 24.,
        pressure: 0.85,
        tilt: 0.4,
        orientation: 0.6,
        roll: 0.,
        time_ms: 100. + f64::from(i) * 4.,
    }
}
fn end(s: &CanvasSession) {
    s.stroke_add((1..12).map(sample).collect());
    s.stroke_end(vec![sample(12)]);
    assert!(s.wet_material_receipt().is_some_and(|r| r.deposited > 0));
}
fn paint(s: &CanvasSession) {
    s.stroke_begin(PointerKind::Stylus, vec![sample(0)]);
    end(s);
}
fn blocked(s: &CanvasSession) {
    assert!(s.crop_material_refusal().is_some());
    let said = s.take_failure().expect("specific refusal, not success or generic graphics failure");
    assert!(said.contains("material"), "{said}");
    assert!(!said.contains("graphics memory"), "{said}");
    assert!(s.take_failure().is_none(), "one-shot failure already consumed");
}
fn same_storage(a: &Snapshot, b: &Snapshot) {
    assert_eq!(a.actual, b.actual);
    assert_eq!(a.canvas, b.canvas);
    assert_eq!(a.version, b.version);
    assert_eq!(a.plane_versions, b.plane_versions);
    assert_eq!(a.crop, b.crop);
}
fn actual_crop_refusal(p: Option<Arc<crate::spectral_palette::Palette>>) {
    let gpu = Gpu::headless().expect("actual native GPU, not a skipped gate");
    let bound = p.is_some();
    let s = new_canvas(&gpu, 64, 64);
    let id = current(&s);
    set(&s, &p);
    // A fresh draft has no actual material yet. Opening and then trying a
    // crop while the pen has pending material work must not cancel it.
    assert!(s.crop_material_refusal().is_none());
    s.stroke_begin(PointerKind::Stylus, vec![sample(0)]);
    assert!(s.shared.lock().wet_pending.is_some());
    assert!(!s.crop_canvas(4., 4., 48., 48., 0., false, 0, 0));
    assert!(s.take_failure().is_some_and(|n| n.contains("Lift the pen")));
    assert!(s.shared.lock().wet_pending.is_some(), "refused crop preserved uncommitted pen");
    end(&s);
    let initial = snapshot(&s, id);
    let owner = &initial.actual;
    assert_eq!(owner.store.kind, if bound { menrva_gpu::STORE_OIL_BOUND } else { menrva_gpu::STORE_OIL_MATERIAL });
    let stock = planes::validate_full(planes::Extent::new(64, 64).unwrap(), &owner.raw).unwrap();
    assert_eq!(stock.mobile[..4], [0; 4]);
    assert!(stock.mobile[4] + stock.fixed[4] > 0);
    if bound {
        assert!(owner.store.material.as_ref().unwrap().cohorts().is_some());
        assert!(owner.visible.iter().all(|&v| v == 0), "ideal transparent binder still owns stock");
    } else {
        assert!(owner.visible.as_chunks::<4>().0.iter().any(|q| q[3] > 0));
    }
    let settings = s.wet_material_settings();
    let cure = s.wet_cure_settings();
    let receipt = s.wet_material_receipt();
    let chronology = s.wet_cohort_receipt();
    let prior_view = s.shared.lock().view;
    for (rect, angle, resize, w, h) in [
        ([4., 4., 48., 48.], 0., false, 0, 0),
        ([4.25, 4.75, 47.5, 42.5], 0., false, 0, 0),
        ([4., 4., 48., 48.], 0.37, false, 0, 0),
        ([0., 0., 64., 64.], 0., true, 128, 96),
        ([0., 0., 64., 64.], 0., true, 32, 32),
        ([-8., -8., 80., 80.], 0., false, 0, 0),
        ([0., 0., 64., 64.], 0., false, 0, 0),
    ] {
        assert!(!s.crop_canvas(rect[0], rect[1], rect[2], rect[3], angle, resize, w, h));
        blocked(&s);
        assert_eq!(snapshot(&s, id), initial, "no visible/raw/age/history or canvas replacement at refusal");
        assert_eq!(s.shared.lock().view, prior_view);
        assert_eq!(s.wet_material_settings(), settings);
        assert_eq!(s.wet_cure_settings(), cure);
        assert_eq!(s.wet_material_receipt(), receipt);
        assert_eq!(s.wet_cohort_receipt(), chronology);
    }
    // An editor resize request includes a changed DPI. Neither it nor the
    // pixel resize is committed when private material preflight refuses.
    s.crop_begin();
    s.crop_set_resample(true);
    s.crop_set_size(Some(80), Some(72));
    s.crop_set_dpi(291.);
    assert!(!s.crop_end(true));
    blocked(&s);
    assert_eq!(snapshot(&s, id), initial);
    // DPI-only changes use the original metadata action, not raw remap.
    s.crop_begin();
    s.crop_set_dpi(191.);
    assert!(!s.crop_end(true));
    assert!(s.take_failure().is_none());
    assert_eq!(s.shared.lock().doc.dpi, 191.);
    let dpi = snapshot(&s, id);
    same_storage(&dpi, &initial);
    assert_eq!(dpi.counts.0, initial.counts.0 + 1);
    assert!(s.undo().is_some());
    let restored = snapshot(&s, id);
    assert_eq!(restored.doc.dpi, initial.doc.dpi);
    same_storage(&restored, &initial);
    // Explicit exit and ordinary Clear move the native store to undo.
    // A subsequent crop cannot discard that history, even with a genuinely
    // transparent ordinary current raster.
    assert!(s.set_wet_material_settings(None));
    s.clear_layer();
    let counts = {
        let mut lock = s.shared.lock();
        let st = &mut *lock;
        st.flush();
        let c = st.canvas.as_ref().unwrap();
        assert!(c.store(id).is_none());
        assert!(c.has_oil_state());
        c.history_at()
    };
    assert!(s.has_private_oil_material_for_export());
    assert!(!s.crop_canvas(8., 8., 48., 48., 0., false, 0, 0));
    blocked(&s);
    assert_eq!(s.shared.lock().canvas.as_ref().unwrap().history_at(), counts);
    // Native reopen of history-only custody: no new crop before its
    // ordinary Clear is undone, and exact physical receipt restored.
    let dir = folder(if bound { "crop-aged-history-only" } else { "crop-legacy-history-only" });
    assert!(s.save_if_idle(text(&dir)).unwrap());
    drop(s);
    let s = opened(&dir, &gpu);
    assert!(s.shared.lock().canvas.as_ref().unwrap().store(id).is_none());
    assert!(!s.crop_canvas(0., 0., 64., 64., 0., true, 32, 32));
    blocked(&s);
    assert!(s.undo().is_some());
    assert_eq!(snapshot(&s, id).actual, initial.actual);
    assert!(!s.crop_canvas(0., 0., 64., 64., 0., true, 128, 128));
    blocked(&s);
    assert!(s.redo().is_some());
    assert!(s.shared.lock().canvas.as_ref().unwrap().store(id).is_none());
    drop(s);
    std::fs::remove_dir_all(dir).unwrap();

    // An earlier wholly ordinary crop was allowed. Later material on that
    // canvas can be present in a crop-redo carrier even when current layer
    // and current native history have none. A second crop must not replace
    // that earlier exact inverse carrier.
    let s = new_canvas(&gpu, 64, 64);
    assert!(s.crop_canvas(0., 0., 48., 48., 0., false, 0, 0));
    assert!(s.take_failure().is_none());
    set(&s, &p);
    paint(&s);
    let id = current(&s);
    let earlier = snapshot(&s, id).actual;
    assert!(s.undo().is_some());
    assert!(s.undo().is_some());
    {
        let st = s.shared.lock();
        assert_eq!((st.doc.width(), st.doc.height()), (64, 64));
        assert!(!st.canvas.as_ref().unwrap().has_oil_state());
        assert!(st.crop_redo.as_ref().is_some_and(|(c, _, _)| c.has_oil_state()));
    }
    assert!(!s.crop_canvas(0., 0., 50., 50., 0., false, 0, 0));
    blocked(&s);
    assert!(s.redo().is_some());
    assert!(s.redo().is_some());
    assert_eq!(snapshot(&s, id).actual, earlier);
    drop(s);
    assert_eq!(gpu.errors(), 0);
    eprintln!(
        "NATIVE OIL CROP CUSTODY EXECUTED bound={bound}: pending pen, active transparent stock, full history and crop-redo refusal, DPI and exact reopen/undo"
    );
}
#[test]
fn actual_legacy_material_crop_and_resize_refused_full_custody() {
    actual_crop_refusal(None);
}
#[test]
#[ignore = "requires actual GPU and original local CIE D65 / 1931 files"]
fn actual_aged_material_crop_and_resize_refused_full_custody() {
    let [p, _] = spectral_fixture_pair();
    actual_crop_refusal(Some(p));
}
#[test]
fn actual_ordinary_crop_and_resize_unchanged_undo_reopen() {
    let gpu = Gpu::headless().expect("actual native GPU");
    let s = new_canvas(&gpu, 64, 64);
    let id = current(&s);
    s.set_color(1., 0., 0.);
    assert!(s.fill_layer(id.0));
    assert!(s.crop_material_refusal().is_none());
    assert!(s.crop_canvas(8., 8., 48., 40., 0., false, 0, 0));
    assert_eq!((s.info().width, s.info().height), (48, 40));
    assert!(s.undo().is_some());
    assert_eq!((s.info().width, s.info().height), (64, 64));
    assert!(s.redo().is_some());
    assert_eq!((s.info().width, s.info().height), (48, 40));
    assert!(s.crop_canvas(0., 0., 48., 40., 0., true, 96, 80));
    let final_pixels = s.copy_layer_contents(id.0).unwrap();
    assert_eq!((final_pixels.width, final_pixels.height), (96, 80));
    let center = (40 * 96 + 48) * 4;
    assert_eq!(&final_pixels.rgba[center..center + 4], &[255, 0, 0, 255]);
    assert!(s.crop_material_refusal().is_none());
    let dir = folder("ordinary-crop-control");
    assert!(s.save_if_idle(text(&dir)).unwrap());
    drop(s);
    let s = opened(&dir, &gpu);
    assert_eq!(s.copy_layer_contents(id.0).unwrap(), final_pixels);
    assert!(s.undo().is_some());
    assert_eq!((s.info().width, s.info().height), (48, 40));
    assert!(s.redo().is_some());
    assert_eq!(s.copy_layer_contents(id.0).unwrap(), final_pixels);
    assert_eq!(gpu.errors(), 0);
    drop(s);
    std::fs::remove_dir_all(dir).unwrap();
    eprintln!("NATIVE ORDINARY CROP CONTROL EXECUTED: actual crop/resize and recovered inverse");
}

#[test]
#[ignore = "requires real native GPU and original local CIE D65/1931 source files"] // i18n: literal
fn actual_aged_hidden_noncurrent_store_refuses_resize_with_ordinary_redo_retained() {
    use crate::{oil_curing::Environment, oil_curing_cohorts::Layer as Book, wet_material::WetPigment};
    use std::sync::atomic::Ordering;
    let gpu = Gpu::headless().expect("actual native GPU"); // i18n: literal
    let [palette, _] = spectral_fixture_pair();
    let s = new_canvas(&gpu, 64, 64);
    let other = current(&s);
    s.set_color(0., 0., 1.);
    assert!(s.fill_layer(other.0));
    let original_other = s.copy_layer_contents(other.0).unwrap();
    assert!(original_other.rgba.as_chunks::<4>().0.iter().all(|p| *p == [0, 0, 255, 255]));
    let owner = LayerId(s.add_layer());
    assert!(s.select_layer(owner.0));
    let recipe = WetSettings {
        material: WetPigment::WarmEarth,
        continuous_contact: true,
        stroke_load: 120_000,
        binder_share: 512,
        mobility: 0,
        viscosity: 0,
        drag: 0,
        leveling: 0,
        pickup: 0,
        deposit: 400,
        ..WetSettings::default()
    };
    let cure = CureSettings { depth: 0.5, ..CureSettings::default() };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    assert!(s.set_bound_wet_material_settings(recipe, Some(palette.clone()), Some(cure)));
    paint(&s);
    assert!(s.advance_bound_wet_material(Environment::default(), 8 * 72));
    assert!(s.set_bound_wet_material_settings(
        WetSettings { material: WetPigment::DeepBlue, ..recipe },
        Some(palette),
        Some(cure)
    ));
    paint(&s);
    let material = snapshot(&s, owner).actual;
    assert!(material.visible.as_chunks::<4>().0.iter().any(|q| q[3] > 0));
    let book = |a: &Actual| {
        let b = a.store.material.as_ref().unwrap();
        let extent = planes::Extent::new(64, 64).unwrap();
        let id = planes::Owner::new(owner.0, b.revision(), extent, planes::PALETTE_LAYOUT).unwrap();
        Book::decode_checked(id, b.cohorts().unwrap().bytes().unwrap(), &a.raw).unwrap()
    };
    let aged = book(&material);
    assert_eq!(aged.clock(), 8 * 72);
    assert_eq!(aged.cohorts().iter().map(|b| b.born()).collect::<Vec<_>>(), [0, 8 * 72]);
    let c = aged.custody();
    assert!(c.total()[0] > 0 && c.total()[1] > 0 && c.total()[4] > 0);
    assert!(c.fixed[4] > 0);

    // An actual retained carrier need not be current, visible, unlocked,
    // or in the opt-in painting mode. The ordinary selected raster must
    // not be mistaken for the only authority when resizing the artwork.
    assert!(s.set_wet_material_settings(None));
    assert!(s.set_layer_visible(owner.0, false));
    assert!(s.set_layer_locked(owner.0, true));
    assert!(s.select_layer(other.0));
    assert_eq!(current(&s), other);
    assert!(s.bound_wet_material_info().is_none());
    assert!(s.layers().iter().any(|l| l.id == owner.0 && !l.visible && l.locked && !l.current));
    assert!(s.layers().iter().any(|l| l.id == other.0 && l.current && l.visible && !l.locked));
    assert_eq!(snapshot(&s, owner).actual, material);
    assert!(s.has_private_oil_material_for_export());

    // A separate ordinary pixel step creates genuine redo on the
    // selected raster. The refused geometry must not replace that redo.
    s.set_color(0., 1., 0.);
    assert!(s.fill_layer(other.0));
    let green = s.copy_layer_contents(other.0).unwrap();
    assert!(green.rgba.as_chunks::<4>().0.iter().all(|p| *p == [0, 255, 0, 255]));
    assert!(s.undo().is_some());
    assert_eq!(s.copy_layer_contents(other.0).unwrap(), original_other);
    let before = snapshot(&s, owner);
    assert_eq!(before.counts.1, 1);
    assert_eq!(before.actual, material);
    assert!(book(&before.actual) == aged);
    let receipt = s.wet_material_receipt();
    let chronology = s.wet_cohort_receipt();
    let view = s.shared.lock().view;
    let previous = s.shared.previous_due.load(Ordering::Relaxed);

    for (x, y, w, h, angle, tw, th) in [(0., 0., 64., 64., 0., 80, 48), (0.25, 4.75, 40.5, 45.25, 0.37, 32, 96)] {
        assert!(!s.crop_canvas(x, y, w, h, angle, true, tw, th));
        blocked(&s);
        assert_eq!(snapshot(&s, owner), before);
        assert_eq!(s.copy_layer_contents(other.0).unwrap(), original_other);
        assert_eq!(s.shared.lock().view, view);
        assert_eq!(s.shared.previous_due.load(Ordering::Relaxed), previous);
        assert_eq!(s.wet_material_receipt(), receipt);
        assert_eq!(s.wet_cohort_receipt(), chronology);
        assert!(s.wet_material_settings().is_none());
    }
    // The actual editor's proposed pixel resize and DPI must both stay
    // uncommitted; its UI-only draft geometry may legitimately be closed.
    s.crop_begin();
    s.crop_set_resample(true);
    s.crop_set_size(Some(81), Some(43));
    s.crop_set_dpi(287.);
    assert!(!s.crop_end(true));
    blocked(&s);
    assert_eq!(snapshot(&s, owner), before);
    assert_eq!(s.copy_layer_contents(other.0).unwrap(), original_other);
    assert_eq!(s.shared.previous_due.load(Ordering::Relaxed), previous);
    assert_eq!(s.wet_material_receipt(), receipt);
    assert_eq!(s.wet_cohort_receipt(), chronology);

    // Save with the untouched ordinary redo and noncurrent hidden
    // age store. Reopen must still refuse: neither opening nor being
    // visually absent can reduce this carrier to an ordinary raster.
    let dir = folder("aged-hidden-noncurrent-resize-redo");
    assert!(s.save_if_idle(text(&dir)).unwrap());
    drop(s);
    let s = opened(&dir, &gpu);
    assert_eq!(current(&s), other);
    assert!(s.wet_material_settings().is_none());
    assert!(s.bound_wet_material_info().is_none());
    let reopened = snapshot(&s, owner);
    assert_eq!(reopened.actual, before.actual);
    assert_eq!(reopened.counts, before.counts);
    assert_eq!(reopened.doc, before.doc);
    assert!(book(&reopened.actual) == aged);
    assert_eq!(s.copy_layer_contents(other.0).unwrap(), original_other);
    assert!(!s.crop_canvas(0., 0., 64., 64., 0., true, 33, 85));
    blocked(&s);
    assert_eq!(snapshot(&s, owner), reopened);
    assert_eq!(s.copy_layer_contents(other.0).unwrap(), original_other);

    // Real redo changes only the ordinary selected layer. Old guarded
    // A's exact raw material, palette, age owner and visible bytes remain.
    assert!(s.redo().is_some());
    assert_eq!(s.copy_layer_contents(other.0).unwrap(), green);
    let redone = snapshot(&s, owner);
    assert_eq!(redone.counts.1, 0);
    assert_eq!(redone.actual, material);
    assert!(book(&redone.actual) == aged);
    assert!(s.undo().is_some());
    assert_eq!(s.copy_layer_contents(other.0).unwrap(), original_other);
    let undone = snapshot(&s, owner);
    assert_eq!(undone.actual, material);
    assert_eq!(undone.counts.1, 1);
    assert!(book(&undone.actual) == aged);
    assert_eq!(gpu.errors(), 0);
    drop(s);
    std::fs::remove_dir_all(dir).unwrap();
}
