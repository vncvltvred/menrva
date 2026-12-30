//! Actual native material input and the version 2 plugin wait/admission
//! owner, including the same read route used by the host outside its step.
use super::*;
use crate::history_size_tests::{gpu, new_canvas};
use crate::plugin_commands::OwnedPluginStep;
use menrva_engine::document::Document;
use menrva_gpu::LayerStore;
use std::cell::Cell as Counter;
use std::sync::{Arc, atomic::Ordering, mpsc};
use std::time::Duration;

#[derive(Debug, PartialEq)]
struct Actual {
    canvas: u64,
    document: Document,
    history: (usize, usize, u64),
    version: u64,
    revision: u64,
    visible: Vec<u8>,
    store: Option<LayerStore>,
    raw: Vec<Vec<u8>>,
}
fn actual(s: &CanvasSession) -> Actual {
    let mut st = s.shared.lock();
    st.flush();
    let layer = st.doc.current();
    let (c, g) = (st.canvas.as_ref().unwrap(), st.gpu.as_ref().unwrap());
    let store = c.store(layer).cloned();
    let raw =
        store.as_ref().map(|r| r.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect()).unwrap_or_default();
    Actual {
        canvas: c.id(),
        document: st.doc.clone(),
        history: c.history_at(),
        version: c.layer_version(layer),
        revision: st.revision,
        visible: c.read_layer(g, layer).unwrap(),
        store,
        raw,
    }
}
fn same_material(a: &Actual, b: &Actual) {
    assert_eq!(a.visible, b.visible);
    assert_eq!(a.raw, b.raw);
    let (a, b) = (a.store.as_ref().unwrap(), b.store.as_ref().unwrap());
    assert_eq!((a.kind, &a.material), (b.kind, &b.material));
}

#[derive(PartialEq)]
struct PendingProof {
    settings: WetSettings,
    layer: LayerId,
    canvas: u64,
    version: u64,
    preparation: Option<Preparation>,
    binding: Option<MaterialBinding>,
    pointer: Pointer,
    scalars: [u32; 6],
    turns: u8,
    input: InputSettings,
    pressing: crate::pressure::Pressing,
    samples: Vec<Sample>,
    refused: bool,
    view: Option<menrva_engine::view::View>,
}
fn pending(s: &CanvasSession) -> PendingProof {
    let st = s.shared.lock();
    let p = st.wet_pending.as_ref().expect("actual unsettled material input"); // i18n: literal
    assert!(p.paper.is_none());
    PendingProof {
        settings: p.settings,
        layer: p.layer,
        canvas: p.canvas,
        version: p.version,
        preparation: p.preparation.clone(),
        binding: p.binding.clone(),
        pointer: p.pointer,
        scalars: [p.diameter, p.opacity, p.scale, p.rotation, p.canvas_per_point, p.travel].map(f32::to_bits),
        turns: p.turns,
        input: p.input.clone(),
        pressing: p.pressing,
        samples: p.samples.clone(),
        refused: p.refused,
        view: p.view,
    }
}
type QueueSnapshot = (Vec<[u64; 7]>, Option<Vec<[u64; 7]>>, usize);
fn queue(s: &CanvasSession) -> QueueSnapshot {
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

/// Real plugin worker paths, never a direct testing call to finish_stroke.
fn attempt_step(s: &Arc<CanvasSession>, most: Duration, stopping: bool) -> bool {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let (step, _) = OwnedPluginStep::begin_after_pen(Arc::clone(s), most, || stopping);
                step.is_some()
            })
            .join()
            .unwrap()
    })
}
fn attempt_read(s: &CanvasSession, layer: LayerId, most: Duration, stopping: bool) -> Option<Vec<u8>> {
    std::thread::scope(|scope| {
        scope
            .spawn(|| s.read_plugin_layer_after_pen(layer, IRect::from_size(96, 96), most, || stopping).0)
            .join()
            .unwrap()
    })
}

