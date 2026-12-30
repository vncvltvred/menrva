//! Exact locked descendant admission through actual session actions and
//! native Wet Material owner. The pure document fixture covers the engine.
use super::*;
use crate::{
    CanvasSession, PenSample, PointerKind,
    history_size_tests::new_canvas,
    oil_render::spectral_fixture_pair,
    wet_material::{CureSettings, WetSettings},
};
use menrva_gpu::{Gpu, LayerStore};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    document: Document,
    visible: Vec<u8>,
    store: LayerStore,
    raw: Vec<Vec<u8>>,
    steps: u64,
    undo: usize,
}
fn snapshot(s: &CanvasSession, id: u64) -> Snapshot {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    let l = LayerId(id);
    let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    c.render_finished(g, &mut st.doc);
    let store = c.store(l).expect("real native material").clone();
    Snapshot {
        document: st.doc.clone(),
        visible: c.read_layer(g, l).unwrap(),
        raw: store.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect(),
        store,
        steps: c.steps_made(),
        undo: c.undo_steps(),
    }
}
fn equal_material(a: &Snapshot, b: &Snapshot) {
    assert_eq!(a.visible, b.visible);
    assert_eq!(a.store, b.store);
    assert_eq!(a.raw, b.raw);
}
fn locked_routes(p: Option<Arc<crate::spectral_palette::Palette>>) {
    let gpu = Gpu::headless().expect("actual native GPU is mandatory");
    let s = new_canvas(&gpu, 64, 64);
    let a = s.layers().first().unwrap().id;
    let b = s.add_layer();
    let outer = s.combine_down(b).unwrap();
    assert!(s.select_layer(outer));
    let child = s.add_layer();
    assert_eq!(s.combine_down(child), Some(outer));
    let inner = s.combine_down(child).unwrap();
    assert_ne!(inner, outer);
    assert!(s.layers().iter().any(|l| l.id == child && l.parent == Some(inner)));
    assert!(s.layers().iter().any(|l| l.id == inner && l.parent == Some(outer)));
    // All paint belongs to the outer group: the historical single-row
    // delete fallback would otherwise insert an ordinary empty replacement.
    assert!(s.select_layer(child));
    let bound = p.is_some();
    let recipe = WetSettings {
        stroke_load: 350_000,
        binder_share: 360,
        drag: 0,
        leveling: 0,
        mobility: 0,
        pickup: 0,
        deposit: 400,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.8);
    assert!(if bound {
        s.set_bound_wet_material_settings(recipe, p, Some(CureSettings::default()))
    } else {
        s.set_wet_material_settings(Some(recipe))
    });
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
    let wet = snapshot(&s, child);
    assert_eq!(wet.store.kind, if bound { menrva_gpu::STORE_OIL_BOUND } else { menrva_gpu::STORE_OIL_MATERIAL });
    if bound {
        assert!(wet.store.material.as_ref().unwrap().cohorts().is_some());
    }
    assert!(wet.raw.iter().any(|p| p.as_chunks::<4>().0.iter().any(|q| q[..3] != [0, 0, 0])));
    let mask = s.add_mask(child).unwrap();
    for protected in [mask, child, inner] {
        assert!(s.set_layer_locked(protected, true));
        assert!(s.select_layer(outer));
        let before = snapshot(&s, child);
        let receipt = s.wet_material_receipt();
        let chronology = s.wet_cohort_receipt();
        assert!(s.layer_destructive_locked(outer));
        assert!(s.layer_destructive_locked(inner));
        assert!(
            !s.layers().iter().find(|l| l.id == outer).unwrap().locked,
            "the group itself is unlocked, not falsely labelled locked"
        );
        let options = s.layer_options(outer);
        assert!(options.iter().any(|o| o.option == LayerOption::Ungroup && o.enabled));
        assert!(options.iter().any(|o| o.option == LayerOption::Flatten && !o.enabled));
        assert!(!s.delete_layer(outer));
        assert!(!s.delete_layer(inner));
        assert!(s.flatten_group(outer).is_none());
        assert!(s.flatten_group(inner).is_none());
        assert!(s.chosen_locked());
        assert!(!s.delete_picked());
        assert_eq!(
            snapshot(&s, child),
            before,
            "refusal cannot create an empty layer, mutate ancestry, raw material, or history"
        );
        assert_eq!(s.wet_material_settings(), Some(recipe));
        assert_eq!(s.wet_material_receipt(), receipt);
        assert_eq!(s.wet_cohort_receipt(), chronology);
        if protected == mask {
            assert!(s.select_layer(child));
            let direct = snapshot(&s, child);
            assert!(s.layer_destructive_locked(child));
            assert!(s.chosen_locked());
            assert!(!s.delete_layer(child));
            assert!(!s.delete_picked());
            assert_eq!(snapshot(&s, child), direct, "a locked attached mask is part of deleting its owner");
        }
        assert!(s.set_layer_locked(protected, false));
    }
    // A group can be ungrouped without destroying or changing its
    // individually locked child's pixels/material identity.
    assert!(s.set_layer_locked(child, true));
    let unchanged = snapshot(&s, child);
    assert!(s.ungroup(inner));
    equal_material(&snapshot(&s, child), &unchanged);
    assert!(s.layers().iter().find(|l| l.id == child).unwrap().locked);
    assert!(s.undo().is_some());
    equal_material(&snapshot(&s, child), &unchanged);
    assert!(s.layers().iter().any(|l| l.id == inner));
    assert!(s.set_layer_locked(child, false));
    assert!(!s.layer_destructive_locked(outer));
    // Original ordinary success, including the sole-group deletion
    // fallback. Undo returns the exact prior owner in either history
    // representation; the structural custody packet additionally retires
    // its active store while absent.
    let before = snapshot(&s, child);
    let flattened = s.flatten_group(outer).unwrap();
    assert!(![a, b, child, mask, inner, outer].contains(&flattened));
    let flat_pixels = s.copy_layer_contents(flattened).unwrap();
    {
        let st = s.shared.lock();
        let c = st.canvas.as_ref().unwrap();
        assert!(c.store(LayerId(child)).is_none());
        assert_eq!(c.steps_made(), before.steps + 1);
        assert_eq!(c.undo_steps(), before.undo + 1);
    }
    assert_eq!(s.undo().as_deref(), Some("Flatten"));
    let restored = snapshot(&s, child);
    equal_material(&restored, &before);
    // The document deliberately retains the allocator watermark across Undo,
    // so a flattened layer's id cannot be reused while its pixels remain in redo.
    let mut expected_document = before.document.clone();
    assert_eq!(expected_document.take_id(), flattened);
    assert_eq!(restored.document, expected_document);
    assert_eq!(restored.undo, before.undo);
    assert_eq!(restored.steps, before.steps + 1);
    assert_eq!(s.redo().as_deref(), Some("Flatten"));
    assert_eq!(s.copy_layer_contents(flattened).unwrap(), flat_pixels);
    assert_eq!(s.undo().as_deref(), Some("Flatten"));
    equal_material(&snapshot(&s, child), &before);
    assert!(s.delete_layer(outer));
    let rows = s.layers();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].kind, LayerType::Paint);
    assert!(![a, b, child, mask, inner, outer].contains(&rows[0].id));
    assert!(s.undo().is_some());
    equal_material(&snapshot(&s, child), &before);
    assert_eq!(gpu.errors(), 0);
    eprintln!(
        "NATIVE LOCKED DESCENDANT CUSTODY EXECUTED bound={bound}: nested group, attached mask, no-op refusal, ungroup and exact owner undo"
    );
}
#[derive(Debug, PartialEq)]
struct AncestorPicture {
    material: Snapshot,
    composite: Vec<u8>,
    outside: Vec<u8>,
    active: Vec<u64>,
    history: (usize, usize, u64),
    revision: u64,
}

