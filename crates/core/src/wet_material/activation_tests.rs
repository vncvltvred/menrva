//! Actual public activation and native layer read gates. No blank thumbnail
//! surrogate and no fake material descriptor: the positive controls paint
//! through the same real native pen owner as the artist.
use super::*;
use crate::history_size_tests::{gpu, new_canvas};
use menrva_engine::document::Document;
use menrva_gpu::LayerStore;
use std::sync::Arc;

type LayerSnapshot = (LayerId, u64, Vec<u8>, Option<LayerStore>, Vec<Vec<u8>>);

#[derive(Debug, PartialEq)]
struct Snapshot {
    canvas: u64,
    document: Document,
    history: (usize, usize, u64),
    revision: u64,
    rows: Vec<LayerSnapshot>,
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
    assert!(full.rows[0].2.as_chunks::<4>().0.iter().all(|q| *q == [0, 0, 0, 255]));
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
    assert!(row.4.iter().any(|b| b.as_chunks::<4>().0.iter().any(|q| q[..3] != [0, 0, 0])));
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

// Same real native pen path with and without an attempted cross-mode
// activation. No simulated hardware capabilities or injected material.
fn cross_mode_pending_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native pending mode protection requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let ordinary_brush = s.current_brush();
    let ordinary_color = s.color();
    let wet = WetSettings {
        continuous_contact: true,
        stroke_load: 90_000,
        deposit: t::ONE / 3,
        drag: 0,
        leveling: 0,
        pickup: 0,
        ..WetSettings::default()
    };
    let activate = || {
        if palette.is_some() {
            assert!(s.set_bound_wet_material_settings(wet, palette.clone(), curing));
        } else {
            assert!(s.set_wet_material_settings(Some(wet)));
        }
    };
    let pen =
        |x, pressure, time_ms| PenSample { x, y: 43., pressure, tilt: 0.47, orientation: 0.6, roll: 0.1, time_ms };
    let points = [pen(26., 0.22, 100.), pen(32., 0.9, 110.), pen(39., 0.55, 120.), pen(47., 0.83, 130.)];
    let press = || {
        s.stroke_begin(PointerKind::Stylus, vec![points[0]]);
        s.shared.set_frames_take_pen(true);
        s.stroke_add(points[1..3].to_vec());
        s.stroke_predict(vec![PenSample { x: 90., y: 90., pressure: 1., time_ms: 125., ..points[0] }]);
        assert!(s.shared.input_waiting());
    };
    let lift = || {
        s.stroke_end(vec![points[3]]);
        s.shared.set_frames_take_pen(false);
        assert!(!s.shared.input_waiting());
        assert!(s.shared.lock().wet_pending.is_none());
    };
    activate();
    press();
    lift();
    let reference = actual(&s);
    let reference_receipt = s.wet_material_receipt().unwrap();
    let reference_age = s.wet_cohort_receipt();
    assert!(reference_receipt.deposited > 0 && reference_receipt.continuous_dabs > 1);
    assert_eq!(reference_receipt.full_spectral, palette.is_some());
    assert_eq!(reference_age.is_some(), curing.is_some());
    assert!(s.undo().is_some());
    activate();
    let blank = actual(&s);
    assert!(blank.rows[0].3.is_none());
    assert!(blank.rows[0].2.iter().all(|&v| v == 0));
    let before_edits = s.edits();
    let last = s.wet_material_receipt();
    let last_age = s.wet_cohort_receipt();
    press();

