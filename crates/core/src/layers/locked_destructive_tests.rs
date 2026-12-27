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
    assert!(wet.raw.iter().any(|p| p.chunks_exact(4).any(|q| q[..3] != [0, 0, 0])));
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