fn ancestor_picture(s: &CanvasSession, child: u64, outside: u64) -> AncestorPicture {
    let material = snapshot(s, child);
    let st = s.shared.lock();
    let (c, g) = (st.canvas.as_ref().unwrap(), st.gpu.as_ref().unwrap());
    AncestorPicture {
        material,
        composite: c.read_composite(g).unwrap(),
        outside: c.read_layer(g, LayerId(outside)).unwrap(),
        active: c.stores().into_iter().filter(|(_, s)| menrva_gpu::is_oil_kind(s.kind)).map(|(id, _)| id.0).collect(),
        history: c.history_at(),
        revision: st.revision,
    }
}

fn ancestor_flags(s: &CanvasSession, outer: u64, inner: u64, child: u64, shown: bool, locked: bool) {
    {
        let st = s.shared.lock();
        let d = &st.doc;
        assert_eq!(d.current(), LayerId(child));
        assert_eq!(d.group_of(LayerId(child)), Some(LayerId(inner)));
        assert_eq!(d.group_of(LayerId(inner)), Some(LayerId(outer)));
        let upper = d.layer(LayerId(outer)).unwrap();
        let middle = d.layer(LayerId(inner)).unwrap();
        let native = d.layer(LayerId(child)).unwrap();
        assert_eq!((upper.visible, upper.locked), (shown, locked));
        assert!(middle.visible && !middle.locked);
        assert!(native.visible && !native.locked, "inherited flags must never overwrite the native owner's own bits");
        assert_eq!(d.shows(LayerId(child)), shown);
        assert_eq!(d.is_locked(LayerId(child)), locked);
        assert_eq!(d.unseen(LayerId(child)), (!shown).then_some(Unseen::Group));
    }
    let own = s.layers().into_iter().find(|l| l.id == child).unwrap();
    assert!(own.visible && own.current);
    assert_eq!(own.locked, locked);
    assert_eq!(s.hidden_by(), (!shown).then_some(HiddenBy::Group));
    assert_eq!(
        s.why_blocked(),
        if locked {
            Some(Blocked::Locked)
        } else if !shown {
            Some(Blocked::Hidden)
        } else {
            None
        }
    );
}