    // The exact already admitted owner and its first measured pressure
    // sample are distinct from the real later samples waiting for a frame.
    let pending = {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        assert_eq!(p.settings, wet);
        assert_eq!(p.samples.len(), 1);
        assert!(!p.refused && p.paper.is_none());
        (
            (p.layer, p.canvas, p.version, p.pointer, p.diameter.to_bits(), p.opacity.to_bits()),
            (p.scale.to_bits(), p.rotation.to_bits(), p.turns, p.travel.to_bits(), p.view, p.refused),
            p.input.clone(),
            p.samples.clone(),
            p.preparation.clone(),
            p.binding.clone(),
            st.wet_notice.clone(),
        )
    };
    let pen_bits = |p: &PenSample| {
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
    let queued = || {
        let q = s.shared.queued.lock();
        (
            q.samples.iter().map(pen_bits).collect::<Vec<_>>(),
            q.predicted.as_ref().map(|p| p.iter().map(pen_bits).collect::<Vec<_>>()),
            q.steps.len(),
        )
    };
    let waiting = queued();
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    let relief = OilReliefPreset::Body;
    assert!(!s.set_live_oil_preset(Some(relief)));
    let (why, error) = s.take_live_oil_notice().unwrap();
    assert!(error);
    assert_eq!(
        why,
        crate::tr("Lift the pen or cancel the active Wet Material stroke before enabling Live Oil Relief.")
    );
    // "Off" on an already inactive Live Oil control is a no-op as before.
    assert!(s.set_live_oil_preset(None));
    assert!(s.shared.input_waiting());
    assert_eq!(queued(), waiting);
    {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        assert_eq!(p.settings, wet);
        assert_eq!((p.layer, p.canvas, p.version, p.pointer, p.diameter.to_bits(), p.opacity.to_bits()), pending.0);
        assert_eq!(
            (p.scale.to_bits(), p.rotation.to_bits(), p.turns, p.travel.to_bits(), p.view, p.refused),
            pending.1
        );
        assert_eq!(p.input, pending.2);
        assert_eq!(p.samples, pending.3);
        assert!(p.preparation == pending.4);
        assert_eq!(p.binding, pending.5);
        assert_eq!(st.wet_notice, pending.6);
        assert!(p.paper.is_none());
        assert!(st.live_oil.is_none());
    }
    assert_eq!(s.wet_material_settings(), Some(wet));
    assert_eq!(s.wet_cure_settings(), curing);
    assert_eq!(s.wet_prepared_palette().as_ref().map(|p| p.id()), palette.as_ref().map(|p| p.id()));
    assert_eq!(s.wet_material_receipt(), last);
    assert_eq!(s.wet_cohort_receipt(), last_age);
    assert_eq!(actual(&s), blank);
    assert_eq!(s.edits(), before_edits);
    assert!(s.shared.input_waiting());

    // Same low/high pressure history, prediction excluded, and final lift:
    // exact native visible/raw bytes and both committed receipts match the
    // independently drawn no-interruption reference on the same layer.
    lift();
    let replay = actual(&s);
    assert_eq!(replay.rows[0].2, reference.rows[0].2);
    assert_eq!(replay.rows[0].4, reference.rows[0].4);
    let store = replay.rows[0].3.as_ref().unwrap();
    let old = reference.rows[0].3.as_ref().unwrap();
    assert_eq!((store.kind, &store.material), (old.kind, &old.material));
    assert_eq!(s.wet_material_receipt(), Some(reference_receipt));
    assert_eq!(s.wet_cohort_receipt(), reference_age);
    // The pen guard has lifted. Existing material compatibility still
    // forbids silently replacing this now-retained Wet Material owner.
    assert!(!s.set_live_oil_preset(Some(relief)));
    let (why, error) = s.take_live_oil_notice().unwrap();
    assert!(error && why.contains("another material store"));
    assert_eq!(actual(&s), replay);

    assert!(s.undo().is_some());
    activate();
    let cancel_blank = actual(&s);
    press();
    assert!(!s.set_live_oil_preset(Some(relief)));
    s.stroke_cancel();
    s.shared.set_frames_take_pen(false);
    assert!(s.shared.lock().wet_pending.is_none() && !s.shared.input_waiting());
    assert!(s.set_live_oil_preset(Some(relief)));
    assert_eq!(s.live_oil_preset(), Some(relief));
    assert!(s.wet_material_settings().is_none() && s.wet_prepared_palette().is_none());
    assert_eq!(actual(&s), cancel_blank);

    // A genuinely completed no-contact lift on a compatible blank owner
    // also releases the pen guard without manufacturing Wet Material.
    assert!(s.set_live_oil_preset(None));
    activate();
    let zero_blank = actual(&s);
    s.stroke_begin(PointerKind::Stylus, vec![pen(26., 0., 500.)]);
    assert!(!s.set_live_oil_preset(Some(relief)));
    s.shared.set_frames_take_pen(true);
    assert!(!s.stroke_lift(Vec::new()));
    assert!(s.shared.lift_waits());
    // Do not acquire an intervening state lock: this activation itself
    // orders the completed queued native lift before testing admission.
    assert!(s.set_live_oil_preset(Some(relief)));
    s.shared.set_frames_take_pen(false);
    assert!(!s.shared.lift_waits());
    assert!(s.shared.take_lift_ended().is_some());
    assert!(s.shared.lock().wet_pending.is_none());
    assert_eq!(actual(&s), zero_blank);
    assert_eq!(s.live_oil_preset(), Some(relief));

    // Even a refused Wet Material eraser begin owns a real open pointer
    // until cancellation; it must not turn that pointer into another mode.
    assert!(s.set_live_oil_preset(None));
    activate();
    s.stroke_begin(PointerKind::StylusEraser, vec![pen(26., 0.8, 700.)]);
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.shared.stroke_open.load(std::sync::atomic::Ordering::Acquire));
    assert!(!s.set_live_oil_preset(Some(relief)));
    s.stroke_cancel();
    assert!(s.set_live_oil_preset(Some(relief)));
    assert_eq!(actual(&s), zero_blank);
    assert_eq!(s.current_brush(), ordinary_brush);
    assert_eq!(s.color(), ordinary_color);
    assert_eq!(g.errors(), 0);
}