fn fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native plugin wait material fixture requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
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
    let layer = s.shared.lock().doc.current();
    draw(&s, points(21., 100.));
    let seed = actual(&s);
    assert_eq!(seed.raw.len(), 7);
    let p = points(43., 200.);
    draw(&s, p);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0 && receipt.continuous_dabs > 1);
    assert_ne!(reference.raw, seed.raw);
    assert!(s.undo().is_some());
    activate();
    let before = actual(&s);
    assert_eq!(before.history.1, 1);
    let prior_receipt = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();

    // Actual frame-queued real pressure/prediction and an unsettled
    // material Pending, but no ordinary StrokeBuilder.
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(p[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 90., y: 90., pressure: 1., ..p[2] }]);
    assert!(s.shared.input_waiting());
    assert!(s.shared.lock().stroke.is_none());
    let pending_before = pending(&s);
    assert_eq!(pending_before.samples.len(), 1);
    let queue_before = queue(&s);
    assert_eq!(queue_before.0.len(), 2);
    assert!(queue_before.1.is_some());

    // Exact idle-admission discriminator: before the fix the ordinary
    // stroke-none condition short-circuited even this stop callback.
    let calls = Counter::new(0);
    let (st, _) = s.lock_after_pen(Duration::ZERO, || {
        calls.set(calls.get() + 1);
        false
    });
    assert!(st.wet_pending.is_some());
    drop(st);
    assert_eq!(calls.get(), 1);
    for (most, stopping) in [(Duration::ZERO, false), (Duration::from_secs(5), true)] {
        assert!(!attempt_step(&s, most, stopping));
        assert!(attempt_read(&s, layer, most, stopping).is_none());
        assert!(pending(&s) == pending_before);
        assert_eq!(queue(&s), queue_before);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.shared.lock().plugin_stepping, 0);
        assert!(actual(&s) == before, "no plugin admission may cancel, commit or alter the waiting material");
        assert_eq!(s.wet_material_receipt(), prior_receipt);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
    }

    // An actual native queued lift is ordered by Shared::lock before
    // admission. A zero-timeout plugin now succeeds, but its operation
    // is a distinct step AFTER the full material input, not in its place.
    assert!(!s.stroke_lift(vec![p[3]]));
    assert!(s.shared.lift_waits());
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let (step, _) = OwnedPluginStep::begin_after_pen(Arc::clone(&s), Duration::ZERO, || false);
                let step = step.expect("actual queued lift must permit plugin step"); // i18n: literal
                assert!(s.rename_layer(layer.0, "Plugin after material".into()));
                drop(step);
            })
            .join()
            .unwrap();
    });
    s.shared.set_frames_take_pen(false);
    assert!(!s.shared.lift_waits() && !s.shared.input_waiting());
    assert!(s.shared.take_lift_ended().is_some());
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(!s.shared.stroke_open.load(Ordering::Acquire));
    let completed = actual(&s);
    same_material(&completed, &reference);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    assert_eq!(completed.history.0, before.history.0 + 2);
    assert_eq!(completed.history.1, 0);
    assert_eq!(completed.document.layer(layer).unwrap().name, "Plugin after material");
    assert_eq!(attempt_read(&s, layer, Duration::ZERO, false), Some(completed.visible.clone()));
    assert!(s.undo().is_some()); // only the plugin rename
    let paint_only = actual(&s);
    same_material(&paint_only, &reference);
    assert_eq!(paint_only.document.layer(layer).unwrap().name, reference.document.layer(layer).unwrap().name);
    assert!(s.undo().is_some());
    same_material(&actual(&s), &seed);
    activate();

    // A truly concurrent native plugin read must remain pending until a
    // real pen lift. Synchronize with its stop/wait check rather than using
    // wall-clock timing assertions or simulated callbacks.
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(p[1..3].to_vec());
    std::thread::scope(|scope| {
        let (entered, seen) = mpsc::channel();
        let reader = Arc::clone(&s);
        let reading = scope.spawn(move || {
            let notified = Counter::new(false);
            reader
                .read_plugin_layer_after_pen(layer, IRect::from_size(96, 96), Duration::from_secs(5), || {
                    if !notified.replace(true) {
                        entered.send(()).unwrap();
                    }
                    false
                })
                .0
        });
        seen.recv_timeout(Duration::from_secs(5)).expect("native read must first observe the open material pen"); // i18n: literal
        assert!(!reading.is_finished());
        assert!(s.shared.lock().wet_pending.is_some());
        s.stroke_end(vec![p[3]]);
        assert_eq!(reading.join().unwrap(), Some(reference.visible.clone()));
    });
    let read_completed = actual(&s);
    same_material(&read_completed, &reference);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    // A refused Wet eraser begin is still a physically open gesture,
    // even with no actual Pending and no ordinary builder. Do not start
    // a plugin owner in that interval. Its actual cancellation admits it.
    s.stroke_begin(PointerKind::StylusEraser, vec![p[0]]);
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.shared.stroke_open.load(Ordering::Acquire));
    assert!(!attempt_step(&s, Duration::ZERO, false));
    assert!(attempt_read(&s, layer, Duration::ZERO, false).is_none());
    assert_eq!(actual(&s), read_completed);
    s.stroke_cancel();
    assert!(attempt_step(&s, Duration::ZERO, false));
    assert_eq!(actual(&s), read_completed);

    // A wholly lifted but still plugin-held wet queue is also unresolved.
    // Another plugin's max wait must not cut through that ownership.
    let step = s.plugin_step();
    draw(&s, points(68., 300.));
    assert!(!s.shared.stroke_open.load(Ordering::Acquire));
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.shared.lock().held_wet_material_input());
    assert!(!attempt_step(&s, Duration::ZERO, false));
    assert!(attempt_read(&s, layer, Duration::ZERO, true).is_none());
    assert_eq!(actual(&s), read_completed);
    drop(step);
    let replayed = actual(&s);
    assert_ne!(replayed.raw, read_completed.raw);
    assert_eq!(replayed.history.0, read_completed.history.0 + 1);
    assert!(!s.shared.lock().held_wet_material_input());
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_plugin_wait_does_not_cancel_wet_input_for_write_or_read() {
    fixture(None, None);
}
#[test]
#[ignore = "requires native GPU and exact original CIE reference files"] // i18n: literal
fn actual_plugin_wait_preserves_bound_and_chronological_input_for_write_or_read() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    fixture(Some(palette.clone()), None);
    fixture(Some(palette), Some(CureSettings::default()));
}