fn same_ancestor_picture(
    got: &AncestorPicture,
    reference: &AncestorPicture,
    doc: &Document,
    shown: bool,
    outside_composite: &[u8],
) {
    // Exact active store identity and planes, not a visual equivalent.
    equal_material(&got.material, &reference.material);
    assert_eq!(&got.material.document, doc);
    assert_eq!(got.active, reference.active);
    assert!(got.outside == reference.outside);
    let expected = if shown { reference.composite.as_slice() } else { outside_composite };
    assert!(got.composite.as_slice() == expected);
}

fn ancestor_samples(y: f32, from: f64) -> [PenSample; 4] {
    let pen = |x, pressure, dt| PenSample { x, y, pressure, tilt: 0.4, orientation: 0.6, roll: 0., time_ms: from + dt };
    [pen(18., 0.44, 0.), pen(26., 0.8, 10.), pen(34., 0.55, 20.), pen(43., 0.85, 30.)]
}

fn ancestor_draw(s: &CanvasSession, p: &[PenSample; 4]) {
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(p[1..3].to_vec());
    s.stroke_end(vec![p[3]]);
}

#[test]
#[ignore = "requires actual native GPU and original local CIE D65/1931 files"] // i18n: literal
fn actual_aged_child_inherited_visibility_lock_and_history_preserve_material_and_open_input() {
    use crate::{oil_curing::Environment, oil_curing_cohorts::Layer as Book, oil_transport_planes as planes};
    use std::sync::atomic::Ordering;
    let gpu = Gpu::headless().expect("native aged ancestor history requires GPU"); // i18n: literal
    let [palette, _] = spectral_fixture_pair();
    let s = new_canvas(&gpu, 64, 64);
    // An opaque independent outside row is our exact hidden-group
    // composite witness, not an approximate screenshot comparison.
    let outside = s.shared.lock().doc.current().0;
    s.set_color(0.1, 0.3, 0.8);
    assert!(s.fill_layer(outside));
    let outside_composite = {
        let mut st = s.shared.lock();
        st.flush();
        st.canvas.as_ref().unwrap().read_composite(st.gpu.as_ref().unwrap()).unwrap()
    };
    let _ = s.add_layer();
    let child = s.add_layer();
    let inner = s.combine_down(child).unwrap();
    assert!(s.select_layer(inner));
    let outer = s.group_picked();
    assert_ne!(outer, 0);
    assert_ne!(outer, inner);
    assert!(s.select_layer(child));
    ancestor_flags(&s, outer, inner, child, true, false);
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 90_000,
        binder_share: 512,
        deposit: 340,
        mobility: 0,
        drag: 0,
        leveling: 0,
        pickup: 0,
        ..WetSettings::default()
    };
    let cure = CureSettings::default();
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let activate = || assert!(s.set_bound_wet_material_settings(recipe, Some(palette.clone()), Some(cure)));
    activate();
    ancestor_draw(&s, &ancestor_samples(23., 100.));
    assert!(s.wet_material_receipt().is_some_and(|r| r.deposited > 0));
    assert!(s.advance_bound_wet_material(Environment::default(), 8 * 24));
    let aged = ancestor_picture(&s, child, outside);
    let book = |snap: &Snapshot| {
        let b = snap.store.material.as_ref().unwrap();
        let owner =
            planes::Owner::new(child, b.revision(), planes::Extent::new(64, 64).unwrap(), planes::PALETTE_LAYOUT)
                .unwrap();
        Book::decode_checked(owner, b.cohorts().unwrap().bytes().unwrap(), &snap.raw).unwrap()
    };
    assert_eq!(book(&aged.material).clock(), 8 * 24);
    assert_eq!(aged.active, [child]);
    assert!(aged.composite != outside_composite);

    // Independent uninterrupted second pen over the actual nested owner.
    // Undo it to a real redo, then replay the same actual pressure/input
    // with no-op layer commands between Begin and its queued lift.
    let next = ancestor_samples(42., 1000.);
    ancestor_draw(&s, &next);
    let reference = ancestor_picture(&s, child, outside);
    assert_ne!(reference.material.raw, aged.material.raw);
    let receipt = s.wet_material_receipt().unwrap();
    let chronology = s.wet_cohort_receipt().unwrap();
    assert!(receipt.deposited > 0);
    assert!(s.undo().is_some());
    activate();
    let before = ancestor_picture(&s, child, outside);
    equal_material(&before.material, &aged.material);
    assert_eq!(before.history.1, 1);
    let prior_receipt = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(next[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 60., y: 60., pressure: 1., ..next[2] }]);
    assert!(s.shared.input_waiting());
    let queued = || {
        let bits = |p: &PenSample| {
            [
                u64::from(p.x.to_bits()),
                u64::from(p.y.to_bits()),
                u64::from(p.pressure.to_bits()),
                u64::from(p.tilt.to_bits()),
                u64::from(p.orientation.to_bits()),
                u64::from(p.roll.to_bits()),
                p.time_ms.to_bits(),
            ]
        };
        let q = s.shared.queued.lock();
        (
            q.samples.iter().map(bits).collect::<Vec<_>>(),
            q.predicted.as_ref().map(|p| p.iter().map(bits).collect::<Vec<_>>()),
            q.steps.len(),
        )
    };
    let waiting = queued();
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    let notice = s.shared.lock().wet_notice.clone();
    let check_noop = |changed: bool| {
        assert!(!changed);
        assert!(ancestor_picture(&s, child, outside) == before);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(queued(), waiting);
        let st = s.shared.lock();
        assert!(st.wet_pending.is_some());
        assert_eq!(st.wet_notice, notice);
        assert_eq!(st.wet_settings, Some(recipe));
        assert_eq!(st.wet_receipt, prior_receipt);
        assert_eq!(st.wet_cohort_receipt, prior_age);
    };
    for id in [outer, inner, child] {
        check_noop(s.set_layer_visible(id, true));
        check_noop(s.set_layer_locked(id, false));
    }
    assert!(!s.stroke_lift(vec![next[3]]));
    let committed = ancestor_picture(&s, child, outside);
    s.shared.set_frames_take_pen(false);
    let _ = s.shared.take_lift_ended();
    assert!(!s.shared.lift_waits() && !s.shared.input_waiting());
    assert!(!s.shared.stroke_open.load(Ordering::Acquire));
    // The independently replayed paint may retain a higher allocation
    // watermark; compare actual pigment bytes and exact binding, then
    // pin this committed owner's own plane IDs for all following edits.
    assert!(committed.material.visible == reference.material.visible);
    assert!(committed.material.raw == reference.material.raw);
    assert_eq!(committed.material.store.kind, reference.material.store.kind);
    assert_eq!(committed.material.store.material, reference.material.store.material);
    assert_eq!(committed.history.0, before.history.0 + 1);
    assert_eq!(committed.history.1, 0);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), Some(chronology.clone()));
    let retained = book(&committed.material);
    assert_eq!(retained.cohorts().iter().map(|c| c.born()).collect::<Vec<_>>(), [0, 8 * 24]);

    let check = |doc: &Document, shown, locked, expected_history| {
        ancestor_flags(&s, outer, inner, child, shown, locked);
        let now = ancestor_picture(&s, child, outside);
        same_ancestor_picture(&now, &committed, doc, shown, &outside_composite);
        assert_eq!(now.history, expected_history);
        assert!(book(&now.material) == retained);
        assert_eq!(s.wet_material_settings(), Some(recipe));
        assert_eq!(s.wet_material_receipt(), Some(receipt));
        assert_eq!(s.wet_cohort_receipt(), Some(chronology.clone()));
        now
    };
    let original_doc = committed.material.document.clone();
    let mut hidden_doc = original_doc.clone();
    assert!(hidden_doc.set_visible(LayerId(outer), false));
    let mut locked_doc = original_doc.clone();
    assert!(locked_doc.set_locked(LayerId(outer), true));

    // Each genuinely different ancestor edit cancels an incompatible
    // actual unlifted pen, records ONE document step, preserves the
    // material's visibility flag, own lock, owner ID and all planes.
    let begin = |p: &[PenSample; 4]| {
        s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
        s.stroke_add(vec![p[1]]);
        assert!(s.shared.lock().wet_pending.is_some());
    };
    let cancel_then_lift = |p: &[PenSample; 4]| {
        assert!(s.shared.lock().wet_pending.is_none());
        let (why, error) = s.take_wet_material_notice().unwrap();
        assert!(error && why.contains("cancelled"));
        s.stroke_end(vec![p[3]]);
    };
    let refused = |p: &[PenSample; 4]| {
        s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
        assert!(s.shared.lock().wet_pending.is_none());
        s.stroke_add(vec![p[1]]);
        s.stroke_end(vec![p[3]]);
        let (why, error) = s.take_wet_material_notice().unwrap();
        assert!(error);
        assert_eq!(why, "Choose an unlocked visible ordinary paint layer without alpha lock.");
    };

    let hidden_pen = ancestor_samples(15., 2000.);
    begin(&hidden_pen);
    assert!(s.set_layer_visible(outer, false));
    cancel_then_lift(&hidden_pen);
    let hide_history = (committed.history.0 + 1, 0, committed.history.2 + 1);
    let hidden = check(&hidden_doc, false, false, hide_history);
    // The child's own checked visibility is not a request to expose
    // its ancestor. A repeated hidden ancestor also changes nothing.
    assert!(!s.set_layer_visible(child, true));
    assert!(!s.set_layer_visible(inner, true));
    assert!(!s.set_layer_visible(outer, false));
    refused(&ancestor_samples(15., 3000.));
    assert!(ancestor_picture(&s, child, outside) == hidden);
    assert_eq!(s.undo().as_deref(), Some("Toggle visibility"));
    let hide_undo = (committed.history.0, 1, hide_history.2);
    check(&original_doc, true, false, hide_undo);
    assert_eq!(s.redo().as_deref(), Some("Toggle visibility"));
    check(&hidden_doc, false, false, hide_history);
    assert_eq!(s.undo().as_deref(), Some("Toggle visibility"));
    check(&original_doc, true, false, hide_undo);

    let locked_pen = ancestor_samples(15., 4000.);
    begin(&locked_pen);
    assert!(s.set_layer_locked(outer, true));
    cancel_then_lift(&locked_pen);
    let lock_history = (committed.history.0 + 1, 0, hide_history.2 + 1);
    let locked = check(&locked_doc, true, true, lock_history);
    assert!(!s.set_layer_locked(outer, true));
    assert!(!s.set_layer_visible(child, true));
    refused(&ancestor_samples(15., 5000.));
    assert!(ancestor_picture(&s, child, outside) == locked);
    assert_eq!(s.undo().as_deref(), Some("lock Layer Group"));
    let lock_undo = (committed.history.0, 1, lock_history.2);
    check(&original_doc, true, false, lock_undo);
    assert_eq!(s.redo().as_deref(), Some("lock Layer Group"));
    check(&locked_doc, true, true, lock_history);

    // An explicit unlock on the CHILD is different: its own lock is
    // false but the inherited outer lock is a real edit to remove.
    assert!(s.set_layer_locked(child, false));
    let unlock_history = (lock_history.0 + 1, 0, lock_history.2 + 1);
    check(&original_doc, true, false, unlock_history);
    assert_eq!(s.undo().as_deref(), Some("unlock Layer Group"));
    check(&locked_doc, true, true, (lock_history.0, 1, unlock_history.2));
    assert_eq!(s.redo().as_deref(), Some("unlock Layer Group"));
    check(&original_doc, true, false, unlock_history);
    assert_eq!(gpu.errors(), 0);
}