// Actual public native pen and plugin-step owners, with raw material and
// history snapshots. No synthetic Pending state or fake physical sensor.
fn held_wet_cancel_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native held material cancellation requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let wet = WetSettings {
        continuous_contact: true,
        stroke_load: 90_000,
        deposit: t::ONE / 3,
        drag: 0,
        leveling: 0,
        pickup: 0,
        ..WetSettings::default()
    };
    let activate = || {
        if palette.is_some() {
            assert!(s.set_bound_wet_material_settings(wet, palette.clone(), curing));
        } else {
            assert!(s.set_wet_material_settings(Some(wet)));
        }
    };
    let points = |y, time| {
        let pen =
            |x, pressure, dt| PenSample { x, y, pressure, tilt: 0.47, orientation: 0.6, roll: 0.1, time_ms: time + dt };
        [pen(26., 0.42, 0.), pen(32., 0.9, 10.), pen(39., 0.55, 20.), pen(47., 0.83, 30.)]
    };
    let draw = |p: [PenSample; 4]| {
        s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
        s.stroke_add(p[1..3].to_vec());
        s.stroke_end(vec![p[3]]);
    };
    activate();
    draw(points(21., 100.));
    assert!(s.wet_material_receipt().unwrap().deposited > 0);
    let seed = actual(&s);
    assert_eq!(seed.rows[0].4.len(), 7);
    draw(points(44., 200.));
    let second = actual(&s);
    assert_ne!(seed.rows[0].4, second.rows[0].4);
    assert!(s.undo().is_some());
    activate();
    let before = actual(&s);
    assert_eq!(before.rows[0].4, seed.rows[0].4);
    assert_eq!(before.history.1, 1);
    let receipt = s.wet_material_receipt();
    let age = s.wet_cohort_receipt();
    assert!(receipt.is_some());
    assert_eq!(age.is_some(), curing.is_some());

    for (frames, lift_before) in [(false, false), (true, true)] {
        let step = s.plugin_step();
        let p = points(69., if frames { 400. } else { 300. });
        s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
        s.stroke_add(vec![p[1]]);
        {
            let st = s.shared.lock();
            assert!(st.stroke_waits() && st.wet_pending.is_none() && st.stroke.is_none());
        }
        s.shared.set_frames_take_pen(frames);
        s.stroke_add(vec![p[2]]);
        if frames {
            s.stroke_predict(vec![PenSample { x: 90., y: 90., pressure: 1., ..p[2] }]);
            assert!(s.shared.input_waiting());
        }
        s.stroke_cancel();
        s.shared.set_frames_take_pen(false);
        let cancelled = {
            let st = s.shared.lock();
            (!st.stroke_waits(), st.held_pen.is_empty(), st.wet_pending.is_none())
        };
        assert!(!s.shared.input_waiting());
        assert!(!s.shared.stroke_open.load(std::sync::atomic::Ordering::Acquire));
        // A late lift must not turn the discarded input into a new edit,
        // whether it arrives while the plugin is still holding or after.
        if lift_before {
            s.stroke_end(vec![p[3]]);
        }
        drop(step);
        let revived = s.shared.lock().wet_pending.is_some();
        if !lift_before {
            s.stroke_end(vec![p[3]]);
        }
        // Check the actual native bytes and history first: before the fix,
        // the revived Begin/Add/End could change material and discard redo.
        assert_eq!(actual(&s), before);
        assert_eq!(s.wet_material_receipt(), receipt);
        assert_eq!(s.wet_cohort_receipt(), age);
        assert_eq!(cancelled, (true, true, true));
        assert!(!revived);
        let st = s.shared.lock();
        assert!(!st.stroke_waits() && st.held_pen.is_empty() && st.wet_pending.is_none());
    }
    // The cancelled input did not steal the preexisting redo.
    assert!(s.redo().is_some());
    let restored = actual(&s);
    assert_eq!(restored.rows[0].2, second.rows[0].2);
    assert_eq!(restored.rows[0].4, second.rows[0].4);
    assert_eq!(restored.rows[0].3.as_ref().unwrap().material, second.rows[0].3.as_ref().unwrap().material);
    assert!(s.undo().is_some());
    activate();
    let baseline = actual(&s);

    // Independent direct completed stroke reference. A wholly waiting
    // completed stroke before a cancelled open one must still be replayed
    // once, by the actual plugin release, and own exactly its normal edit.
    let good = points(37., 500.);
    draw(good);
    let reference = actual(&s);
    let reference_receipt = s.wet_material_receipt().unwrap();
    let reference_age = s.wet_cohort_receipt();
    assert!(reference_receipt.deposited > 0);
    assert_ne!(reference.rows[0].4, baseline.rows[0].4);
    assert!(s.undo().is_some());
    activate();
    let replay_before = actual(&s);
    assert_eq!(replay_before.rows[0].4, baseline.rows[0].4);
    let step = s.plugin_step();
    draw(good);
    assert!(!s.shared.lock().stroke_waits());
    assert!(!s.shared.lock().held_pen.is_empty());
    let bad = points(69., 600.);
    s.stroke_begin(PointerKind::Stylus, vec![bad[0]]);
    s.stroke_add(bad[1..3].to_vec());
    s.stroke_cancel();
    assert!(!s.shared.lock().stroke_waits());
    assert!(!s.shared.lock().held_pen.is_empty(), "the prior completed stroke still waits");
    assert_eq!(actual(&s), replay_before);
    drop(step);
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.shared.lock().held_pen.is_empty());
    let replayed = actual(&s);
    assert_eq!(replayed.rows[0].2, reference.rows[0].2);
    assert_eq!(replayed.rows[0].4, reference.rows[0].4);
    assert_eq!(replayed.rows[0].3.as_ref().unwrap().material, reference.rows[0].3.as_ref().unwrap().material);
    assert_eq!(s.wet_material_receipt(), Some(reference_receipt));
    assert_eq!(s.wet_cohort_receipt(), reference_age);
    assert_eq!(replayed.history.0, replay_before.history.0 + 1);
    assert_eq!(replayed.history.1, 0);
    s.stroke_end(vec![bad[3]]);
    assert_eq!(actual(&s), replayed);
    assert_eq!(s.wet_material_receipt(), Some(reference_receipt));
    assert_eq!(s.wet_cohort_receipt(), reference_age);
    assert_eq!(s.wet_material_settings(), Some(wet));
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_cancelled_plugin_held_wet_pen_cannot_replay_into_native_material() {
    held_wet_cancel_fixture(None, None);
}