fn explicit_material_edit_wait_fixture(
    palette: Option<Arc<crate::spectral_palette::Palette>>,
    curing: Option<CureSettings>,
) {
    use crate::oil_curing::Environment;

    let g = gpu().expect("native material setting/time input admission requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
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
        assert!(if palette.is_some() {
            s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
        } else {
            s.set_wet_material_settings(Some(recipe))
        })
    };
    let command = || {
        if curing.is_some() {
            s.advance_bound_wet_material(Environment::default(), 8)
        } else {
            s.apply_wet_setting_target(32768)
        }
    };
    let refused = |waiting: bool| {
        let why = s.wet_material_edit_input_refusal().expect("actual unsettled input reason"); // i18n: literal
        assert!(why.contains(if waiting { "plugin edit" } else { "Lift the pen" })); // i18n: literal
        assert!(!command());
        assert_eq!(s.take_wet_material_notice(), Some((why.to_owned(), true)));
    };

    activate();
    draw(&s, points(21., 100.));
    let seed = actual(&s);
    let p = points(43., 500.);
    draw(&s, p);
    let painted = actual(&s);
    let painted_receipt = s.wet_material_receipt();
    let painted_age = s.wet_cohort_receipt();
    assert!(painted_receipt.is_some_and(|r| r.deposited > 0));
    assert!(s.wet_material_edit_input_refusal().is_none());
    assert!(command());
    let edited = actual(&s);
    let edited_receipt = s.wet_material_receipt();
    let edited_age = s.wet_cohort_receipt();
    assert_eq!(edited.history.0, painted.history.0 + 1);
    if curing.is_some() {
        assert_eq!(s.bound_wet_material_info().unwrap().clock, 8);
        assert!(edited_age.as_ref().unwrap().advance.as_ref().is_some_and(|r| r.ticks == 8));
    } else {
        assert!(edited_receipt.unwrap().fixed > 0);
        assert_ne!(edited.raw, painted.raw);
    }
    assert!(s.undo().is_some());
    same_material(&actual(&s), &painted);
    assert!(s.undo().is_some());
    same_material(&actual(&s), &seed);
    activate();

    // A real open Wet stroke with queued additions and prediction cannot
    // be finished or reordered by either explicit material edit.
    let before = actual(&s);
    assert_eq!(before.history.1, 2);
    let prior_r = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(p[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 91., y: 91., pressure: 1., ..p[2] }]);
    let captured = pending(&s);
    let waiting = queue(&s);
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    refused(false);
    assert!(!s.apply_wet_setting_target(32768));
    assert!(!s.advance_bound_wet_material(Environment::default(), 8));
    assert!(pending(&s) == captured);
    assert_eq!(queue(&s), waiting);
    assert!(actual(&s) == before);
    assert_eq!(s.wet_material_receipt(), prior_r);
    assert_eq!(s.wet_cohort_receipt(), prior_age);

    // A *completed* real frame-queued lift is different. Shared::lock
    // orders it before command admission; this same command may now
    // consume the settled stock as the next independent history step.
    assert!(!s.stroke_lift(vec![p[3]]));
    assert!(s.shared.lift_waits());
    assert!(command());
    s.shared.set_frames_take_pen(false);
    assert!(!s.shared.lift_waits() && !s.shared.input_waiting());
    let _ = s.shared.take_lift_ended();
    let combined = actual(&s);
    same_material(&combined, &edited);
    assert_eq!(combined.history.0, before.history.0 + 2);
    assert_eq!(combined.history.1, 0);
    assert_eq!(s.wet_material_receipt(), edited_receipt);
    assert_eq!(s.wet_cohort_receipt(), edited_age);
    assert!(s.undo().is_some());
    same_material(&actual(&s), &painted);
    assert!(s.undo().is_some());
    same_material(&actual(&s), &seed);
    activate();

    // The plugin mark is not the correct permission boundary. Refuse
    // before any settlement or solver even on an otherwise idle plugin
    // step, and after the full held pen physically lifts but has not run.
    let before = actual(&s);
    let prior_r = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    let step = s.plugin_step();
    refused(true);
    assert!(actual(&s) == before);
    draw(&s, p);
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(!s.shared.stroke_open.load(Ordering::Acquire));
    assert!(s.shared.lock().held_wet_material_input());
    refused(true);
    assert!(!s.apply_wet_setting_target(32768));
    assert!(!s.advance_bound_wet_material(Environment::default(), 8));
    assert!(s.shared.lock().held_wet_material_input());
    assert!(actual(&s) == before);
    assert_eq!(s.wet_material_receipt(), prior_r);
    assert_eq!(s.wet_cohort_receipt(), prior_age);
    drop(step);
    let replayed = actual(&s);
    same_material(&replayed, &painted);
    assert_eq!(replayed.history.0, before.history.0 + 1);
    assert_eq!(s.wet_material_receipt(), painted_receipt);
    assert_eq!(s.wet_cohort_receipt(), painted_age);
    assert!(s.wet_material_edit_input_refusal().is_none());
    assert!(command());
    let replay_edit = actual(&s);
    same_material(&replay_edit, &edited);
    assert_eq!(replay_edit.history.0, before.history.0 + 2);
    assert_eq!(s.wet_material_receipt(), edited_receipt);
    assert_eq!(s.wet_cohort_receipt(), edited_age);

    // A refused actual eraser begin is still physically open although
    // there is no admitted material builder. Explicit cancellation ends it.
    s.stroke_begin(PointerKind::StylusEraser, vec![p[0]]);
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.shared.stroke_open.load(Ordering::Acquire));
    refused(false);
    assert!(actual(&s) == replay_edit);
    s.stroke_cancel();
    assert!(s.wet_material_edit_input_refusal().is_none());
    assert!(actual(&s) == replay_edit);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_absolute_material_setting_waits_for_legacy_pen_and_plugin_owner() {
    explicit_material_edit_wait_fixture(None, None);
}

