//! Actual public activation and native layer read gates. No blank thumbnail
//! surrogate and no fake material descriptor: the positive controls paint
//! through the same real native pen owner as the artist.
use super::*;
use crate::history_size_tests::{gpu, new_canvas};
use menrva_engine::document::Document;
use menrva_gpu::LayerStore;
use std::sync::Arc;

#[derive(Debug, PartialEq)]
struct Snapshot {
    canvas: u64,
    document: Document,
    history: (usize, usize, u64),
    revision: u64,
    rows: Vec<(LayerId, u64, Vec<u8>, Option<LayerStore>, Vec<Vec<u8>>)>,
}
fn actual(s: &CanvasSession) -> Snapshot {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    st.flush();
    let c = st.canvas.as_ref().unwrap();
    let g = st.gpu.as_ref().unwrap();
    Snapshot {
        canvas: c.id(),
        document: st.doc.clone(),
        history: c.history_at(),
        revision: st.revision,
        rows: st
            .doc
            .pixel_layer_ids()
            .map(|id| {
                let store = c.store(id).cloned();
                let raw = store
                    .as_ref()
                    .map(|s| s.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect())
                    .unwrap_or_default();
                (id, c.layer_version(id), c.read_layer(g, id).unwrap(), store, raw)
            })
            .collect(),
    }
}
fn fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("actual native activation requires GPU");
    let settings = WetSettings { continuous_contact: true, drag: 0, leveling: 0, ..WetSettings::default() };
    let activate = |s: &CanvasSession| {
        if let Some(p) = &palette {
            s.set_bound_wet_material_settings(settings, Some(p.clone()), curing)
        } else {
            s.set_wet_material_settings(Some(settings))
        }
    };
    let refused = |s: &CanvasSession, expected: &str| {
        assert!(!activate(s));
        let (why, error) = s.take_wet_material_notice().expect("activation must disclose refusal");
        assert!(error && why.contains(expected), "{why}");
    };
    let s = new_canvas(&g, 64, 64);
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.8);
    let p = PenSample { x: 18., y: 22., pressure: 0.85, tilt: 0., orientation: 0., roll: 0., time_ms: 100. };
    // An unrelated ordinary pen cannot be closed or converted by this button.
    s.stroke_begin(PointerKind::Stylus, vec![p]);
    assert!(s.shared.lock().stroke.is_some());
    refused(&s, "Lift the pen");
    assert!(s.shared.lock().stroke.is_some());
    assert!(s.wet_material_settings().is_none());
    s.stroke_end(vec![PenSample { x: 24., time_ms: 110., ..p }]);
    let layer = s.shared.lock().doc.current();
    // Black paint has zero RGB but nonzero alpha. A just-queued ordinary fill
    // must be laid before checking the current actual bytes.
    s.set_color(0., 0., 0.);
    assert!(s.fill_layer(layer.0));
    refused(&s, "genuinely blank ordinary layer");
    let full = actual(&s);
    assert_eq!(full.rows.len(), 1);
    assert!(full.rows[0].2.chunks_exact(4).all(|q| q == [0, 0, 0, 255]));
    assert!(full.rows[0].3.is_none());
    assert!(!s.wet_material_settings().is_some());
    assert!(s.wet_material_receipt().is_none());
    refused(&s, "genuinely blank ordinary layer");
    assert_eq!(actual(&s), full);

    // Never settle an unrelated unfinished layer edit to report refusal.
    assert!(s.set_layer_opacity(layer.0, 0.4, false));
    assert!(s.shared.lock().pending_doc.is_some());
    refused(&s, "Finish the current layer settings");
    assert!(s.shared.lock().pending_doc.is_some());
    assert!(s.set_layer_opacity(layer.0, 0., true));
    // Now the ordinary paint is completely invisible in the composite, yet
    // its stored pixels remain. A previous live-relief choice also remains.
    let relief = OilReliefPreset::Body;
    assert!(s.set_live_oil_preset(Some(relief)));
    let hidden = actual(&s);
    assert_eq!(hidden.document.layer(layer).unwrap().opacity, 0.);
    assert_eq!(hidden.rows[0].2, full.rows[0].2);
    let brush = s.current_brush();
    let colour = s.color();
    refused(&s, "genuinely blank ordinary layer");
    assert_eq!(actual(&s), hidden);
    assert_eq!(s.live_oil_preset(), Some(relief));
    assert!(s.wet_material_settings().is_none());
    assert!(s.wet_prepared_palette().is_none());
    assert!(s.wet_cohort_receipt().is_none());
    assert_eq!(s.current_brush(), brush);
    assert_eq!(s.color(), colour);

    // A genuine new blank row is eligible even beside ordinary occupied
    // paint. Activation alone owns no material, pixels, or undo step.
    let blank_layer = LayerId(s.add_layer());
    assert_ne!(blank_layer, layer);
    assert_ne!(blank_layer.0, 0);
    let blank = actual(&s);
    let row = blank.rows.iter().find(|r| r.0 == blank_layer).unwrap();
    assert!(row.2.iter().all(|&v| v == 0) && row.3.is_none());
    assert!(activate(&s));
    let (_, error) = s.take_wet_material_notice().unwrap();
    assert!(!error);
    assert_eq!(s.wet_material_settings(), Some(settings));
    assert!(s.live_oil_preset().is_none());
    assert_eq!(actual(&s), blank);
    s.stroke_begin(PointerKind::Stylus, vec![PenSample { time_ms: 200., ..p }]);
    s.stroke_add(vec![PenSample { x: 25., time_ms: 210., ..p }]);
    s.stroke_end(vec![PenSample { x: 32., time_ms: 220., ..p }]);
    assert!(s.wet_material_receipt().expect("actual native stroke").deposited > 0);
    let material = actual(&s);
    let row = material.rows.iter().find(|r| r.0 == blank_layer).unwrap();
    let store = row.3.as_ref().unwrap();
    assert_eq!(row.4.len(), 7);
    assert!(row.4.iter().any(|b| b.chunks_exact(4).any(|q| q[..3] != [0, 0, 0])));
    let ordinary = material.rows.iter().find(|r| r.0 == layer).unwrap();
    assert_eq!(ordinary.2, hidden.rows[0].2);
    assert!(ordinary.3.is_none());
    if let Some(palette) = &palette {
        assert_eq!(store.kind, menrva_gpu::STORE_OIL_BOUND);
        let b = store.material.as_ref().unwrap();
        assert_eq!(b.palette().bytes(), Some(palette.wire()));
        assert_eq!(b.cohorts().is_some(), curing.is_some());
    } else {
        assert_eq!(store.kind, menrva_gpu::STORE_OIL_MATERIAL);
        assert!(store.material.is_none());
    }
    assert!(s.set_wet_material_settings(None));
    assert!(activate(&s), "compatible existing exact owner can continue");
    assert_eq!(actual(&s), material);
    drop(s);

    // The ordinary transform can keep paint completely outside the canvas.
    // Such a layer is not genuinely blank, despite its whole visible RGBA
    // being zero. Preserve the persisted native off-canvas payload exactly.
    let x = new_canvas(&g, 64, 64);
    let id = x.shared.lock().doc.current();
    {
        let mut st = x.shared.lock();
        st.canvas.as_mut().unwrap().put_layer_region(id, 18, 18, 8, 8, [220, 60, 10, 255].repeat(64));
    }
    let initial = actual(&x);
    assert!(initial.rows[0].2.iter().any(|&v| v != 0));
    x.set_keep_off_canvas_paint(true);
    x.transform_begin().unwrap();
    x.transform_grab(crate::transform::TransformHandle::Move, 22., 22.);
    x.transform_drag(-9978., 22.).unwrap();
    x.transform_release().unwrap();
    x.transform_end(true);
    let off = actual(&x);
    assert!(off.rows[0].2.iter().all(|&v| v == 0) && off.rows[0].3.is_none());
    let data = off.document.layer(id).unwrap().outside.as_ref().expect("actual retained ordinary tiles");
    let kept = data.encode().unwrap();
    assert!(kept.len() > 4);
    refused(&x, "retains off-canvas paint");
    assert_eq!(actual(&x), off);
    assert!(x.wet_material_settings().is_none());
    assert_eq!(x.shared.lock().doc.layer(id).unwrap().outside.as_ref().unwrap().encode().unwrap(), kept);
    assert!(x.undo().is_some());
    let restored = actual(&x);
    assert_eq!(restored.rows[0].2, initial.rows[0].2);
    assert!(restored.document.layer(id).unwrap().outside.is_none());
    assert_eq!(g.errors(), 0);
}
#[test]
fn actual_legacy_wet_activation_refuses_ordinary_occupied_and_off_canvas_paint() {
    fixture(None, None);
}
#[test]
#[ignore = "requires native GPU and original CIE fixture"]
fn actual_bound_and_aged_wet_activation_refuse_ordinary_occupied_and_off_canvas_paint() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    fixture(Some(palette.clone()), None);
    fixture(Some(palette), Some(CureSettings::default()));
}