#[test]
#[ignore = "requires native GPU and exact original CIE reference files"] // i18n: literal
fn actual_cancelled_plugin_held_bound_or_aged_pen_preserves_native_material() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    held_wet_cancel_fixture(Some(palette.clone()), None);
    held_wet_cancel_fixture(Some(palette), Some(CureSettings::default()));
}

fn held_mode_recipe(palette: bool) -> WetSettings {
    WetSettings {
        continuous_contact: true,
        stroke_load: 90_000,
        binder_share: if palette { t::ONE / 2 } else { t::ONE / 3 },
        deposit: t::ONE / 3,
        drag: 0,
        leveling: 0,
        pickup: 0,
        ..WetSettings::default()
    }
}

fn held_mode_points(y: f32, time: f64) -> [PenSample; 4] {
    let pen =
        |x, pressure, dt| PenSample { x, y, pressure, tilt: 0.47, orientation: 0.6, roll: 0.1, time_ms: time + dt };
    [pen(26., 0.42, 0.), pen(32., 0.9, 10.), pen(39., 0.55, 20.), pen(47., 0.83, 30.)]
}

fn held_mode_draw(s: &CanvasSession, p: [PenSample; 4]) {
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(p[1..3].to_vec());
    s.stroke_end(vec![p[3]]);
}