#[test]
#[ignore = "requires native GPU and original local CIE source files"] // i18n: literal
fn actual_bound_setting_and_model_time_wait_for_real_pen_and_plugin_owner() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    explicit_material_edit_wait_fixture(Some(palette.clone()), None);
    explicit_material_edit_wait_fixture(Some(palette), Some(CureSettings::default()));
}

#[test]
fn actual_ineligible_material_edit_does_not_finish_unrelated_ordinary_pen() {
    use crate::oil_curing::Environment;

    let g = gpu().expect("native ordinary pen and material edit refusal requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    crate::tests::no_streamline(&s);
    s.set_brush_size(0.19);
    s.set_color(0.8, 0.1, 0.2);
    let blank = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    // Previously the sample-setting command closed this actual ordinary
    // stroke and then returned false because there was no material owner.
    let why = s.wet_material_edit_input_refusal().unwrap();
    assert!(why.contains("Lift the pen")); // i18n: literal
    assert!(!s.apply_wet_setting_target(32768));
    assert_eq!(s.take_wet_material_notice(), Some((why.to_owned(), true)));
    assert!(!s.advance_bound_wet_material(Environment::default(), 8));
    assert_eq!(s.take_wet_material_notice(), Some((why.to_owned(), true)));
    {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        assert_eq!(st.doc, blank.document);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
        assert_eq!(st.revision, revision);
    }
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let painted = actual(&s);
    assert_eq!(painted.history.0, blank.history.0 + 1);
    assert_ne!(painted.visible, blank.visible);
    assert!(painted.store.is_none());
    assert!(s.wet_material_edit_input_refusal().is_none());
    // Being input-idle is not admission for an ordinary raster.
    assert!(!s.apply_wet_setting_target(32768));
    assert!(!s.advance_bound_wet_material(Environment::default(), 8));
    assert!(actual(&s) == painted);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_plugin_wait_retains_ordinary_stop_and_timeout_behavior() {
    let g = gpu().expect("native ordinary plugin wait control requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    crate::tests::no_streamline(&s);
    s.set_brush_size(0.19);
    let layer = s.shared.lock().doc.current();
    let before = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(p[1..3].to_vec());
    assert!(s.shared.lock().stroke.is_some());
    assert!(!attempt_step(&s, Duration::from_secs(5), true));
    assert!(attempt_read(&s, layer, Duration::ZERO, false).is_none());
    assert!(s.shared.lock().stroke.is_some());
    // Preserve the preexisting ordinary timeout policy: a write step
    // may finish a dry stroke at max wait where no stop was requested.
    assert!(attempt_step(&s, Duration::ZERO, false));
    assert!(s.shared.lock().stroke.is_none());
    let dry = actual(&s);
    assert_ne!(dry.visible, before.visible);
    assert_eq!(dry.history.0, before.history.0 + 1);
    assert!(s.wet_material_settings().is_none() && dry.store.is_none());
    s.stroke_end(vec![p[3]]);
    assert_eq!(actual(&s), dry);
    assert_eq!(g.errors(), 0);
}
