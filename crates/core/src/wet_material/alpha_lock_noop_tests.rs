//! A redundant alpha-lock command has no document change to justify
//! settling the artist's actual unlifted Wet Material input.
use super::*;
use crate::history_size_tests::{gpu, new_canvas};
use menrva_engine::document::Document;
use menrva_gpu::LayerStore;
use std::sync::{Arc, atomic::Ordering};

#[derive(Debug, PartialEq)]
struct Actual {
    canvas: u64,
    document: Document,
    history: (usize, usize, u64),
    revision: u64,
    layers: Vec<(LayerId, u64, Vec<u8>, Option<LayerStore>, Vec<Vec<u8>>)>,
}
fn actual(s: &CanvasSession) -> Actual {
    let mut st = s.shared.lock();
    st.flush();
    let (c, g) = (st.canvas.as_ref().unwrap(), st.gpu.as_ref().unwrap());
    Actual {
        canvas: c.id(),
        document: st.doc.clone(),
        history: c.history_at(),
        revision: st.revision,
        layers: st
            .doc
            .pixel_layer_ids()
            .map(|id| {
                let store = c.store(id).cloned();
                let raw = store
                    .as_ref()
                    .map(|r| r.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect())
                    .unwrap_or_default();
                (id, c.layer_version(id), c.read_layer(g, id).unwrap(), store, raw)
            })
            .collect(),
    }
}
fn same_material(a: &Actual, b: &Actual, id: LayerId) {
    let a = a.layers.iter().find(|r| r.0 == id).unwrap();
    let b = b.layers.iter().find(|r| r.0 == id).unwrap();
    assert_eq!(a.2, b.2);
    assert_eq!(a.4, b.4);
    let (a, b) = (a.3.as_ref().unwrap(), b.3.as_ref().unwrap());
    assert_eq!((a.kind, &a.material), (b.kind, &b.material));
}
fn points(y: f32, time: f64) -> [PenSample; 4] {
    let pen =
        |x, pressure, dt| PenSample { x, y, pressure, tilt: 0.47, orientation: 0.6, roll: 0.1, time_ms: time + dt };
    [pen(26., 0.42, 0.), pen(32., 0.9, 10.), pen(39., 0.55, 20.), pen(47., 0.83, 30.)]
}
fn draw(s: &CanvasSession, p: [PenSample; 4]) {
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(p[1..3].to_vec());
    s.stroke_end(vec![p[3]]);
}
fn queue(s: &CanvasSession) -> (Vec<[u64; 7]>, Option<Vec<[u64; 7]>>, usize) {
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
    (q.samples.iter().map(bits).collect(), q.predicted.as_ref().map(|p| p.iter().map(bits).collect()), q.steps.len())
}
fn fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native alpha-lock material no-op requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let owner = s.shared.lock().doc.current();
    let other = LayerId(s.add_layer());
    assert_ne!(owner, other);
    assert!(s.set_layer_alpha_lock(other.0, true));
    assert!(s.select_layer(owner.0));
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 90_000,
        binder_share: t::ONE / 2,
        deposit: t::ONE / 3,
        drag: 0,
        leveling: 0,
        pickup: 0,
        ..WetSettings::default()
    };
    let activate = || {
        if palette.is_some() {
            assert!(s.set_bound_wet_material_settings(recipe, palette.clone(), curing));
        } else {
            assert!(s.set_wet_material_settings(Some(recipe)));
        }
    };
    activate();
    draw(&s, points(21., 100.));
    let seed = actual(&s);
    let next = points(43., 200.);
    draw(&s, next);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0);
    assert_ne!(reference.layers, seed.layers);
    assert!(s.undo().is_some());
    activate();
    let before = actual(&s);
    assert_eq!(before.history.1, 1);
    let prior_receipt = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(next[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 90., y: 90., pressure: 1., ..next[2] }]);
    assert!(s.shared.input_waiting());
    let pending = || {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        (
            (p.settings, p.tool, p.layer, p.canvas, p.version, p.pointer),
            (p.diameter.to_bits(), p.opacity.to_bits(), p.scale.to_bits(), p.rotation.to_bits(), p.travel.to_bits()),
            p.pressing,
            p.input.clone(),
            p.samples.clone(),
            p.preparation.clone(),
            p.binding.clone(),
            p.refused,
            st.wet_notice.clone(),
        )
    };
    let captured = pending();
    assert_eq!(captured.4.len(), 1);
    let waiting = queue(&s);
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    // Both values on different real rows, plus missing id. The exact
    // no-op must occur before any finish_stroke or settlement side effects.
    for (id, on) in [(owner.0, false), (other.0, true), (u64::MAX, false), (owner.0, false)] {
        assert!(!s.set_layer_alpha_lock(id, on));
        // Compare actual document/history/visible/raw first, then prove the
        // real still-open input was not silently cancelled by a no-op.
        assert!(actual(&s) == before);
        assert!(pending() == captured);
        assert_eq!(queue(&s), waiting);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.wet_material_receipt(), prior_receipt);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
    }
    assert!(!s.stroke_lift(vec![next[3]]));
    let completed = actual(&s);
    s.shared.set_frames_take_pen(false);
    assert!(!s.shared.input_waiting() && !s.shared.lift_waits());
    let _ = s.shared.take_lift_ended();
    same_material(&completed, &reference, owner);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    assert_eq!(completed.history.0, before.history.0 + 1);
    assert_eq!(completed.history.1, 0);
    assert!(!completed.document.layer(owner).unwrap().alpha_lock);
    assert!(completed.document.layer(other).unwrap().alpha_lock);

    // A genuinely changed alpha lock remains an intentional edit. Its
    // existing settlement policy cancels the incompatible unlifted Wet
    // pen, records one real document step, and never commits that pen.
    let later = points(69., 400.);
    s.stroke_begin(PointerKind::Stylus, vec![later[0]]);
    s.stroke_add(vec![later[1]]);
    assert!(s.shared.lock().wet_pending.is_some());
    assert!(s.set_layer_alpha_lock(owner.0, true));
    assert!(s.shared.lock().wet_pending.is_none());
    let (why, error) = s.take_wet_material_notice().unwrap();
    assert!(error);
    assert!(why.contains("cancelled"));
    s.stroke_end(vec![later[3]]);
    let locked = actual(&s);
    assert!(locked.document.layer(owner).unwrap().alpha_lock);
    same_material(&locked, &completed, owner);
    assert_eq!(locked.history.0, completed.history.0 + 1);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    assert!(s.undo().is_some());
    let restored = actual(&s);
    assert!(!restored.document.layer(owner).unwrap().alpha_lock);
    same_material(&restored, &completed, owner);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_same_alpha_lock_does_not_settle_queued_wet_material() {
    fixture(None, None);
}
#[test]
#[ignore = "requires native GPU and exact original CIE reference files"] // i18n: literal
fn actual_same_alpha_lock_preserves_bound_and_chronological_material() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    fixture(Some(palette.clone()), None);
    fixture(Some(palette), Some(CureSettings::default()));
}

#[test]
fn actual_same_alpha_lock_does_not_finish_an_ordinary_pen_but_real_toggle_records() {
    let g = gpu().expect("native ordinary alpha-lock no-op control requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    crate::tests::no_streamline(&s);
    s.set_brush_size(0.19);
    let owner = s.shared.lock().doc.current();
    let before = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    assert!(s.shared.lock().stroke.is_some());
    assert!(!s.set_layer_alpha_lock(owner.0, false));
    assert!(s.shared.lock().stroke.is_some());
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let painted = actual(&s);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_ne!(painted.layers[0].2, before.layers[0].2);
    assert!(s.set_layer_alpha_lock(owner.0, true));
    let locked = actual(&s);
    assert!(locked.document.layer(owner).unwrap().alpha_lock);
    assert_eq!(locked.history.0, painted.history.0 + 1);
    assert_eq!(locked.layers[0].2, painted.layers[0].2);
    assert!(!s.set_layer_alpha_lock(owner.0, true));
    assert_eq!(actual(&s), locked);
    assert!(s.undo().is_some());
    assert!(!actual(&s).document.layer(owner).unwrap().alpha_lock);
    assert_eq!(g.errors(), 0);
}