fn held_mode_activate(
    s: &CanvasSession,
    recipe: WetSettings,
    palette: &Option<Arc<crate::spectral_palette::Palette>>,
    curing: Option<CureSettings>,
) -> bool {
    if palette.is_some() {
        s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
    } else {
        s.set_wet_material_settings(Some(recipe))
    }
}

fn held_mode_refuses_exit(s: &CanvasSession) {
    assert!(!s.set_wet_material_settings(None));
    let (why, error) = s.take_wet_material_notice().unwrap();
    assert!(error);
    assert_eq!(
        why,
        crate::tr(
            "Wait for the plugin-held Wet Material input to finish before exiting. Cancel the open stroke if you want to discard it."
        )
    );
    assert!(!s.set_live_oil_preset(Some(OilReliefPreset::Body)));
    let (why, error) = s.take_live_oil_notice().unwrap();
    assert!(error);
    assert_eq!(
        why,
        crate::tr("Wait for the plugin-held Wet Material input to finish before enabling Live Oil Relief.")
    );
    assert!(s.live_oil_preset().is_none());
}

fn held_mode_exit_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native held material mode transition requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let recipe = held_mode_recipe(palette.is_some());
    let activate = || held_mode_activate(&s, recipe, &palette, curing);
    assert!(activate());
    held_mode_draw(&s, held_mode_points(21., 100.));
    let seed = actual(&s);
    assert_eq!(seed.rows[0].4.len(), 7);
    let good = held_mode_points(43., 200.);
    held_mode_draw(&s, good);
    let reference = actual(&s);
    let reference_receipt = s.wet_material_receipt().unwrap();
    let reference_age = s.wet_cohort_receipt();
    assert!(reference_receipt.deposited > 0);
    assert_ne!(reference.rows[0].4, seed.rows[0].4);
    assert!(s.undo().is_some());
    assert!(activate());
    let before = actual(&s);
    let epoch = Arc::clone(&s.shared.lock().wet_epoch);
    assert_eq!(before.history.1, 1);
    let prior_receipt = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();

    // The entire wet stroke has lifted but its plugin-owned queue has
    // not replayed. Both mode exit and substitution must refuse even
    // though the physical-open flag and real wet Pending are now clear.
    let step = s.plugin_step();
    held_mode_draw(&s, good);
    assert!(!s.shared.stroke_open.load(std::sync::atomic::Ordering::Acquire));
    {
        let st = s.shared.lock();
        assert!(!st.stroke_waits() && st.held_wet_material_input() && st.wet_pending.is_none());
    }
    held_mode_refuses_exit(&s);
    assert!(!activate(), "a completed queued material stroke keeps its admitted recipe");
    let (why, error) = s.take_wet_material_notice().unwrap();
    assert!(error);
    assert_eq!(why, crate::tr("Wait for the plugin-held pen input to finish before changing Wet Material."));
    assert!(Arc::ptr_eq(&epoch, &s.shared.lock().wet_epoch));
    assert_eq!(s.wet_material_settings(), Some(recipe));
    assert!(actual(&s) == before, "the refused mode transitions must not change material or redo");
    assert_eq!(s.wet_material_receipt(), prior_receipt);
    assert_eq!(s.wet_cohort_receipt(), prior_age);
    drop(step);
    assert!(!s.shared.lock().held_wet_material_input());
    let completed = actual(&s);
    assert_eq!(completed.rows[0].2, reference.rows[0].2);
    assert_eq!(completed.rows[0].4, reference.rows[0].4);
    assert_eq!(completed.rows[0].3.as_ref().unwrap().material, reference.rows[0].3.as_ref().unwrap().material);
    assert_eq!(s.wet_material_receipt(), Some(reference_receipt));
    assert_eq!(s.wet_cohort_receipt(), reference_age);
    assert_eq!(completed.history.0, before.history.0 + 1);
    assert_eq!(completed.history.1, 0);

    assert!(s.set_wet_material_settings(None));
    assert_eq!(actual(&s), completed);
    assert!(activate());
    assert!(!Arc::ptr_eq(&epoch, &s.shared.lock().wet_epoch), "same recipe reactivation gets a new exact owner");
    let before_open = actual(&s);
    let next = held_mode_points(69., 300.);
    let step = s.plugin_step();
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.stroke_add(next[1..3].to_vec());
    held_mode_refuses_exit(&s);
    drop(step);
    {
        let st = s.shared.lock();
        assert!(st.held_pen.is_empty() && st.wet_pending.is_some() && st.held_wet_material_input());
    }
    // The actual replay is now open without waiting queue entries. It
    // still belongs to the original physical material gesture.
    held_mode_refuses_exit(&s);
    s.stroke_cancel();
    assert!(!s.shared.lock().held_wet_material_input());
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.set_wet_material_settings(None));
    s.stroke_end(vec![next[3]]);
    assert_eq!(actual(&s), before_open);
    assert_eq!(s.wet_material_receipt(), Some(reference_receipt));
    assert_eq!(s.wet_cohort_receipt(), reference_age);

    // A wholly waiting open input can be cancelled before the plugin
    // releases; Off is then allowed if there is no earlier wet input.
    assert!(activate());
    let step = s.plugin_step();
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.stroke_add(vec![next[1]]);
    held_mode_refuses_exit(&s);
    s.stroke_cancel();
    assert!(!s.shared.lock().held_wet_material_input());
    assert!(s.set_wet_material_settings(None));
    drop(step);
    s.stroke_end(vec![next[3]]);
    assert_eq!(actual(&s), before_open);

    // The previous direct, non-held explicit Off semantics stay intact:
    // intentionally exiting this actual uncommitted material stroke
    // cancels it. It cannot turn the late lift into ordinary paint.
    assert!(activate());
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    assert!(s.shared.lock().wet_pending.is_some());
    assert!(!s.shared.lock().held_wet_material_input());
    assert!(s.set_wet_material_settings(None));
    s.stroke_end(vec![next[3]]);
    assert_eq!(actual(&s), before_open);

    // A genuinely fresh ordinary pen after explicit Off remains legal
    // and its actual undoable edit dries a retained material store.
    held_mode_draw(&s, held_mode_points(73., 400.));
    let dry = actual(&s);
    assert_ne!(dry.rows[0].2, completed.rows[0].2);
    assert!(dry.rows[0].3.as_ref().is_none_or(|st| !menrva_gpu::is_material_kind(st.kind)));
    assert!(s.undo().is_some());
    let restored = actual(&s);
    assert_eq!(restored.rows[0].2, completed.rows[0].2);
    assert_eq!(restored.rows[0].4, completed.rows[0].4);
    assert_eq!(restored.rows[0].3.as_ref().unwrap().material, completed.rows[0].3.as_ref().unwrap().material);
    assert_eq!(g.errors(), 0);
}