#[test]
fn actual_locked_descendant_legacy_material_group_delete_and_flatten() {
    locked_routes(None);
}
#[test]
#[ignore = "requires actual native GPU and original local CIE D65/1931 files"]
fn actual_locked_descendant_aged_material_group_delete_and_flatten() {
    let [palette, _] = spectral_fixture_pair();
    locked_routes(Some(palette));
}

#[test]
#[ignore = "requires actual native GPU and original local CIE D65/1931 files"] // i18n: literal
fn actual_retained_clock_refuses_effective_hidden_owner_then_advances_and_conserves_on_reveal() {
    use crate::{
        oil_curing::Environment, oil_curing_cohorts::Layer as Book, oil_transport as t, oil_transport_planes as planes,
    };
    let gpu = Gpu::headless().expect("actual native GPU"); // i18n: literal
    let [palette, _] = spectral_fixture_pair();
    let s = new_canvas(&gpu, 64, 64);
    let outside = s.layers().first().unwrap().id;
    let _ = s.add_layer();
    let owner = s.add_layer();
    let group = s.combine_down(owner).unwrap();
    assert!(s.select_layer(owner));
    assert!(s.layers().iter().any(|l| l.current && l.id == owner && l.parent == Some(group)));
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 90_000,
        binder_share: 512,
        mobility: 0,
        drag: 0,
        leveling: 0,
        pickup: 0,
        deposit: 340,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    assert!(s.set_bound_wet_material_settings(recipe, Some(palette), Some(CureSettings::default())));
    ancestor_draw(&s, &ancestor_samples(32., 100.));
    assert!(s.wet_material_receipt().is_some_and(|r| r.deposited > 0));
    let seeded = snapshot(&s, owner);
    let seed_info = s.bound_wet_material_info().unwrap();
    assert!(seed_info.aged && seed_info.max_advance_ticks >= 8);
    let receipt = s.wet_material_receipt();
    let chronology = s.wet_cohort_receipt();
    let extent = planes::Extent::new(64, 64).unwrap();
    let checked_book = |p: &Snapshot| {
        let b = p.store.material.as_ref().unwrap();
        let address = planes::Owner::new(owner, b.revision(), extent, planes::PALETTE_LAYOUT).unwrap();
        Book::decode_checked(address, b.cohorts().unwrap().bytes().unwrap(), &p.raw).unwrap()
    };
    let original_book = checked_book(&seeded);
    assert_eq!(original_book.clock(), 0);
    let totals = |p: &Snapshot| -> [u64; t::CHANNELS] {
        let c = planes::validate_full(extent, &p.raw).unwrap();
        std::array::from_fn(|i| c.mobile[i] + c.fixed[i])
    };
    let seed_totals = totals(&seeded);
    assert!(seed_totals.iter().sum::<u64>() > 0);

    let refuse = |by: HiddenBy| {
        assert_eq!(s.hidden_by(), Some(by));
        let actual = snapshot(&s, owner);
        equal_material(&actual, &seeded);
        assert!(checked_book(&actual) == original_book);
        let info = s.bound_wet_material_info().unwrap();
        assert_eq!((info.revision, info.clock), (seed_info.revision, seed_info.clock));
        assert_eq!(info.max_advance_ticks, seed_info.max_advance_ticks);
        let edits = s.edits();
        let state = s.info();
        assert!(!s.advance_bound_wet_material(Environment::default(), 8));
        assert!(s.take_wet_material_notice().is_some_and(|(m, e)| {
            e && m == "Choose an unlocked visible ordinary paint layer without alpha lock." // i18n: literal
        }));
        assert!(snapshot(&s, owner) == actual);
        assert_eq!(s.edits(), edits);
        let now = s.info();
        assert_eq!((now.revision, now.can_undo, now.can_redo), (state.revision, state.can_undo, state.can_redo));
        assert_eq!(s.wet_material_receipt(), receipt);
        assert_eq!(s.wet_cohort_receipt(), chronology);
    };
    assert!(s.set_layer_visible(group, false));
    assert!(s.layers().iter().any(|l| l.id == owner && l.visible && l.current));
    refuse(HiddenBy::Group);
    assert!(s.set_layer_visible(group, true));
    assert!(s.set_layer_visible(owner, false));
    refuse(HiddenBy::Itself);
    assert!(s.set_layer_visible(owner, true));
    assert!(s.set_solo(Some(outside)));
    refuse(HiddenBy::Solo);
    assert!(s.set_solo(None));

    assert_eq!(s.hidden_by(), None);
    let before = snapshot(&s, owner);
    equal_material(&before, &seeded);
    let history = s.edits();
    assert!(s.advance_bound_wet_material(Environment::default(), 8));
    let after = snapshot(&s, owner);
    assert_eq!(after.document, before.document);
    let updated = s.bound_wet_material_info().unwrap();
    assert_eq!(updated.palette.id(), seed_info.palette.id());
    assert_eq!(updated.revision, seed_info.revision + 1);
    assert_eq!(updated.clock, 8);
    let advanced_book = checked_book(&after);
    assert_eq!(advanced_book.clock(), 8);
    assert_eq!(totals(&after), seed_totals);
    assert_eq!(after.steps, before.steps + 1);
    assert_eq!(s.edits(), history + 2);
    assert!(s.wet_cohort_receipt().and_then(|r| r.advance).is_some_and(|a| a.ticks == 8));
    assert!(s.undo().is_some());
    let undone = snapshot(&s, owner);
    equal_material(&undone, &before);
    assert!(checked_book(&undone) == original_book);
    assert_eq!(s.bound_wet_material_info().unwrap().clock, 0);
    assert!(s.redo().is_some());
    let redone = snapshot(&s, owner);
    equal_material(&redone, &after);
    assert!(checked_book(&redone) == advanced_book);
    assert_eq!(totals(&redone), seed_totals);
    assert_eq!(gpu.errors(), 0);
}
