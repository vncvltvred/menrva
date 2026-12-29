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
    paint_at(s, 32., 100.);
}
fn paint_at(s: &CanvasSession, y: f32, from: f64) {
    let sample = |i: u32| PenSample {
        x: 18. + 24. * i as f32 / 12.,
        y,
        pressure: 0.85,
        tilt: 0.4,
        orientation: 0.6,
        roll: 0.,
        time_ms: from + f64::from(i) * 4.,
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
    assert!(a.raw.iter().any(|plane| plane.as_chunks::<4>().0.iter().any(|px| px[..3] != [0, 0, 0])));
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
// Captures actual layer bytes as well as panel rows. The latter deliberately
// excludes private document allocator state: undo retains high-water IDs.
#[derive(Clone, PartialEq)]
struct GroupPicture {
    rows: Vec<LayerInfo>,
    current: u64,
    chosen: Vec<u64>,
    rgba: Vec<(u64, Vec<u8>)>,
    composite: Vec<u8>,
    active: Vec<u64>,
}
impl GroupPicture {
    fn raster(&self, id: u64) -> &[u8] {
        &self.rgba.iter().find(|(layer, _)| *layer == id).expect("actual paint row").1 // i18n: literal
    }
    fn without_session_picks(&self) -> Self {
        // Document::picked is explicitly session-only, including its
        // copies in history. Opening must not invent saved picks.
        let mut copy = self.clone();
        for row in &mut copy.rows {
            row.picked = false;
        }
        copy.chosen = vec![copy.current];
        copy
    }
    fn assert_same(&self, actual: &Self) {
        assert_eq!(actual.rows, self.rows);
        assert_eq!(actual.current, self.current);
        assert_eq!(actual.chosen, self.chosen);
        assert_eq!(actual.active, self.active);
        assert!(actual.rgba == self.rgba, "exact per-row native raster bytes");
        assert!(actual.composite == self.composite, "exact actual composite");
    }
}
fn group_picture(s: &CanvasSession) -> GroupPicture {
    let (rgba, composite, active) = {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        c.render_finished(g, &mut st.doc);
        let rgba = st.doc.pixel_layer_ids().map(|id| (id.0, c.read_layer(g, id).unwrap())).collect();
        let composite = c.read_composite(g).unwrap();
        let mut active: Vec<u64> =
            c.stores().into_iter().filter(|(_, s)| menrva_gpu::is_oil_kind(s.kind)).map(|(id, _)| id.0).collect();
        active.sort_unstable();
        (rgba, composite, active)
    };
    GroupPicture { rows: s.layers(), current: current(s), chosen: s.chosen_layers(), rgba, composite, active }
}
fn chronological_book(a: &Actual, id: u64) -> crate::oil_curing_cohorts::Layer {
    use crate::oil_transport_planes as planes;
    let b = a.store.material.as_ref().unwrap();
    assert_eq!(a.raw.len(), planes::PLANES);
    assert!(b.palette().bytes().is_some());
    let owner =
        planes::Owner::new(id, b.revision(), planes::Extent::new(64, 64).unwrap(), planes::PALETTE_LAYOUT).unwrap();
    crate::oil_curing_cohorts::Layer::decode_checked(owner, b.cohorts().unwrap().bytes().unwrap(), &a.raw).unwrap()
}
fn assert_exact_group_owner(s: &CanvasSession, id: u64, expected: &Actual, book: &crate::oil_curing_cohorts::Layer) {
    assert_eq!(active(s), [id]);
    let got = actual(s, id).unwrap();
    // Actual includes the exact bound revision, palette and cohort blob
    // bodies, plane IDs, every raw plane and the visible layer bytes.
    assert!(got == *expected, "exact aged owner not a replacement or a raster");
    assert!(chronological_book(&got, id) == *book, "exact decoded owner and chronological custody");
}

#[test]
#[ignore = "needs actual native GPU and original local CIE D65/1931 fixture files"] // i18n: literal
fn actual_aged_group_duplicate_collapsed_merge_redo_reopens_with_exact_material_owner() {
    use crate::oil_curing::Environment;
    let gpu = Gpu::headless().expect("native aged group history requires GPU"); // i18n: literal
    let [palette, _] = spectral_fixture_pair();
    let dir = folder("aged-group-duplicate-collapsed-merge-redo");
    let s = new_canvas(&gpu, 64, 64);
    let spare = current(&s);
    s.set_color(0.8, 0.17, 0.12);
    assert!(s.fill_layer(spare));
    let lower = s.add_layer();
    s.set_color(0.05, 0.65, 0.18);
    assert!(s.fill_layer(lower));
    let owner = s.add_layer();
    set(&s, &Some(palette));
    paint(&s);
    let young = actual(&s, owner).unwrap();
    verify_kind(&young, true);
    assert_eq!(chronological_book(&young, owner).clock(), 0);
    assert!(s.advance_bound_wet_material(Environment::default(), 8 * 24));
    let aged = actual(&s, owner).unwrap();
    let aged_book = chronological_book(&aged, owner);
    assert_eq!(aged_book.clock(), 8 * 24);
    assert_ne!(aged.store.material, young.store.material);
    // A fresh real stroke at the advanced tick leaves two actual age
    // cohorts with different birth times. No synthetic metadata.
    paint_at(&s, 47., 5000.);
    let wet = actual(&s, owner).unwrap();
    verify_kind(&wet, true);
    let book = chronological_book(&wet, owner);
    assert_eq!(book.clock(), 8 * 24);
    assert_eq!(book.cohorts().iter().map(|c| c.born()).collect::<Vec<_>>(), [0, 8 * 24]);

    let group = s.combine_down(owner).unwrap();
    assert!(s.set_group_collapsed(group, true));
    assert!(s.pick_layer(spare));
    let original = group_picture(&s);
    assert_eq!(original.current, owner);
    assert_eq!(original.chosen, [spare, owner]);
    assert_eq!(original.rows.iter().map(|l| l.id).collect::<Vec<_>>(), [group, owner, lower, spare]);
    assert!(original.rows.iter().find(|l| l.id == group).unwrap().collapsed);
    assert_exact_group_owner(&s, owner, &wet, &book);
    let history = |s: &CanvasSession| s.shared.lock().canvas.as_ref().unwrap().history_at();
    let one_group_history = history(&s);

    let copy = s.duplicate_layer(group).unwrap();
    assert_ne!(copy, group);
    let copies: Vec<u64> = s.shared.lock().doc.contents(LayerId(copy)).into_iter().map(|id| id.0).collect();
    assert_eq!(copies.len(), 2);
    let (copy_lower, copy_painted) = (copies[0], copies[1]);
    assert!([copy, copy_lower, copy_painted].iter().all(|id| !original.rows.iter().any(|l| l.id == *id)));
    let before_merge = group_picture(&s);
    assert_eq!(before_merge.current, copy);
    assert_eq!(before_merge.chosen, [spare, copy]);
    assert_eq!(
        before_merge.rows.iter().map(|l| l.id).collect::<Vec<_>>(),
        [copy, copy_painted, copy_lower, group, owner, lower, spare]
    );
    assert!(before_merge.rows.iter().find(|l| l.id == copy).unwrap().collapsed);
    assert_eq!(before_merge.raster(copy_lower), original.raster(lower));
    assert_eq!(before_merge.raster(copy_painted), wet.visible.as_slice());
    assert_eq!(before_merge.raster(spare), original.raster(spare));
    assert!(actual(&s, copy_painted).is_none() && actual(&s, copy_lower).is_none());
    assert_exact_group_owner(&s, owner, &wet, &book);
    let dup_history = history(&s);
    assert_eq!(dup_history, (one_group_history.0 + 1, 0, one_group_history.2 + 1));

    // A pinch across two group roots overrides the current/picked
    // choice. Flatten(lower group) + MergeMany(copy group) must be one
    // undoable action, with the exact older material as its inverse.
    assert!(s.merge_between(group, copy));
    close_assert(&s);
    let merged = group_picture(&s);
    let raster = merged.current;
    assert!(!before_merge.rows.iter().any(|l| l.id == raster));
    assert_eq!(merged.rows.iter().map(|l| l.id).collect::<Vec<_>>(), [raster, spare]);
    assert_eq!(merged.chosen, [raster]);
    assert!(merged.active.is_empty() && actual(&s, raster).is_none());
    assert_eq!(merged.raster(spare), original.raster(spare));
    assert!(merged.raster(raster).as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    assert_ne!(merged.raster(raster), original.raster(lower), "actual aged projection contributes to the raster");
    assert!(s.has_private_oil_material_for_export(), "the collapsed inverse still holds the original material");
    let merged_history = history(&s);
    // Two real GPU substeps, one public undo count.
    assert_eq!(merged_history, (dup_history.0 + 1, 0, dup_history.2 + 2));
    assert_eq!(s.undo().as_deref(), Some("merge layers"));
    before_merge.assert_same(&group_picture(&s));
    assert_exact_group_owner(&s, owner, &wet, &book);
    assert!(s.wet_material_settings().is_none());
    let undone_history = (dup_history.0, 1, merged_history.2);
    assert_eq!(history(&s), undone_history);

    // Crucial persisted direction: the collapsed merge is in REDO
    // at save, not merely a serialized step in the undo stack.
    assert!(s.save_if_idle(text(&dir)).unwrap());
    drop(s);
    let s = opened(&dir, &gpu);
    let reopened = before_merge.without_session_picks();
    reopened.assert_same(&group_picture(&s));
    assert_exact_group_owner(&s, owner, &wet, &book);
    assert!(actual(&s, copy_painted).is_none() && actual(&s, copy_lower).is_none());
    assert_eq!(history(&s), undone_history);
    assert!(s.wet_material_settings().is_none());
    assert_eq!(s.redo().as_deref(), Some("merge layers"));
    merged.assert_same(&group_picture(&s));
    assert!(actual(&s, raster).is_none());
    assert!(s.has_private_oil_material_for_export());
    assert_eq!(history(&s), merged_history);
    assert_eq!(s.undo().as_deref(), Some("merge layers"));
    reopened.assert_same(&group_picture(&s));
    assert_exact_group_owner(&s, owner, &wet, &book);

    // The preceding real duplicate also survived saved history. Undo
    // restores the original current owner and removes exactly the copy
    // IDs; redo gives the same IDs and raster bytes, never a new store.
    assert_eq!(s.undo().as_deref(), Some("duplicate layer"));
    original.without_session_picks().assert_same(&group_picture(&s));
    assert_exact_group_owner(&s, owner, &wet, &book);
    assert_eq!(history(&s), (one_group_history.0, 2, merged_history.2));
    assert_eq!(s.redo().as_deref(), Some("duplicate layer"));
    reopened.assert_same(&group_picture(&s));
    assert_exact_group_owner(&s, owner, &wet, &book);
    assert!(actual(&s, copy_painted).is_none() && actual(&s, copy_lower).is_none());
    assert_eq!(history(&s), undone_history);
    assert_eq!(s.redo().as_deref(), Some("merge layers"));
    merged.assert_same(&group_picture(&s));
    assert!(actual(&s, raster).is_none());
    assert_eq!(history(&s), merged_history);
    assert_eq!(gpu.errors(), 0);
    drop(s);
    std::fs::remove_dir_all(dir).unwrap();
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