fn held_mode_structural_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native waiting material owner invalidation requires GPU"); // i18n: literal
    let recipe = held_mode_recipe(palette.is_some());
    for completed in [false, true] {
        let s = new_canvas(&g, 96, 96);
        s.set_brush_size(0.19);
        s.set_brush_opacity(0.84);
        let spare = s.shared.lock().doc.current();
        let owner = LayerId(s.add_layer());
        assert_ne!(spare, owner);
        assert!(held_mode_activate(&s, recipe, &palette, curing));
        held_mode_draw(&s, held_mode_points(21., 100.));
        let original = actual(&s);
        let row = original.rows.iter().find(|r| r.0 == owner).unwrap();
        assert_eq!(row.4.len(), 7);
        let epoch = Arc::clone(&s.shared.lock().wet_epoch);
        let receipt = s.wet_material_receipt();
        let age = s.wet_cohort_receipt();

        let step = s.plugin_step();
        let p = held_mode_points(69., 200.);
        s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
        s.stroke_add(vec![p[1]]);
        if completed {
            s.stroke_end(vec![p[3]]);
        }
        assert!(s.shared.lock().held_wet_material_input());
        // Explicit structural removal is allowed. It retires the active
        // wet owner; no attempt is made to resurrect the recipe on replay.
        assert!(s.delete_layer(owner.0));
        assert!(s.wet_material_settings().is_none());
        let deleted = actual(&s);
        assert_eq!(deleted.rows.len(), 1);
        assert_eq!(deleted.rows[0].0, spare);
        assert!(deleted.rows[0].2.iter().all(|&v| v == 0) && deleted.rows[0].3.is_none());
        drop(step);
        let (why, error) = s.take_wet_material_notice().unwrap();
        assert!(error);
        assert_eq!(
            why,
            crate::tr(
                "The waiting Wet Material stroke lost its original material owner; no ordinary stroke was substituted."
            )
        );
        assert!(s.shared.lock().wet_pending.is_none());
        if !completed {
            assert!(s.shared.lock().held_wet_material_input(), "refusal holds until physical lift");
            s.stroke_add(vec![p[2]]);
            s.stroke_predict(vec![p[3]]);
            s.stroke_end(vec![p[3]]);
        }
        assert!(!s.shared.lock().held_wet_material_input());
        assert!(actual(&s) == deleted, "stale held material must never paint the selected ordinary layer");
        assert_eq!(s.wet_material_receipt(), receipt);
        assert_eq!(s.wet_cohort_receipt(), age);

        // Fresh dry gesture still works after the stale physical gesture
        // has lifted. Undo it, then undo the explicit structural edit.
        held_mode_draw(&s, held_mode_points(73., 300.));
        let dry = actual(&s);
        assert!(dry.rows[0].2.iter().any(|&v| v != 0) && dry.rows[0].3.is_none());
        assert!(s.undo().is_some());
        assert!(s.undo().is_some());
        let returned = actual(&s);
        let got = returned.rows.iter().find(|r| r.0 == owner).unwrap();
        assert_eq!(got.2, row.2);
        assert_eq!(got.4, row.4);
        assert_eq!(got.3.as_ref().unwrap().material, row.3.as_ref().unwrap().material);
        assert!(s.wet_material_settings().is_none());
        assert!(s.select_layer(owner.0));
        assert!(held_mode_activate(&s, recipe, &palette, curing));
        assert!(!Arc::ptr_eq(&epoch, &s.shared.lock().wet_epoch));
        assert_eq!(g.errors(), 0);
    }
}

#[test]
fn actual_held_wet_mode_exit_preserves_completed_input_and_exact_target() {
    held_mode_exit_fixture(None, None);
    held_mode_structural_fixture(None, None);
}

#[test]
fn actual_held_material_mode_never_retargets_wet_or_substitutes_for_dry() {
    let g = gpu().expect("native held material retargeting requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let a = s.shared.lock().doc.current();
    let b = LayerId(s.add_layer());
    assert!(s.select_layer(a.0));
    let recipe = held_mode_recipe(false);
    let p = held_mode_points(43., 100.);
    // A genuinely ordinary completed held stroke cannot become wet.
    let step = s.plugin_step();
    held_mode_draw(&s, p);
    assert!(!s.shared.lock().held_wet_material_input());
    assert!(!s.set_wet_material_settings(Some(recipe)));
    drop(step);
    let ordinary = actual(&s);
    let row = ordinary.rows.iter().find(|r| r.0 == a).unwrap();
    assert!(row.2.iter().any(|&v| v != 0) && row.3.is_none());
    assert!(s.wet_material_settings().is_none());
    assert!(s.undo().is_some());
    assert!(s.set_wet_material_settings(Some(recipe)));
    let epoch = Arc::clone(&s.shared.lock().wet_epoch);

    // On a blank legacy owner there is no retained material descriptor
    // yet. Selecting an unrelated blank row used to let replay deposit
    // there, using the same active settings. The exact target is still A.
    let step = s.plugin_step();
    held_mode_draw(&s, p);
    assert!(s.select_layer(b.0));
    assert_eq!(s.wet_material_settings(), Some(recipe));
    let moved = actual(&s);
    drop(step);
    assert!(actual(&s) == moved, "same activation on another layer must not gain material");
    assert!(s.wet_material_receipt().is_none());
    let (why, error) = s.take_wet_material_notice().unwrap();
    assert!(error);
    assert_eq!(
        why,
        crate::tr(
            "The waiting Wet Material stroke lost its original material owner; no ordinary stroke was substituted."
        )
    );
    // The same admitted target with unchanged epoch is still usable.
    assert!(s.select_layer(a.0));
    let step = s.plugin_step();
    held_mode_draw(&s, p);
    assert!(s.select_layer(b.0));
    assert!(s.select_layer(a.0));
    assert!(Arc::ptr_eq(&epoch, &s.shared.lock().wet_epoch));
    drop(step);
    let kept = actual(&s);
    assert_eq!(kept.rows.iter().find(|r| r.0 == a).unwrap().4.len(), 7);
    let untouched = kept.rows.iter().find(|r| r.0 == b).unwrap();
    assert!(untouched.2.iter().all(|&v| v == 0) && untouched.3.is_none());
    assert!(s.wet_material_receipt().unwrap().deposited > 0);
    assert_eq!(g.errors(), 0);
}

#[test]
#[ignore = "requires native GPU and exact original CIE reference files"] // i18n: literal
fn actual_held_bound_or_aged_mode_exit_preserves_completed_input_and_exact_target() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    for cure in [None, Some(CureSettings::default())] {
        held_mode_exit_fixture(Some(palette.clone()), cure);
        held_mode_structural_fixture(Some(palette.clone()), cure);
    }
}

#[test]
fn actual_live_oil_activation_cannot_cancel_wet_pen_or_queued_pressure() {
    cross_mode_pending_fixture(None, None);
}

#[test]
#[ignore = "requires native GPU and exact original CIE reference files"] // i18n: literal
fn actual_live_oil_activation_cannot_cancel_bound_or_aged_wet_pen() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    cross_mode_pending_fixture(Some(palette.clone()), None);
    cross_mode_pending_fixture(Some(palette), Some(CureSettings::default()));
}
