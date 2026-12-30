//! A redundant alpha-lock command has no document change to justify
//! settling the artist's actual unlifted Wet Material input.
use super::*;
use crate::history_size_tests::{gpu, new_canvas};
use menrva_engine::document::{BlendMode, Document};
use menrva_gpu::LayerStore;
use std::sync::{Arc, atomic::Ordering};

type LayerSnapshot = (LayerId, u64, Vec<u8>, Option<LayerStore>, Vec<Vec<u8>>);

#[derive(Debug, PartialEq)]
struct Actual {
    canvas: u64,
    document: Document,
    history: (usize, usize, u64),
    revision: u64,
    layers: Vec<LayerSnapshot>,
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
fn selected_profile_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    use menrva_engine::profile::Profile;

    let g = gpu().expect("native profile/material admission requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let owner = s.shared.lock().doc.current();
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
    let activate = |r| {
        if palette.is_some() {
            s.set_bound_wet_material_settings(r, palette.clone(), curing)
        } else {
            s.set_wet_material_settings(Some(r))
        }
    };
    assert!(activate(recipe));
    draw(&s, points(21., 100.));
    if curing.is_some() {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 192));
        assert_eq!(s.bound_wet_material_info().unwrap().clock, 192);
    }
    let seed = actual(&s);
    let next = points(43., 500.);
    draw(&s, next);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0);
    assert_ne!(reference.layers, seed.layers);
    assert!(s.undo().is_some());
    assert!(activate(recipe));
    let before = actual(&s);
    assert_eq!(before.history.1, 1);
    same_material(&before, &seed, owner);
    let prior_receipt = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(next[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 90., y: 90., pressure: 1., ..next[2] }]);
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
            st.wet_preparation.clone(),
        )
    };
    let captured = pending();
    assert_eq!(captured.4.len(), 1);
    let waiting = queue(&s);
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    let notice = s.shared.lock().wet_notice.clone();
    let unchanged = || {
        assert!(actual(&s) == before);
        assert!(pending() == captured);
        assert_eq!(queue(&s), waiting);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.wet_material_receipt(), prior_receipt);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
    };
    // Actual built-in sRGB is a no-op; every other real profile is
    // incompatible with durable material. None may settle the pen.
    assert_eq!(s.profile(), Profile::Srgb.name());
    for profile in Profile::ALL {
        assert!(!s.change_profile(profile.name().to_owned()));
        unchanged();
        assert_eq!(s.shared.lock().wet_notice, notice);
    }
    assert!(!s.change_profile("Missing candidate profile".to_owned())); // i18n: literal
    unchanged();
    // The artist may also attempt to apply another valid material recipe.
    // Its existing pending-input admission rejects it with its own notice;
    // the same original pen, actual bound palette and age still belong.
    assert!(!activate(WetSettings { stroke_load: 140_000, material: WetPigment::DeepBlue, ..recipe }));
    let (why, error) = s.take_wet_material_notice().unwrap();
    assert!(error && why.contains("Lift the pen")); // i18n: literal
    unchanged();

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

    // With the private material only in undo, a new ordinary pen must
    // also survive an incompatible profile request. This catches a
    // guard limited to current visible/material rows instead of durable
    // retained ownership. Undo both ordinary edits recovers exact lots.
    assert!(s.set_wet_material_settings(None));
    s.clear_layer();
    let cleared = actual(&s);
    assert!(cleared.layers[0].3.is_none());
    assert!(s.has_private_oil_material_for_export());
    crate::tests::no_streamline(&s);
    s.set_color(0.8, 0.2, 0.1);
    let p = points(70., 1500.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    assert!(!s.change_profile(Profile::DisplayP3.name().to_owned()));
    {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        assert_eq!(st.doc, cleared.document);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
        assert_eq!(st.revision, revision);
    }
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let dry = actual(&s);
    assert_eq!(dry.history.0, cleared.history.0 + 1);
    assert_ne!(dry.layers[0].2, cleared.layers[0].2);
    assert!(dry.layers[0].3.is_none());
    assert!(s.undo().is_some());
    assert_eq!(actual(&s).layers[0].2, cleared.layers[0].2);
    assert!(s.undo().is_some());
    same_material(&actual(&s), &completed, owner);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_profile_refusal_preserves_pending_legacy_material_and_history() {
    selected_profile_fixture(None, None);
}

#[test]
#[ignore = "requires native GPU and exact original CIE reference files"] // i18n: literal
fn actual_profile_refusal_preserves_pending_palette_and_chronological_material() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    selected_profile_fixture(Some(palette.clone()), None);
    selected_profile_fixture(Some(palette), Some(CureSettings::default()));
}

#[test]
fn actual_same_profile_preserves_ordinary_pen_but_real_profile_change_keeps_undo() {
    use menrva_engine::profile::Profile;

    let g = gpu().expect("native ordinary profile no-op requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    crate::tests::no_streamline(&s);
    s.set_brush_size(0.19);
    s.set_color(0.8, 0.2, 0.1);
    let before = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    assert!(!s.change_profile(Profile::Srgb.name().to_owned()));
    {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        assert_eq!(st.doc, before.document);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
        assert_eq!(st.revision, revision);
    }
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let painted = actual(&s);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_ne!(painted.layers[0].2, before.layers[0].2);

    // Real assignment retains the established profile history and raw
    // RGB numbers; the old canvas's actual pen has not become P3 paint.
    assert!(s.change_profile(Profile::DisplayP3.name().to_owned()));
    let changed = actual(&s);
    let mut expected = painted.document.clone();
    expected.assign_profile(Profile::DisplayP3, None);
    assert_eq!(changed.document, expected);
    assert_eq!(changed.history.0, painted.history.0 + 1);
    assert_eq!(changed.layers[0].2, painted.layers[0].2);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s).document, painted.document);
    assert_eq!(actual(&s).layers[0].2, painted.layers[0].2);
    assert!(s.redo().is_some());
    assert_eq!(actual(&s).document, changed.document);
    assert_eq!(actual(&s).layers[0].2, changed.layers[0].2);
    assert_eq!(g.errors(), 0);
}

// This name reaches the engine's 256-character cap on a space. The
// different suffixes must not fabricate an edit, and the comparison
// must not trim that stored boundary a second time.
fn long_name(suffix: &str) -> String {
    format!("{} {suffix}", "é".repeat(255))
}

fn controls_setup(s: &CanvasSession, owner: LayerId, other: LayerId) -> String {
    assert!(s.set_layer_visible(other.0, false));
    assert!(s.set_layer_clipped(other.0, true));
    assert!(s.rename_layer(other.0, long_name("first")));
    let st = s.shared.lock();
    assert_eq!(st.doc.layer(other).unwrap().name, long_name("first").chars().take(256).collect::<String>());
    assert!(!st.doc.can_clip(owner));
    assert!(st.doc.background_visible);
    st.doc.layer(owner).unwrap().name.clone()
}

fn redundant_controls(s: &CanvasSession, owner: LayerId, other: LayerId, owner_name: &str, check: impl Fn(bool)) {
    check(s.set_layer_visible(owner.0, true));
    check(s.set_layer_visible(other.0, false));
    check(s.set_layer_visible(u64::MAX, true));
    check(s.set_layer_clipped(owner.0, false));
    check(s.set_layer_clipped(other.0, true));
    // Impossible clip, not merely equal: the owner's the bottom row.
    check(s.set_layer_clipped(owner.0, true));
    check(s.set_layer_clipped(u64::MAX, false));
    check(s.rename_layer(owner.0, owner_name.to_owned()));
    check(s.rename_layer(owner.0, format!(" \t{owner_name}\n")));
    check(s.rename_layer(owner.0, " \t\n".to_owned()));
    check(s.rename_layer(other.0, format!("\t{}\n", long_name("second"))));
    check(s.rename_layer(u64::MAX, owner_name.to_owned()));
    check(s.set_background_visible(true));
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ControlSet {
    Alpha,
    Layers,
    BlendLocks,
}

fn blend_locks_setup(s: &CanvasSession, owner: LayerId, other: LayerId, solo: Option<u64>) -> LayerId {
    assert!(s.set_layer_blend(other.0, BlendMode::Multiply.id()));
    assert!(s.select_layer(other.0));
    let group = LayerId(s.group_picked());
    assert_ne!(group.0, 0);
    assert!(s.set_layer_locked(group.0, true));
    assert!(s.select_layer(owner.0));
    assert!(s.set_solo(solo));
    let st = s.shared.lock();
    assert_eq!(st.doc.group_of(other), Some(group));
    assert!(st.doc.layer(group).unwrap().locked);
    assert!(st.doc.is_locked(other));
    assert!(!st.doc.layer(other).unwrap().locked);
    assert!(!st.doc.is_locked(owner));
    assert_eq!(st.doc.solo, solo.map(LayerId));
    group
}

fn redundant_blend_locks(
    s: &CanvasSession,
    owner: LayerId,
    other: LayerId,
    group: LayerId,
    solo: Option<u64>,
    check: impl Fn(bool),
) {
    // Solo's public result is intentionally true for an admitted same
    // choice. The other controls return false when they change nothing.
    check(!s.set_solo(solo));
    check(s.set_solo(Some(u64::MAX)));
    check(s.set_layer_blend(owner.0, BlendMode::Normal.id()));
    check(s.set_layer_blend(other.0, BlendMode::Multiply.id()));
    check(s.set_layer_blend(u64::MAX, BlendMode::Normal.id()));
    check(s.set_layer_blend(owner.0, u32::MAX));
    check(s.preview_layer_blend(owner.0, BlendMode::Normal.id()));
    check(s.preview_layer_blend(other.0, BlendMode::Multiply.id()));
    check(s.preview_layer_blend(u64::MAX, BlendMode::Normal.id()));
    check(s.preview_layer_blend(owner.0, u32::MAX));
    check(s.set_layer_locked(owner.0, false));
    check(s.set_layer_locked(group.0, true));
    check(s.set_layer_locked(u64::MAX, true));
    check(s.set_layer_locked(u64::MAX, false));
}

fn fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>, controls: ControlSet) {
    let g = gpu().expect("native alpha-lock material no-op requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let owner = s.shared.lock().doc.current();
    let other = LayerId(s.add_layer());
    assert_ne!(owner, other);
    assert!(s.set_layer_alpha_lock(other.0, true));
    assert!(s.select_layer(owner.0));
    let owner_name = (controls == ControlSet::Layers).then(|| controls_setup(&s, owner, other));
    let locked_group = (controls == ControlSet::BlendLocks).then(|| blend_locks_setup(&s, owner, other, Some(owner.0)));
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
    let check = |changed: bool| {
        assert!(!changed);
        // Compare actual document/history/visible/raw first, then prove the
        // real still-open input was not silently cancelled by a no-op.
        assert!(actual(&s) == before);
        assert!(pending() == captured);
        assert_eq!(queue(&s), waiting);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.wet_material_receipt(), prior_receipt);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
    };
    if let Some(group) = locked_group {
        redundant_blend_locks(&s, owner, other, group, Some(owner.0), check);
    } else if let Some(name) = &owner_name {
        redundant_controls(&s, owner, other, name, check);
    } else {
        for (id, on) in [(owner.0, false), (other.0, true), (u64::MAX, false), (owner.0, false)] {
            check(s.set_layer_alpha_lock(id, on));
        }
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

    if controls != ControlSet::Alpha {
        // All four actual edits keep the existing settlement contract:
        // cancel the incompatible open Wet input, record the exact one
        // document change, and leave material and receipt for undo intact.
        for edit in 0..4 {
            let before_edit = actual(&s);
            let mut expected = before_edit.document.clone();
            let later = points(69., 400. + f64::from(edit) * 100.);
            s.stroke_begin(PointerKind::Stylus, vec![later[0]]);
            s.stroke_add(vec![later[1]]);
            assert!(s.shared.lock().wet_pending.is_some());
            let changed = if let Some(group) = locked_group {
                match edit {
                    0 => {
                        expected.solo = None;
                        s.set_solo(None)
                    }
                    1 => {
                        assert!(expected.set_blend(owner, BlendMode::Screen));
                        s.set_layer_blend(owner.0, BlendMode::Screen.id())
                    }
                    2 => {
                        // Already effectively locked by its group, but
                        // writing this child's own lock is a real edit.
                        assert!(expected.is_locked(other) && !expected.layer(other).unwrap().locked);
                        assert!(expected.set_locked(other, true));
                        assert!(expected.layer(other).unwrap().locked && expected.layer(group).unwrap().locked);
                        s.set_layer_locked(other.0, true)
                    }
                    _ => {
                        // Unlocking the inherited lock is also a real
                        // edit, even though the child's own bit is false.
                        assert!(expected.is_locked(other) && !expected.layer(other).unwrap().locked);
                        assert!(expected.set_locked(other, false));
                        assert!(!expected.is_locked(other) && !expected.layer(group).unwrap().locked);
                        s.set_layer_locked(other.0, false)
                    }
                }
            } else {
                match edit {
                    0 => {
                        assert!(expected.set_visible(owner, false));
                        s.set_layer_visible(owner.0, false)
                    }
                    1 => {
                        assert!(expected.set_clipped(other, false));
                        s.set_layer_clipped(other.0, false)
                    }
                    2 => {
                        let authored = "  New painted name \t"; // i18n: literal
                        assert!(expected.rename(owner, authored));
                        s.rename_layer(owner.0, authored.to_owned())
                    }
                    _ => {
                        expected.background_visible = false;
                        s.set_background_visible(false)
                    }
                }
            };
            assert!(changed);
            assert!(s.shared.lock().wet_pending.is_none());
            let (why, error) = s.take_wet_material_notice().unwrap();
            assert!(error && why.contains("cancelled"));
            s.stroke_end(vec![later[3]]);
            let edited = actual(&s);
            assert_eq!(edited.document, expected);
            same_material(&edited, &completed, owner);
            for (got, prior) in edited.layers.iter().zip(&completed.layers) {
                assert_eq!((&got.0, &got.2, &got.4), (&prior.0, &prior.2, &prior.4));
            }
            assert_eq!(edited.history.0, before_edit.history.0 + 1);
            assert_eq!(s.wet_material_receipt(), Some(receipt));
            assert_eq!(s.wet_cohort_receipt(), age);
            assert!(s.undo().is_some());
            let restored = actual(&s);
            assert_eq!(restored.document, before_edit.document);
            same_material(&restored, &completed, owner);
        }
        assert_eq!(g.errors(), 0);
        return;
    }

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
    fixture(None, None, ControlSet::Alpha);
}
#[test]
#[ignore = "requires native GPU and exact original CIE reference files"] // i18n: literal
fn actual_same_alpha_lock_preserves_bound_and_chronological_material() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    fixture(Some(palette.clone()), None, ControlSet::Alpha);
    fixture(Some(palette), Some(CureSettings::default()), ControlSet::Alpha);
}

#[test]
fn actual_redundant_layer_controls_do_not_settle_queued_wet_material() {
    fixture(None, None, ControlSet::Layers);
}

#[test]
#[ignore = "requires native GPU and exact original CIE reference files"] // i18n: literal
fn actual_redundant_layer_controls_preserve_bound_and_chronological_material() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    fixture(Some(palette.clone()), None, ControlSet::Layers);
    fixture(Some(palette), Some(CureSettings::default()), ControlSet::Layers);
}

#[test]
fn actual_redundant_layer_controls_preserve_an_ordinary_pen() {
    let g = gpu().expect("native ordinary layer no-op control requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    crate::tests::no_streamline(&s);
    s.set_brush_size(0.19);
    let owner = s.shared.lock().doc.current();
    let other = LayerId(s.add_layer());
    assert!(s.select_layer(owner.0));
    let owner_name = controls_setup(&s, owner, other);
    let before = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    redundant_controls(&s, owner, other, &owner_name, |changed| {
        assert!(!changed);
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        assert_eq!(st.doc, before.document);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
        assert_eq!(st.revision, revision);
    });
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let painted = actual(&s);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_ne!(painted.layers[0].2, before.layers[0].2);
    assert!(s.set_layer_visible(owner.0, false));
    let hidden = actual(&s);
    assert!(!hidden.document.layer(owner).unwrap().visible);
    assert_eq!(hidden.history.0, painted.history.0 + 1);
    assert_eq!(hidden.layers[0].2, painted.layers[0].2);
    assert!(s.undo().is_some());
    assert!(actual(&s).document.layer(owner).unwrap().visible);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_redundant_solo_blend_lock_preserve_queued_wet_material() {
    fixture(None, None, ControlSet::BlendLocks);
}

#[test]
#[ignore = "requires native GPU and exact original CIE reference files"] // i18n: literal
fn actual_redundant_solo_blend_lock_preserve_bound_and_chronological_material() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    fixture(Some(palette.clone()), None, ControlSet::BlendLocks);
    fixture(Some(palette), Some(CureSettings::default()), ControlSet::BlendLocks);
}

#[test]
fn actual_redundant_solo_blend_lock_preserve_an_ordinary_pen() {
    let g = gpu().expect("native ordinary blend and lock no-op control requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    crate::tests::no_streamline(&s);
    s.set_brush_size(0.19);
    let owner = s.shared.lock().doc.current();
    let other = LayerId(s.add_layer());
    let group = blend_locks_setup(&s, owner, other, None);
    let before = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    redundant_blend_locks(&s, owner, other, group, None, |changed| {
        assert!(!changed);
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        assert_eq!(st.doc, before.document);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
        assert_eq!(st.revision, revision);
    });
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let painted = actual(&s);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_ne!(painted.layers[0].2, before.layers[0].2);
    assert!(s.set_layer_blend(owner.0, BlendMode::Screen.id()));
    let applied = actual(&s);
    assert_eq!(applied.document.layer(owner).unwrap().blend, BlendMode::Screen);
    assert_eq!(applied.history.0, painted.history.0 + 1);
    assert_eq!(applied.layers[0].2, painted.layers[0].2);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s).document.layer(owner).unwrap().blend, BlendMode::Normal);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_same_blend_tap_finishes_only_the_real_picker_movement() {
    let g = gpu().expect("native same blend tap control requires GPU"); // i18n: literal
    let s = new_canvas(&g, 64, 64);
    let owner = s.shared.lock().doc.current();
    let before = actual(&s);
    assert!(s.preview_layer_blend(owner.0, BlendMode::Multiply.id()));
    assert_eq!(s.shared.lock().pending_name.as_deref(), Some(crate::layers::BLEND_MODE_STEP));
    // A missing row is not a real picker tap and cannot close it.
    assert!(!s.set_layer_blend(u64::MAX, BlendMode::Multiply.id()));
    assert_eq!(s.shared.lock().pending_name.as_deref(), Some(crate::layers::BLEND_MODE_STEP));
    // This same valid mode tap is a real movement-ending action, but
    // it still returns false and must not add a second history step.
    assert!(!s.set_layer_blend(owner.0, BlendMode::Multiply.id()));
    assert!(!s.finish_layer_blend());
    let changed = actual(&s);
    assert_eq!(changed.document.layer(owner).unwrap().blend, BlendMode::Multiply);
    assert_eq!(changed.history.0, before.history.0 + 1);
    assert_eq!(changed.layers[0].2, before.layers[0].2);
    assert!(s.undo().is_some());
    let restored = actual(&s);
    assert_eq!(restored.document, before.document);
    assert!(s.preview_layer_blend(owner.0, BlendMode::Multiply.id()));
    assert!(s.preview_layer_blend(owner.0, BlendMode::Normal.id()));
    assert!(!s.set_layer_blend(owner.0, BlendMode::Normal.id()));
    assert!(!s.finish_layer_blend());
    let round_trip = actual(&s);
    assert_eq!(round_trip.document, restored.document);
    assert_eq!(round_trip.history, restored.history);
    assert_eq!(round_trip.layers[0].2, restored.layers[0].2);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_redundant_blend_preview_preserves_live_edit_boundaries() {
    let g = gpu().expect("native blend preview ownership control requires GPU"); // i18n: literal
    let s = new_canvas(&g, 64, 64);
    let owner = s.shared.lock().doc.current();
    let before = actual(&s);
    // A genuine unfinished opacity movement must neither be settled
    // nor converted into a blend movement by an identical preview.
    assert!(s.set_layer_opacity(owner.0, 0.5, false));
    let pending = || {
        let st = s.shared.lock();
        (
            st.doc.clone(),
            st.pending_doc.clone(),
            st.pending_name.clone(),
            st.canvas.as_ref().unwrap().history_at(),
            st.revision,
        )
    };
    let opacity = pending();
    assert!(opacity.1.is_some());
    assert_ne!(opacity.2.as_deref(), Some(crate::layers::BLEND_MODE_STEP));
    assert!(!s.preview_layer_blend(owner.0, BlendMode::Normal.id()));
    assert_eq!(pending(), opacity);
    assert!(!s.preview_layer_blend(u64::MAX, BlendMode::Screen.id()));
    assert_eq!(pending(), opacity);
    // The identical numerical opacity does not mean no-op: done=true
    // intentionally ends the existing active edit. Its owner was not
    // changed by the blend preflight.
    assert!(s.set_layer_opacity(owner.0, 0.5, true));
    let translucent = actual(&s);
    assert_eq!(translucent.document.layer(owner).unwrap().opacity, 0.5);
    assert_eq!(translucent.history.0, before.history.0 + 1);
    assert!(pending().1.is_none());
    assert!(s.preview_layer_blend(owner.0, BlendMode::Multiply.id()));
    let blend = pending();
    assert!(blend.1.is_some());
    assert_eq!(blend.2.as_deref(), Some(crate::layers::BLEND_MODE_STEP));
    assert!(!s.preview_layer_blend(owner.0, BlendMode::Multiply.id()));
    assert_eq!(pending(), blend);
    assert!(!s.preview_layer_blend(u64::MAX, BlendMode::Screen.id()));
    assert_eq!(pending(), blend);
    assert!(s.finish_layer_blend());
    let applied = actual(&s);
    assert_eq!(applied.document.layer(owner).unwrap().blend, BlendMode::Multiply);
    assert_eq!(applied.history.0, translucent.history.0 + 1);
    assert_eq!(applied.layers[0].2, before.layers[0].2);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s).document, translucent.document);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s).document, before.document);
    assert_eq!(g.errors(), 0);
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

fn reorder_rows(s: &CanvasSession) -> [LayerId; 3] {
    let lower = s.shared.lock().doc.current();
    s.set_color(0., 0., 1.);
    assert!(s.fill_layer(lower.0));
    let owner = LayerId(s.add_layer());
    let upper = LayerId(s.add_layer());
    s.set_color(0., 1., 0.);
    assert!(s.fill_layer(upper.0));
    assert!(s.select_layer(owner.0));
    assert_eq!(s.shared.lock().doc.layers().iter().map(|l| l.id).collect::<Vec<_>>(), [lower, owner, upper]);
    [lower, owner, upper]
}

fn redundant_reorders(s: &CanvasSession, [lower, owner, upper]: [LayerId; 3], check: impl Fn(bool)) {
    use crate::layers::RowDrop;
    use menrva_engine::document::Place;
    let d = s.shared.lock().doc.clone();
    let missing = LayerId(u64::MAX);
    // Exact engine trial, not a naive comparison of panel indices:
    // position is counted without the moved unit and clamps at top.
    for (id, position) in [(lower, 0), (owner, 1), (upper, 2), (upper, u32::MAX), (missing, 0)] {
        let mut expected = d.clone();
        let moved = expected.move_layer(id, position as usize);
        if id != missing {
            assert!(moved);
        } else {
            assert!(!moved);
        }
        assert_eq!(expected, d);
        check(s.move_layer(id.0, position));
    }
    for (id, row, place) in [
        (lower, RowDrop::Bottom, Place::Bottom),
        (lower, RowDrop::Below { target: owner.0 }, Place::Below(owner)),
        (owner, RowDrop::Above { target: lower.0 }, Place::Above(lower)),
        (upper, RowDrop::Above { target: upper.0 }, Place::Above(upper)),
        (owner, RowDrop::Above { target: missing.0 }, Place::Above(missing)),
        (owner, RowDrop::Onto { target: owner.0 }, Place::Onto(owner)),
    ] {
        let chosen = !d.picked().is_empty() && (d.current() == id || d.is_picked(id));
        let mut trial = d.clone();
        assert!(!(if chosen { trial.move_chosen_to(place) } else { trial.move_to(id, place) }));
        assert_eq!(trial, d);
        check(s.drop_row(id.0, row));
    }
    check(s.drop_row(owner.0, RowDrop::Stays));
    check(s.drop_row(missing.0, RowDrop::Bottom));
}

fn row_bytes_equal(a: &Actual, b: &Actual) {
    assert_eq!(a.canvas, b.canvas);
    assert_eq!(a.layers.len(), b.layers.len());
    for old in &a.layers {
        let new = b.layers.iter().find(|r| r.0 == old.0).unwrap();
        assert_eq!((&old.2, &old.3, &old.4), (&new.2, &new.3, &new.4));
    }
}
fn composite(s: &CanvasSession) -> Vec<u8> {
    let mut st = s.shared.lock();
    st.flush();
    st.canvas.as_ref().unwrap().read_composite(st.gpu.as_ref().unwrap()).unwrap()
}

fn reorder_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    use crate::{layers::RowDrop, oil_curing::Environment, oil_curing_cohorts::Layer as Book};
    use menrva_engine::document::Place;
    let g = gpu().expect("actual retained reorder/no-op GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let [lower, owner, upper] = reorder_rows(&s);
    // Exercise the desktop's chosen-together row-drop route as well as
    // the singular numeric path: current owner plus next ordinary row.
    assert!(s.pick_layer(upper.0));
    assert_eq!(s.shared.lock().doc.chosen(), [owner, upper]);
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 100_000,
        binder_share: 512,
        deposit: 340,
        mobility: 0,
        pickup: 0,
        drag: 0,
        leveling: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let activate = || {
        assert!(if palette.is_some() {
            s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
        } else {
            s.set_wet_material_settings(Some(recipe))
        })
    };
    activate();
    draw(&s, points(21., 100.));
    assert!(s.wet_material_receipt().is_some_and(|r| r.deposited > 0));
    if curing.is_some() {
        assert!(s.advance_bound_wet_material(Environment::default(), 8 * 24));
    }
    let seed = actual(&s);
    let next = points(43., 500.);
    draw(&s, next);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let chronology = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0);
    assert!(s.undo().is_some());
    activate();
    let before = actual(&s);
    assert_eq!(before.history.1, 1);
    same_material(&before, &seed, owner);
    assert_eq!(before.document.chosen(), [owner, upper]);
    let original_receipt = s.wet_material_receipt();
    let original_age = s.wet_cohort_receipt();
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(next[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 91., y: 91., pressure: 1., ..next[2] }]);
    let waiting = queue(&s);
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    let pending = || {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        (
            (p.settings, p.tool, p.layer, p.canvas, p.version, p.pointer),
            p.samples.clone(),
            p.input.clone(),
            p.pressing,
            p.preparation.clone(),
            p.binding.clone(),
            p.refused,
            st.wet_notice.clone(),
        )
    };
    let frozen = pending();
    redundant_reorders(&s, [lower, owner, upper], |changed| {
        assert!(!changed);
        assert!(actual(&s) == before);
        assert!(pending() == frozen);
        assert_eq!(queue(&s), waiting);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.wet_material_receipt(), original_receipt);
        assert_eq!(s.wet_cohort_receipt(), original_age);
    });
    assert!(!s.stroke_lift(vec![next[3]]));
    let lifted = actual(&s);
    s.shared.set_frames_take_pen(false);
    let _ = s.shared.take_lift_ended();
    assert!(!s.shared.input_waiting() && !s.shared.lift_waits());
    assert!(!s.shared.stroke_open.load(Ordering::Acquire));
    same_material(&lifted, &reference, owner);
    assert_ne!(lifted.layers, seed.layers);
    for id in [lower, upper] {
        assert_eq!(
            lifted.layers.iter().find(|r| r.0 == id).unwrap().2,
            reference.layers.iter().find(|r| r.0 == id).unwrap().2
        );
    }
    assert_eq!(lifted.history.0, before.history.0 + 1);
    assert_eq!(lifted.history.1, 0);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), chronology);
    if curing.is_some() {
        let row = lifted.layers.iter().find(|r| r.0 == owner).unwrap();
        let binding = row.3.as_ref().unwrap().material.as_ref().unwrap();
        let addr = planes::Owner::new(
            owner.0,
            binding.revision(),
            planes::Extent::new(96, 96).unwrap(),
            planes::PALETTE_LAYOUT,
        )
        .unwrap();
        let book = Book::decode_checked(addr, binding.cohorts().unwrap().bytes().unwrap(), &row.4).unwrap();
        assert_eq!(book.clock(), 8 * 24);
        assert_eq!(book.cohorts().iter().map(|r| r.born()).collect::<Vec<_>>(), [0, 8 * 24]);
    }

    // Clear ordinary picks by the existing explicit choice action, not by
    // altering the test's Document. The genuine row operations below
    // retain their former settlement policy on the real admitted owner.
    assert!(s.select_layer(owner.0));
    assert!(s.shared.lock().doc.picked().is_empty());
    for action in 0..4 {
        let old = actual(&s);
        let image = composite(&s);
        let mut expected = old.document.clone();
        let later = points(65., 1000. + f64::from(action) * 100.);
        s.stroke_begin(PointerKind::Stylus, vec![later[0]]);
        s.stroke_add(vec![later[1]]);
        assert_eq!(s.shared.lock().wet_pending.as_ref().unwrap().layer, owner);
        let applied = match action {
            0 => {
                let name = "  Renamed ordinary sibling  "; // i18n: literal
                assert!(expected.rename(lower, name));
                s.rename_layer(lower.0, name.into())
            }
            1 => {
                assert!(expected.move_layer(owner, usize::MAX));
                s.move_layer(owner.0, u32::MAX)
            }
            2 => {
                assert!(expected.move_to(owner, Place::Below(upper)));
                s.drop_row(owner.0, RowDrop::Below { target: upper.0 })
            }
            _ => {
                assert!(expected.move_to(lower, Place::Above(upper)));
                s.drop_row(lower.0, RowDrop::Above { target: upper.0 })
            }
        };
        assert!(applied && expected != old.document);
        assert!(s.shared.lock().wet_pending.is_none());
        assert!(s.take_wet_material_notice().is_some_and(|(why, error)| error && why.contains("cancelled")));
        // Late movement/lift from the old pen must not paint another row
        // or commit the incomplete footprint after the valid document edit.
        s.stroke_add(vec![later[2]]);
        s.stroke_end(vec![later[3]]);
        let changed = actual(&s);
        assert_eq!(changed.document, expected);
        assert_eq!(changed.document.current(), owner);
        row_bytes_equal(&changed, &old);
        assert_eq!(changed.history.0, old.history.0 + 1);
        assert_eq!(changed.history.1, 0);
        assert_eq!(s.wet_material_receipt(), Some(receipt));
        assert_eq!(s.wet_cohort_receipt(), chronology);
        let new_image = composite(&s);
        if action == 0 {
            assert_eq!(new_image, image);
        } else {
            assert_ne!(new_image, image);
        }
        assert!(s.undo().is_some());
        let undone = actual(&s);
        assert_eq!(undone.document, old.document);
        row_bytes_equal(&undone, &old);
        assert_eq!(composite(&s), image);
        assert!(s.redo().is_some());
        let redone = actual(&s);
        assert_eq!(redone.document, changed.document);
        row_bytes_equal(&redone, &changed);
        assert_eq!(composite(&s), new_image);
        assert_eq!(s.wet_cohort_receipt(), chronology);
        // Every successful reorder still refers to the same material
        // row ID. Undoing document-only edits doesn't rebind its setup.
        activate();
    }
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_legacy_redundant_numeric_and_row_reorder_preserve_pending_wet_input() {
    reorder_fixture(None, None);
}

#[test]
#[ignore = "requires real native GPU and original local CIE D65/1931 files"] // i18n: literal
fn actual_aged_redundant_reorder_preserves_owner_and_real_rename_move_cancel_only_input() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    reorder_fixture(Some(palette), Some(CureSettings::default()));
}

// A genuine old private-group flag is an admitted document state, as
// in the native private-group compatibility fixture. Construct the real
// group, paint rows and mask through the session; set that legacy flag
// before capturing any of the pen/history witnesses below.
fn chosen_position_rows(s: &CanvasSession, picked: bool) -> [LayerId; 7] {
    let a = s.shared.lock().doc.current();
    s.set_color(0.35, 0.15, 0.25);
    assert!(s.fill_layer(a.0));
    let b = LayerId(s.add_layer());
    s.set_color(0.15, 0.25, 0.35);
    assert!(s.fill_layer(b.0));
    let group = LayerId(s.combine_down(b.0).unwrap());
    assert!(s.shared.lock().doc.set_private(group, true));
    assert!(s.select_layer(group.0));
    let owner = LayerId(s.add_layer());
    let upper = LayerId(s.add_layer());
    s.set_color(0., 1., 0.);
    assert!(s.fill_layer(upper.0));
    let mask = LayerId(s.add_mask(upper.0).unwrap());
    let top = LayerId(s.add_layer());
    s.set_color(0., 0., 1.);
    assert!(s.fill_layer(top.0));
    assert!(s.select_layer(owner.0));
    if picked {
        assert!(s.pick_layer(upper.0));
        assert!(s.pick_layer(mask.0));
    }
    let st = s.shared.lock();
    let rows = [a, b, group, owner, upper, mask, top];
    assert_eq!(st.doc.layers().iter().map(|l| l.id).collect::<Vec<_>>(), rows);
    assert_eq!(st.doc.group_of(a), Some(group));
    assert_eq!(st.doc.group_of(b), Some(group));
    assert_eq!(st.doc.mask_of(upper), Some(mask));
    assert_eq!(st.doc.group_of(owner), None);
    assert!(st.doc.layer(group).unwrap().private);
    assert!(!st.doc.layer(owner).unwrap().private);
    assert_eq!(st.doc.chosen(), if picked { vec![owner, upper, mask] } else { vec![owner] });
    rows
}

fn redundant_chosen_positions(s: &CanvasSession, check: impl Fn(bool)) {
    let d = s.shared.lock().doc.clone();
    // Removing the chosen roots still leaves the private group and its
    // two children below. Each of 0..=2 would join the private group;
    // position 3 is the unchanged public slot immediately above it.
    for (position, engine_ok) in [(0, false), (1, false), (2, false), (3, true)] {
        let mut trial = d.clone();
        assert_eq!(trial.move_chosen(position as usize), engine_ok);
        assert_eq!(trial, d);
        check(s.move_chosen(position));
    }
}

fn actual_chosen_position_fixture(
    palette: Option<Arc<crate::spectral_palette::Palette>>,
    curing: Option<CureSettings>,
) {
    let g = gpu().expect("native chosen numeric move/material requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let [a, b, group, owner, upper, mask, top] = chosen_position_rows(&s, true);
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 100_000,
        binder_share: 512,
        deposit: 340,
        mobility: 0,
        pickup: 0,
        drag: 0,
        leveling: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let activate = || {
        assert!(if palette.is_some() {
            s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
        } else {
            s.set_wet_material_settings(Some(recipe))
        })
    };
    activate();
    draw(&s, points(21., 100.));
    if curing.is_some() {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 192));
    }
    let seeded = actual(&s);
    let next = points(43., 500.);
    draw(&s, next);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0);
    assert!(s.undo().is_some());
    activate();
    let before = actual(&s);
    same_material(&before, &seeded, owner);
    assert_eq!(before.history.1, 1);
    let prior_receipt = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(next[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 92., y: 92., pressure: 1., ..next[2] }]);
    let waiting = queue(&s);
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    let pending = || {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        (
            (p.settings, p.tool, p.layer, p.canvas, p.version, p.pointer),
            p.samples.clone(),
            p.input.clone(),
            p.pressing,
            p.preparation.clone(),
            p.binding.clone(),
            p.refused,
            st.wet_notice.clone(),
        )
    };
    let captured = pending();
    redundant_chosen_positions(&s, |changed| {
        assert!(!changed);
        assert!(actual(&s) == before);
        assert!(pending() == captured);
        assert_eq!(queue(&s), waiting);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.wet_material_receipt(), prior_receipt);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
    });
    assert!(!s.stroke_lift(vec![next[3]]));
    let painted = actual(&s);
    s.shared.set_frames_take_pen(false);
    let _ = s.shared.take_lift_ended();
    assert!(!s.shared.input_waiting() && !s.shared.lift_waits());
    same_material(&painted, &reference, owner);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_eq!(painted.history.1, 0);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    // A genuine movement of the public roots to the top keeps the former
    // edit policy: finish the document edit and cancel only the old open
    // Wet pen. The picked mask means its owner, but cannot duplicate it.
    let old_image = composite(&s);
    let mut expected = painted.document.clone();
    assert!(expected.move_chosen(usize::MAX));
    assert_eq!(expected.layers().iter().map(|l| l.id).collect::<Vec<_>>(), [a, b, group, top, owner, upper, mask]);
    assert_eq!(expected.chosen(), [owner, upper, mask]);
    let p = points(65., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    assert_eq!(s.shared.lock().wet_pending.as_ref().unwrap().layer, owner);
    assert!(s.move_chosen(u32::MAX));
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.take_wet_material_notice().is_some_and(|(why, error)| error && why.contains("cancelled")));
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let moved = actual(&s);
    assert_eq!(moved.document, expected);
    row_bytes_equal(&moved, &painted);
    assert_eq!(moved.history.0, painted.history.0 + 1);
    let moved_image = composite(&s);
    assert_ne!(old_image, moved_image, "real opaque top-row order changed");
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    assert!(s.undo().is_some());
    let undone = actual(&s);
    assert_eq!(undone.document, painted.document);
    row_bytes_equal(&undone, &painted);
    assert_eq!(composite(&s), old_image);
    assert!(s.redo().is_some());
    let redone = actual(&s);
    assert_eq!(redone.document, moved.document);
    row_bytes_equal(&redone, &moved);
    assert_eq!(composite(&s), moved_image);

    // After that real move, the chosen roots already occupy the top.
    // Both its exact remaining-row count and arbitrarily higher requested
    // indices clamp to the same no-op. A new actual pen survives them.
    activate();
    let before = actual(&s);
    let p = points(74., 1500.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let captured = pending();
    for position in [4, 5, u32::MAX] {
        let mut trial = before.document.clone();
        assert!(trial.move_chosen(position as usize));
        assert_eq!(trial, before.document);
        assert!(!s.move_chosen(position));
        assert!(actual(&s) == before);
        assert!(pending() == captured);
    }
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let final_picture = actual(&s);
    assert_eq!(final_picture.document, before.document);
    assert_eq!(final_picture.history.0, before.history.0 + 1);
    let r = s.wet_material_receipt().unwrap();
    assert!(r.deposited > 0);
    let next_row = final_picture.layers.iter().find(|row| row.0 == owner).unwrap();
    let old_row = before.layers.iter().find(|row| row.0 == owner).unwrap();
    assert_ne!(next_row.4, old_row.4);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_chosen_numeric_reparent_and_noop_preserve_legacy_material_pen() {
    actual_chosen_position_fixture(None, None);
}

#[test]
#[ignore = "requires actual GPU and original local CIE source files"] // i18n: literal
fn actual_chosen_numeric_reparent_and_noop_preserve_aged_material_pen() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    actual_chosen_position_fixture(Some(palette), Some(CureSettings::default()));
}

#[test]
fn actual_refused_and_unchanged_numeric_chosen_move_preserve_ordinary_pen() {
    let g = gpu().expect("native chosen numeric dry-pen ownership requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    crate::tests::no_streamline(&s);
    let [a, b, group, owner, upper, mask, top] = chosen_position_rows(&s, false);
    s.set_brush_size(0.19);
    s.set_color(0.9, 0.1, 0.2);
    let before = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    redundant_chosen_positions(&s, |changed| {
        assert!(!changed);
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        assert_eq!(st.doc, before.document);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
        assert_eq!(st.revision, revision);
    });
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let painted = actual(&s);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_ne!(
        painted.layers.iter().find(|row| row.0 == owner).unwrap().2,
        before.layers.iter().find(|row| row.0 == owner).unwrap().2
    );
    let mut expected = painted.document.clone();
    assert!(expected.move_chosen(usize::MAX));
    assert_eq!(expected.layers().iter().map(|l| l.id).collect::<Vec<_>>(), [a, b, group, upper, mask, top, owner]);
    assert!(s.move_chosen(u32::MAX));
    let moved = actual(&s);
    assert_eq!(moved.document, expected);
    row_bytes_equal(&moved, &painted);
    assert_eq!(moved.history.0, painted.history.0 + 1);
    assert!(s.undo().is_some());
    let undone = actual(&s);
    assert_eq!(undone.document, painted.document);
    row_bytes_equal(&undone, &painted);
    assert_eq!(g.errors(), 0);
}

fn layer_choice_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native layer choices and material custody require GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let [a, b, group, owner, upper, mask, top] = chosen_position_rows(&s, false);
    assert!(s.pick_all_layers());
    let all = [a, b, group, owner, upper, mask, top];
    assert_eq!(s.shared.lock().doc.chosen(), all);
    let missing = LayerId(u64::MAX);
    assert!(s.shared.lock().doc.layer(missing).is_none());
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 100_000,
        binder_share: 512,
        deposit: 340,
        mobility: 0,
        pickup: 0,
        drag: 0,
        leveling: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let activate = || {
        assert!(if palette.is_some() {
            s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
        } else {
            s.set_wet_material_settings(Some(recipe))
        })
    };
    activate();
    draw(&s, points(21., 100.));
    if curing.is_some() {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 192));
    }
    let seeded = actual(&s);
    let next = points(43., 500.);
    draw(&s, next);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0);
    assert!(s.undo().is_some());
    activate();
    let before = actual(&s);
    same_material(&before, &seeded, owner);
    assert_eq!(before.history.1, 1);
    assert_eq!(before.document.chosen(), all);
    let prior_r = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(next[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 90., y: 90., pressure: 1., ..next[2] }]);
    let waiting = queue(&s);
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    let pending = || {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        (
            (p.settings, p.tool, p.layer, p.canvas, p.version, p.pointer),
            p.samples.clone(),
            p.input.clone(),
            p.pressing,
            p.preparation.clone(),
            p.binding.clone(),
            p.refused,
            st.wet_notice.clone(),
        )
    };
    let captured = pending();
    let unchanged = || {
        assert!(actual(&s) == before);
        assert!(pending() == captured);
        assert_eq!(queue(&s), waiting);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.shared.lock().doc.chosen(), all);
        assert_eq!(s.wet_material_receipt(), prior_r);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
    };
    // In particular, a missing selection formerly cleared all real picks
    // before discovering no such row, returning false without an undo.
    assert!(!s.select_layer(missing.0));
    unchanged();
    assert!(!s.pick_layer(missing.0));
    unchanged();
    assert!(!s.pick_layer(owner.0));
    unchanged();
    assert!(!s.pick_all_layers());
    unchanged();
    assert!(!s.select_layer(missing.0));
    unchanged();
    assert!(!s.stroke_lift(vec![next[3]]));
    let painted = actual(&s);
    s.shared.set_frames_take_pen(false);
    let _ = s.shared.take_lift_ended();
    assert!(!s.shared.input_waiting() && !s.shared.lift_waits());
    same_material(&painted, &reference, owner);
    assert_eq!(painted.document.chosen(), all);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_eq!(painted.history.1, 0);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    // Genuine chosen-set edits preserve their original settlement policy
    // and exact document history, including a same-current selection
    // that really removes other picks. Each starts with actual new input.
    let mut states = vec![painted.document.clone()];
    for action in 0..4 {
        activate();
        let old = actual(&s);
        let mut expected = old.document.clone();
        let p = points(67., 1000. + f64::from(action) * 100.);
        s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
        s.stroke_add(vec![p[1]]);
        assert_eq!(s.shared.lock().wet_pending.as_ref().unwrap().layer, owner);
        let changed = match action {
            0 => {
                assert!(expected.set_current(owner));
                assert!(expected.clear_picks());
                s.select_layer(owner.0)
            }
            1 => {
                // Once only the current owner is chosen, the identical
                // request is idempotent success and cannot finish the pen.
                let held = pending();
                assert!(s.select_layer(owner.0));
                assert!(actual(&s) == old);
                assert!(pending() == held);
                assert!(expected.toggle_pick(upper));
                s.pick_layer(upper.0)
            }
            2 => {
                assert!(expected.pick_all());
                s.pick_all_layers()
            }
            _ => {
                assert!(expected.set_current(top));
                assert!(expected.clear_picks());
                s.select_layer(top.0)
            }
        };
        assert!(changed && expected != old.document);
        assert!(s.shared.lock().wet_pending.is_none());
        assert!(s.take_wet_material_notice().is_some_and(|(why, error)| error && why.contains("cancelled")));
        s.stroke_add(vec![p[2]]);
        s.stroke_end(vec![p[3]]);
        let changed = actual(&s);
        assert_eq!(changed.document, expected);
        row_bytes_equal(&changed, &painted);
        assert_eq!(changed.history.0, old.history.0 + 1);
        assert_eq!(s.wet_material_receipt(), Some(receipt));
        assert_eq!(s.wet_cohort_receipt(), age);
        states.push(changed.document);
    }
    for expected in states[..states.len() - 1].iter().rev() {
        assert!(s.undo().is_some());
        let actual = actual(&s);
        assert_eq!(&actual.document, expected);
        row_bytes_equal(&actual, &painted);
    }
    for expected in states.iter().skip(1) {
        assert!(s.redo().is_some());
        let actual = actual(&s);
        assert_eq!(&actual.document, expected);
        row_bytes_equal(&actual, &painted);
    }
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_invalid_and_repeated_layer_choices_preserve_legacy_wet_pen() {
    layer_choice_fixture(None, None);
}

#[test]
#[ignore = "requires actual native GPU and original local CIE source files"] // i18n: literal
fn actual_invalid_and_repeated_layer_choices_preserve_aged_wet_pen_and_picks() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    layer_choice_fixture(Some(palette), Some(CureSettings::default()));
}

#[test]
fn actual_invalid_and_repeated_layer_choices_preserve_ordinary_pen() {
    let g = gpu().expect("native ordinary pen and selection custody require GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    crate::tests::no_streamline(&s);
    s.set_brush_size(0.19);
    s.set_color(0.8, 0.1, 0.2);
    let owner = s.shared.lock().doc.current();
    let blank = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    let unchanged = || {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        assert_eq!(st.doc, blank.document);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
        assert_eq!(st.revision, revision);
    };
    assert!(!s.select_layer(u64::MAX));
    unchanged();
    assert!(s.select_layer(owner.0));
    unchanged();
    assert!(!s.pick_layer(owner.0));
    unchanged();
    assert!(!s.pick_layer(u64::MAX));
    unchanged();
    // On the actual one-row document, every layer is already chosen.
    assert!(!s.pick_all_layers());
    unchanged();
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let painted = actual(&s);
    assert_eq!(painted.history.0, blank.history.0 + 1);
    assert_ne!(painted.layers[0].2, blank.layers[0].2);

    // Actually changing the current layer remains a real command. It
    // finishes the old ordinary pen, then records the choice separately.
    let other = LayerId(s.add_layer());
    let before = actual(&s);
    let p = points(67., 500.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1], p[2]]);
    assert!(s.shared.lock().stroke.is_some());
    assert!(s.select_layer(owner.0));
    assert!(s.shared.lock().stroke.is_none());
    let changed = actual(&s);
    assert_eq!(changed.document.current(), owner);
    assert_eq!(changed.history.0, before.history.0 + 2);
    assert_eq!(changed.layers[0].2, painted.layers[0].2);
    let find = |x: &Actual| x.layers.iter().position(|r| r.0 == other).unwrap();
    assert_ne!(changed.layers[find(&changed)].2, before.layers[find(&before)].2);
    s.stroke_end(vec![p[3]]);
    assert_eq!(actual(&s), changed);
    assert!(s.undo().is_some());
    let unselected = actual(&s);
    assert_eq!(unselected.document.current(), other);
    row_bytes_equal(&unselected, &changed);
    assert!(s.undo().is_some());
    row_bytes_equal(&actual(&s), &before);
    assert_eq!(g.errors(), 0);
}

// Exercise the same admitted legacy private-group state as the native
// privacy tests, but with an actual public paint owner below it and an
// unlifted pen. Grouping/copying selects its top root's real parent.
fn cross_group_copy_rows(s: &CanvasSession) -> [LayerId; 5] {
    let owner = s.shared.lock().doc.current();
    let sibling = LayerId(s.add_layer());
    s.set_color(0.7, 0.25, 0.1);
    assert!(s.fill_layer(sibling.0));
    let a = LayerId(s.add_layer());
    s.set_color(0.1, 0.2, 0.8);
    assert!(s.fill_layer(a.0));
    let b = LayerId(s.add_layer());
    s.set_color(0.2, 0.8, 0.1);
    assert!(s.fill_layer(b.0));
    let group = LayerId(s.combine_down(b.0).unwrap());
    // Imported/legacy group exclusion is an existing admitted document
    // state, not a claim of a new group privacy UI.
    assert!(s.shared.lock().doc.set_private(group, true));
    assert!(s.select_layer(owner.0));
    assert!(s.pick_layer(b.0));
    let st = s.shared.lock();
    assert_eq!(st.doc.layers().iter().map(|l| l.id).collect::<Vec<_>>(), [owner, sibling, a, b, group]);
    assert_eq!(st.doc.chosen(), [owner, b]);
    assert_eq!(st.doc.group_of(b), Some(group));
    assert!(st.doc.layer(group).unwrap().private);
    assert!(!st.doc.layer(owner).unwrap().private);
    [owner, sibling, a, b, group]
}

fn refused_group_copy(s: &CanvasSession, unchanged: impl Fn()) {
    let d = s.shared.lock().doc.clone();
    // Genuine public root within the chosen private parent's target
    // cannot be grouped or copied there, even before GPU work.
    let mut grouping = d.clone();
    assert!(grouping.group_chosen().is_none());
    assert_eq!(grouping, d);
    let mut copying = d.clone();
    assert!(copying.duplicate_chosen().is_none());
    assert_eq!(copying, d);
    assert_eq!(s.group_picked(), 0);
    unchanged();
    assert!(!s.duplicate_picked());
    unchanged();
}

// Undo of an ID-allocating command intentionally retains the highest
// issued native document watermark; compare every other actual field.
fn same_document_with_retained_ids(expected: &Document, actual: &Document) {
    let mut expected = expected.clone();
    expected.keep_ids_from(actual);
    assert_eq!(&expected, actual);
}

fn group_copy_admission_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native group/copy material custody requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let [owner, sibling, a, b, private_group] = cross_group_copy_rows(&s);
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 100_000,
        binder_share: 512,
        deposit: 340,
        mobility: 0,
        pickup: 0,
        drag: 0,
        leveling: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let activate = || {
        assert!(if palette.is_some() {
            s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
        } else {
            s.set_wet_material_settings(Some(recipe))
        })
    };
    activate();
    draw(&s, points(21., 100.));
    if curing.is_some() {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 192));
    }
    let seeded = actual(&s);
    let next = points(43., 500.);
    draw(&s, next);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0);
    assert!(s.undo().is_some());
    activate();
    let before = actual(&s);
    same_material(&before, &seeded, owner);
    assert_eq!(before.history.1, 1);
    let prior_r = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(next[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 91., y: 91., pressure: 1., ..next[2] }]);
    let waiting = queue(&s);
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    let pending = || {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        (
            (p.settings, p.tool, p.layer, p.canvas, p.version, p.pointer),
            p.samples.clone(),
            p.input.clone(),
            p.pressing,
            p.preparation.clone(),
            p.binding.clone(),
            p.refused,
            st.wet_notice.clone(),
        )
    };
    let captured = pending();
    refused_group_copy(&s, || {
        assert!(actual(&s) == before);
        assert!(pending() == captured);
        assert_eq!(queue(&s), waiting);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.wet_material_receipt(), prior_r);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
    });
    assert!(!s.stroke_lift(vec![next[3]]));
    let painted = actual(&s);
    s.shared.set_frames_take_pen(false);
    let _ = s.shared.take_lift_ended();
    assert!(!s.shared.input_waiting() && !s.shared.lift_waits());
    same_material(&painted, &reference, owner);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_eq!(painted.history.1, 0);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    // Real same-domain grouping of the public owner and sibling is
    // admitted. Its genuine edit still cancels the old unlifted Wet pen.
    assert!(s.select_layer(owner.0));
    assert!(s.pick_layer(sibling.0));
    activate();
    let before_group = actual(&s);
    let mut expected = before_group.document.clone();
    let group = expected.group_chosen().unwrap();
    let p = points(65., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    assert_eq!(s.shared.lock().wet_pending.as_ref().unwrap().layer, owner);
    assert_eq!(s.group_picked(), group.0);
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.take_wet_material_notice().is_some_and(|(why, error)| error && why.contains("cancelled")));
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let grouped = actual(&s);
    assert_eq!(grouped.document, expected);
    assert_eq!(grouped.document.current(), owner);
    assert_eq!(grouped.document.group_of(owner), Some(group));
    assert_eq!(grouped.document.group_of(sibling), Some(group));
    assert_eq!(grouped.document.group_of(b), Some(private_group));
    assert!(!grouped.document.layer(group).unwrap().private);
    assert!(grouped.document.layer(private_group).unwrap().private);
    row_bytes_equal(&grouped, &painted);
    assert_eq!(grouped.history.0, before_group.history.0 + 1);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    // Pick the whole new group with its current child, so the engine
    // must deduplicate the child and copy the two real public pixel rows.
    // A material copy remains a raster, never a second finite stock.
    assert!(s.pick_layer(group.0));
    activate();
    let before_copy = actual(&s);
    let mut expected = before_copy.document.clone();
    let pairs = expected.duplicate_chosen().unwrap();
    assert_eq!(pairs.iter().map(|r| r.0).collect::<Vec<_>>(), [owner, sibling]);
    let copy_owner = pairs[0].1;
    let copy_sibling = pairs[1].1;
    let copy_group = expected.group_of(copy_owner).unwrap();
    assert_ne!(copy_group, group);
    assert_eq!(expected.group_of(copy_sibling), Some(copy_group));
    assert_eq!(expected.current(), copy_owner);
    let p = points(76., 1500.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    assert_eq!(s.shared.lock().wet_pending.as_ref().unwrap().layer, owner);
    assert!(s.duplicate_picked());
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.take_wet_material_notice().is_some_and(|(why, error)| error && why.contains("cancelled")));
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let copied = actual(&s);
    assert_eq!(copied.document, expected);
    same_material(&copied, &painted, owner);
    for old in &before_copy.layers {
        let new = copied.layers.iter().find(|r| r.0 == old.0).unwrap();
        assert_eq!((&new.2, &new.3, &new.4), (&old.2, &old.3, &old.4));
    }
    for (from, to) in pairs {
        let original = before_copy.layers.iter().find(|r| r.0 == from).unwrap();
        let copy = copied.layers.iter().find(|r| r.0 == to).unwrap();
        assert_eq!(copy.2, original.2);
        assert!(copy.3.is_none() && copy.4.is_empty(), "copies do not mint material");
    }
    assert_eq!(copied.document.group_of(a), Some(private_group));
    assert!(copied.document.layer(private_group).unwrap().private);
    assert_eq!(copied.history.0, before_copy.history.0 + 1);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    // Restore exact source owner and picked grouping; ID allocation must
    // never run backwards even after removing the actual raster copies.
    assert!(s.undo().is_some());
    let undone = actual(&s);
    same_document_with_retained_ids(&before_copy.document, &undone.document);
    row_bytes_equal(&undone, &before_copy);
    assert!(s.redo().is_some());
    let redone = actual(&s);
    same_document_with_retained_ids(&copied.document, &redone.document);
    row_bytes_equal(&redone, &copied);
    assert!(s.undo().is_some());
    assert!(s.undo().is_some()); // pick original group
    let original_group = actual(&s);
    same_document_with_retained_ids(&grouped.document, &original_group.document);
    row_bytes_equal(&original_group, &grouped);
    assert!(s.undo().is_some()); // actual public grouping
    let original = actual(&s);
    same_document_with_retained_ids(&before_group.document, &original.document);
    row_bytes_equal(&original, &before_group);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_cross_domain_group_copy_refusal_preserves_legacy_wet_pen() {
    group_copy_admission_fixture(None, None);
}

#[test]
#[ignore = "requires actual native GPU and original local CIE source files"] // i18n: literal
fn actual_cross_domain_group_copy_refusal_preserves_aged_wet_pen_and_raster_copy() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    group_copy_admission_fixture(Some(palette), Some(CureSettings::default()));
}

#[test]
fn actual_cross_domain_group_copy_refusal_does_not_close_ordinary_pen() {
    let g = gpu().expect("native ordinary pen/group copy admission requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    crate::tests::no_streamline(&s);
    let [owner, sibling, _, _, _] = cross_group_copy_rows(&s);
    s.set_brush_size(0.19);
    s.set_color(0.9, 0.1, 0.2);
    let blank = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    refused_group_copy(&s, || {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        assert_eq!(st.doc, blank.document);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
        assert_eq!(st.revision, revision);
    });
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let painted = actual(&s);
    assert_eq!(painted.history.0, blank.history.0 + 1);
    let row = |pic: &Actual| pic.layers.iter().position(|r| r.0 == owner).unwrap();
    assert_ne!(painted.layers[row(&painted)].2, blank.layers[row(&blank)].2);

    assert!(s.select_layer(owner.0));
    assert!(s.pick_layer(sibling.0));
    let before = actual(&s);
    let mut expected = before.document.clone();
    let group = expected.group_chosen().unwrap();
    assert_eq!(s.group_picked(), group.0);
    let grouped = actual(&s);
    assert_eq!(grouped.document, expected);
    row_bytes_equal(&grouped, &before);
    assert_eq!(grouped.history.0, before.history.0 + 1);
    assert!(s.undo().is_some());
    let undone = actual(&s);
    same_document_with_retained_ids(&before.document, &undone.document);
    row_bytes_equal(&undone, &before);
    assert_eq!(g.errors(), 0);
}

fn row_copy_admission_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native row copy and material custody requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let owner = s.shared.lock().doc.current();
    let mask = LayerId(s.add_mask(owner.0).unwrap());
    assert!(s.select_layer(owner.0));
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 95_000,
        binder_share: 512,
        deposit: 340,
        mobility: 0,
        pickup: 0,
        drag: 0,
        leveling: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let activate = || {
        assert!(if palette.is_some() {
            s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
        } else {
            s.set_wet_material_settings(Some(recipe))
        })
    };
    activate();
    draw(&s, points(21., 100.));
    if curing.is_some() {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 192));
    }
    let seeded = actual(&s);
    let next = points(43., 500.);
    draw(&s, next);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0);
    assert!(s.undo().is_some());
    activate();
    let before = actual(&s);
    same_material(&before, &seeded, owner);
    assert_eq!(before.history.1, 1);
    assert_eq!(before.document.current(), owner);
    assert_eq!(before.document.mask_of(owner), Some(mask));
    let prior_r = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();

    // The actual direct API, unlike duplication of a chosen group,
    // cannot independently copy a mask or a row that no longer exists.
    let mut refused = before.document.clone();
    assert!(refused.duplicate(mask).is_none());
    assert!(refused.duplicate(LayerId(u64::MAX)).is_none());
    assert_eq!(refused, before.document);
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(next[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 91., y: 91., pressure: 1., ..next[2] }]);
    let waiting = queue(&s);
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    let pending = || {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        (
            (p.settings, p.tool, p.layer, p.canvas, p.version, p.pointer),
            p.samples.clone(),
            p.input.clone(),
            p.pressing,
            p.preparation.clone(),
            p.binding.clone(),
            p.refused,
            st.wet_notice.clone(),
        )
    };
    let captured = pending();
    for id in [mask, LayerId(u64::MAX), mask] {
        assert!(s.duplicate_layer(id.0).is_none());
        assert!(actual(&s) == before);
        assert!(pending() == captured);
        assert_eq!(queue(&s), waiting);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.wet_material_receipt(), prior_r);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
    }
    assert!(!s.stroke_lift(vec![next[3]]));
    let painted = actual(&s);
    s.shared.set_frames_take_pen(false);
    let _ = s.shared.take_lift_ended();
    assert!(!s.shared.input_waiting() && !s.shared.lift_waits());
    same_material(&painted, &reference, owner);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_eq!(painted.history.1, 0);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    // Real duplication of the owner with its mask still settles an
    // unlifted pen by the old policy, creates exactly a raster pair,
    // and retains every original chronological or legacy material byte.
    activate();
    let before_copy = actual(&s);
    let mut expected = before_copy.document.clone();
    let (copy, pairs) = expected.duplicate(owner).unwrap();
    assert_eq!(pairs.len(), 2);
    assert_eq!(pairs[0], (owner, copy));
    assert_eq!(pairs[1].0, mask);
    assert_eq!(expected.mask_of(copy), Some(pairs[1].1));
    let p = points(69., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    assert_eq!(s.shared.lock().wet_pending.as_ref().unwrap().layer, owner);
    assert_eq!(s.duplicate_layer(owner.0), Some(copy.0));
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.take_wet_material_notice().is_some_and(|(why, error)| error && why.contains("cancelled")));
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let copied = actual(&s);
    assert_eq!(copied.document, expected);
    same_material(&copied, &painted, owner);
    for (from, to) in pairs {
        let old = before_copy.layers.iter().find(|r| r.0 == from).unwrap();
        let original = copied.layers.iter().find(|r| r.0 == from).unwrap();
        let copy = copied.layers.iter().find(|r| r.0 == to).unwrap();
        assert_eq!((&original.2, &original.3, &original.4), (&old.2, &old.3, &old.4));
        assert_eq!(copy.2, old.2);
        assert!(copy.3.is_none() && copy.4.is_empty());
    }
    assert_eq!(copied.history.0, before_copy.history.0 + 1);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    assert!(s.undo().is_some());
    let undone = actual(&s);
    same_document_with_retained_ids(&before_copy.document, &undone.document);
    row_bytes_equal(&undone, &before_copy);
    assert!(s.redo().is_some());
    let redone = actual(&s);
    same_document_with_retained_ids(&copied.document, &redone.document);
    row_bytes_equal(&redone, &copied);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_direct_row_copy_refusal_preserves_legacy_wet_pen() {
    row_copy_admission_fixture(None, None);
}

#[test]
#[ignore = "requires actual native GPU and original local CIE source files"] // i18n: literal
fn actual_direct_row_copy_refusal_preserves_aged_wet_pen_and_masked_raster_copy() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    row_copy_admission_fixture(Some(palette), Some(CureSettings::default()));
}

#[test]
fn actual_direct_row_copy_refusal_does_not_close_ordinary_pen() {
    let g = gpu().expect("native ordinary pen and direct row copy requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let owner = s.shared.lock().doc.current();
    let mask = LayerId(s.add_mask(owner.0).unwrap());
    assert!(s.select_layer(owner.0));
    crate::tests::no_streamline(&s);
    s.set_brush_size(0.19);
    s.set_color(0.9, 0.1, 0.2);
    let blank = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    for id in [mask, LayerId(u64::MAX)] {
        assert!(s.duplicate_layer(id.0).is_none());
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
    let find = |a: &Actual, id: LayerId| a.layers.iter().position(|r| r.0 == id).unwrap();
    assert_ne!(painted.layers[find(&painted, owner)].2, blank.layers[find(&blank, owner)].2);
    assert_eq!(painted.layers[find(&painted, mask)].2, blank.layers[find(&blank, mask)].2);
    // A real direct duplicate keeps the completed ordinary stroke
    // and allocates its own independent undoable raster pair.
    let mut expected = painted.document.clone();
    let (copy, pairs) = expected.duplicate(owner).unwrap();
    assert_eq!(s.duplicate_layer(owner.0), Some(copy.0));
    let copied = actual(&s);
    assert_eq!(copied.document, expected);
    assert_eq!(copied.history.0, painted.history.0 + 1);
    for (from, to) in pairs {
        assert_eq!(copied.layers[find(&copied, to)].2, painted.layers[find(&painted, from)].2);
    }
    assert!(s.undo().is_some());
    let undone = actual(&s);
    same_document_with_retained_ids(&painted.document, &undone.document);
    row_bytes_equal(&undone, &painted);
    assert_eq!(g.errors(), 0);
}

// Construct an admitted legacy private lower group and a public paint
// owner above it. The engine refuses silently suppressing that public
// row inside the lower group, but can later make a new mixed group.
fn combine_ungroup_rows(s: &CanvasSession) -> [LayerId; 5] {
    let a = s.shared.lock().doc.current();
    s.set_color(0.7, 0.23, 0.1);
    assert!(s.fill_layer(a.0));
    let b = LayerId(s.add_layer());
    s.set_color(0.1, 0.6, 0.8);
    assert!(s.fill_layer(b.0));
    let mask = LayerId(s.add_mask(b.0).unwrap());
    let group = LayerId(s.combine_down(b.0).unwrap());
    assert!(s.shared.lock().doc.set_private(group, true));
    assert!(s.select_layer(group.0));
    let owner = LayerId(s.add_layer());
    let st = s.shared.lock();
    assert_eq!(st.doc.layers().iter().map(|l| l.id).collect::<Vec<_>>(), [a, b, mask, group, owner]);
    assert_eq!(st.doc.below(owner), Some(group));
    assert_eq!(st.doc.group_of(owner), None);
    assert_eq!(st.doc.mask_of(b), Some(mask));
    assert!(st.doc.layer(group).unwrap().private);
    assert!(!st.doc.layer(a).unwrap().private && !st.doc.layer(b).unwrap().private);
    assert!(!st.doc.layer(owner).unwrap().private);
    [owner, a, b, mask, group]
}

fn refused_combine_ungroup(s: &CanvasSession, ids: [LayerId; 5], unchanged: impl Fn()) {
    let [owner, bottom, _, mask, _] = ids;
    let before = s.shared.lock().doc.clone();
    for id in [owner, bottom, mask, LayerId(u64::MAX)] {
        let mut trial = before.clone();
        assert!(trial.combine_down(id).is_none());
        assert_eq!(trial, before);
        assert!(s.combine_down(id.0).is_none());
        unchanged();
    }
    for id in [owner, bottom, mask, LayerId(u64::MAX)] {
        let mut trial = before.clone();
        assert!(!trial.ungroup(id));
        assert_eq!(trial, before);
        assert!(!s.ungroup(id.0));
        unchanged();
    }
}

fn combine_ungroup_admission_fixture(
    palette: Option<Arc<crate::spectral_palette::Palette>>,
    curing: Option<CureSettings>,
) {
    let g = gpu().expect("native combine and ungroup material custody requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let rows = combine_ungroup_rows(&s);
    let [owner, a, b, mask, private_group] = rows;
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 100_000,
        binder_share: 512,
        deposit: 340,
        mobility: 0,
        pickup: 0,
        drag: 0,
        leveling: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let activate = || {
        assert!(if palette.is_some() {
            s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
        } else {
            s.set_wet_material_settings(Some(recipe))
        })
    };
    activate();
    draw(&s, points(21., 100.));
    if curing.is_some() {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 192));
    }
    let seeded = actual(&s);
    let next = points(43., 500.);
    draw(&s, next);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0);
    assert!(s.undo().is_some());
    activate();
    let before = actual(&s);
    same_material(&before, &seeded, owner);
    assert_eq!(before.history.1, 1);
    let prior_r = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(next[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 91., y: 91., pressure: 1., ..next[2] }]);
    let waiting = queue(&s);
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    let pending = || {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        (
            (p.settings, p.tool, p.layer, p.canvas, p.version, p.pointer),
            p.samples.clone(),
            p.input.clone(),
            p.pressing,
            p.preparation.clone(),
            p.binding.clone(),
            p.refused,
            st.wet_notice.clone(),
        )
    };
    let captured = pending();
    refused_combine_ungroup(&s, rows, || {
        assert!(actual(&s) == before);
        assert!(pending() == captured);
        assert_eq!(queue(&s), waiting);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.wet_material_receipt(), prior_r);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
    });
    assert!(!s.stroke_lift(vec![next[3]]));
    let painted = actual(&s);
    s.shared.set_frames_take_pen(false);
    let _ = s.shared.take_lift_ended();
    assert!(!s.shared.input_waiting() && !s.shared.lift_waits());
    same_material(&painted, &reference, owner);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_eq!(painted.history.1, 0);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    let public = s.time_lapse_frame(32).unwrap();
    let visible = composite(&s);

    // A real ungroup transfers inherited privacy to the two actual
    // paint roots and keeps the mask attached. As a genuine edit it
    // still cancels another open Wet pen under the old policy.
    activate();
    let before_ungroup = actual(&s);
    let mut expected = before_ungroup.document.clone();
    assert!(expected.ungroup(private_group));
    let p = points(66., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    assert_eq!(s.shared.lock().wet_pending.as_ref().unwrap().layer, owner);
    assert!(s.ungroup(private_group.0));
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.take_wet_material_notice().is_some_and(|(why, error)| error && why.contains("cancelled")));
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let ungrouped = actual(&s);
    assert_eq!(ungrouped.document, expected);
    assert!(ungrouped.document.layer(private_group).is_none());
    assert!(ungrouped.document.layer(a).unwrap().private && ungrouped.document.layer(b).unwrap().private);
    assert!(!ungrouped.document.layer(mask).unwrap().private && !ungrouped.document.layer(owner).unwrap().private);
    assert_eq!(ungrouped.document.mask_of(b), Some(mask));
    assert_eq!(ungrouped.document.current(), owner);
    assert_eq!(ungrouped.history.0, before_ungroup.history.0 + 1);
    row_bytes_equal(&ungrouped, &painted);
    assert_eq!(s.time_lapse_frame(32).unwrap(), public);
    assert_eq!(composite(&s), visible);

    // Combining the public owner with the now independently private
    // paint below it is legitimate: a new public parent keeps each
    // root's existing privacy. Exercise the real admitted action too.
    activate();
    let before_combine = actual(&s);
    let mut expected = before_combine.document.clone();
    let group = expected.combine_down(owner).unwrap();
    let p = points(76., 1500.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    assert_eq!(s.shared.lock().wet_pending.as_ref().unwrap().layer, owner);
    assert_eq!(s.combine_down(owner.0), Some(group.0));
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.take_wet_material_notice().is_some_and(|(why, error)| error && why.contains("cancelled")));
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let combined = actual(&s);
    assert_eq!(combined.document, expected);
    assert_eq!(combined.document.group_of(owner), Some(group));
    assert_eq!(combined.document.group_of(b), Some(group));
    assert_eq!(combined.document.mask_of(b), Some(mask));
    assert!(!combined.document.layer(group).unwrap().private);
    assert!(combined.document.layer(b).unwrap().private);
    assert!(!combined.document.layer(owner).unwrap().private);
    assert_eq!(combined.history.0, before_combine.history.0 + 1);
    row_bytes_equal(&combined, &painted);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    assert_eq!(s.time_lapse_frame(32).unwrap(), public);
    assert_eq!(composite(&s), visible);

    // Both real structural operations are independent steps. Undo
    // and redo must carry the old privacy marker, current paint owner,
    // exact native material/visible rows and unchanged public output.
    for expected in [&ungrouped, &painted] {
        assert!(s.undo().is_some());
        let undone = actual(&s);
        same_document_with_retained_ids(&expected.document, &undone.document);
        row_bytes_equal(&undone, expected);
        assert_eq!(s.time_lapse_frame(32).unwrap(), public);
        assert_eq!(composite(&s), visible);
    }
    for expected in [&ungrouped, &combined] {
        assert!(s.redo().is_some());
        let redone = actual(&s);
        same_document_with_retained_ids(&expected.document, &redone.document);
        row_bytes_equal(&redone, expected);
        assert_eq!(s.time_lapse_frame(32).unwrap(), public);
        assert_eq!(composite(&s), visible);
    }
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_combine_ungroup_refusal_preserves_legacy_wet_pen() {
    combine_ungroup_admission_fixture(None, None);
}

#[test]
#[ignore = "requires actual native GPU and original local CIE source files"] // i18n: literal
fn actual_combine_ungroup_refusal_preserves_aged_wet_pen_and_privacy() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    combine_ungroup_admission_fixture(Some(palette), Some(CureSettings::default()));
}

#[test]
fn actual_combine_ungroup_refusal_does_not_close_ordinary_pen() {
    let g = gpu().expect("native ordinary pen and combine/ungroup requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let rows = combine_ungroup_rows(&s);
    let [owner, _, _, _, group] = rows;
    crate::tests::no_streamline(&s);
    s.set_brush_size(0.19);
    s.set_color(0.9, 0.1, 0.2);
    let blank = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    refused_combine_ungroup(&s, rows, || {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        assert_eq!(st.doc, blank.document);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
        assert_eq!(st.revision, revision);
    });
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let painted = actual(&s);
    assert_eq!(painted.history.0, blank.history.0 + 1);
    let find = |p: &Actual| p.layers.iter().position(|r| r.0 == owner).unwrap();
    assert_ne!(painted.layers[find(&painted)].2, blank.layers[find(&blank)].2);

    // A genuine structural edit still closes a real unlifted ordinary
    // stroke, recording the ink and then the actual group edit.
    let p = points(66., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1], p[2]]);
    assert!(s.shared.lock().stroke.is_some());
    let mut expected = painted.document.clone();
    assert!(expected.ungroup(group));
    assert!(s.ungroup(group.0));
    assert!(s.shared.lock().stroke.is_none());
    let ungrouped = actual(&s);
    assert_eq!(ungrouped.document, expected);
    assert_eq!(ungrouped.history.0, painted.history.0 + 2);
    assert_ne!(ungrouped.layers[find(&ungrouped)].2, painted.layers[find(&painted)].2);
    s.stroke_end(vec![p[3]]);
    assert_eq!(actual(&s), ungrouped);
    assert!(s.undo().is_some());
    let undone = actual(&s);
    assert_eq!(undone.document, painted.document);
    row_bytes_equal(&undone, &ungrouped);
    assert!(s.undo().is_some());
    row_bytes_equal(&actual(&s), &painted);
    assert_eq!(g.errors(), 0);
}

fn references(d: &Document) -> Vec<LayerId> {
    d.layers().iter().filter_map(|l| l.reference.then_some(l.id)).collect()
}

fn reference_rows(s: &CanvasSession) -> [LayerId; 3] {
    let a = s.shared.lock().doc.current();
    s.set_color(0.8, 0.1, 0.2);
    assert!(s.fill_layer(a.0));
    let b = LayerId(s.add_layer());
    s.set_color(0.1, 0.7, 0.3);
    assert!(s.fill_layer(b.0));
    let owner = LayerId(s.add_layer());
    assert!(s.set_layer_reference(a.0, true));
    let st = s.shared.lock();
    assert_eq!(st.doc.current(), owner);
    assert_eq!(references(&st.doc), [a]);
    [owner, a, b]
}

fn reference_admission_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native reference layer and material custody requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let [owner, a, b] = reference_rows(&s);
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 100_000,
        binder_share: 512,
        deposit: 340,
        mobility: 0,
        pickup: 0,
        drag: 0,
        leveling: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let activate = || {
        assert!(if palette.is_some() {
            s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
        } else {
            s.set_wet_material_settings(Some(recipe))
        })
    };
    activate();
    draw(&s, points(21., 100.));
    if curing.is_some() {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 192));
    }
    let seeded = actual(&s);
    let next = points(43., 500.);
    draw(&s, next);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0);
    assert!(s.undo().is_some());
    activate();
    let before = actual(&s);
    same_material(&before, &seeded, owner);
    assert_eq!(before.history.1, 1);
    assert_eq!(references(&before.document), [a]);
    let mut same = before.document.clone();
    assert!(same.set_reference(a, true));
    assert_eq!(same, before.document);
    assert!(!same.set_reference(LayerId(u64::MAX), false));
    assert_eq!(same, before.document);
    let prior_r = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    let pending = || {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        (
            (p.settings, p.tool, p.layer, p.canvas, p.version, p.pointer),
            p.samples.clone(),
            p.input.clone(),
            p.pressing,
            p.preparation.clone(),
            p.binding.clone(),
            p.refused,
            st.wet_notice.clone(),
        )
    };
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(next[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 91., y: 91., pressure: 1., ..next[2] }]);
    let waiting = queue(&s);
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    let captured = pending();
    let unchanged = || {
        assert!(actual(&s) == before);
        assert!(pending() == captured);
        assert_eq!(queue(&s), waiting);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.wet_material_receipt(), prior_r);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
    };
    assert!(s.set_layer_reference(a.0, true));
    unchanged();
    assert!(!s.set_layer_reference(u64::MAX, false));
    unchanged();
    assert!(!s.set_layer_reference(u64::MAX, true));
    unchanged();
    assert!(s.set_layer_reference(a.0, true));
    unchanged();
    assert!(!s.stroke_lift(vec![next[3]]));
    let painted = actual(&s);
    s.shared.set_frames_take_pen(false);
    let _ = s.shared.take_lift_ended();
    assert!(!s.shared.input_waiting() && !s.shared.lift_waits());
    same_material(&painted, &reference, owner);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_eq!(painted.history.1, 0);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    // Turning off reference with a valid but unmarked row is NOT a
    // no-op while another row is marked. The exact engine clears the
    // other row; preserve this real edit and original pen policy.
    activate();
    let before_clear = actual(&s);
    let mut expected = before_clear.document.clone();
    assert!(!expected.layer(owner).unwrap().reference);
    assert!(expected.set_reference(owner, false));
    assert!(references(&expected).is_empty());
    let p = points(66., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    assert_eq!(s.shared.lock().wet_pending.as_ref().unwrap().layer, owner);
    assert!(s.set_layer_reference(owner.0, false));
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.take_wet_material_notice().is_some_and(|(why, error)| error && why.contains("cancelled")));
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let cleared = actual(&s);
    assert_eq!(cleared.document, expected);
    row_bytes_equal(&cleared, &painted);
    assert_eq!(cleared.history.0, before_clear.history.0 + 1);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    // With no row marked, Off on either valid row succeeds without
    // any pen boundary. Then a genuine new reference must still take
    // one separate step, cancelling the real old unlifted pen.
    activate();
    let before_mark = actual(&s);
    let p = points(76., 1500.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let captured = pending();
    for id in [a, owner, b] {
        assert!(s.set_layer_reference(id.0, false));
        assert!(actual(&s) == before_mark);
        assert!(pending() == captured);
    }
    let mut expected = before_mark.document.clone();
    assert!(expected.set_reference(b, true));
    assert!(s.set_layer_reference(b.0, true));
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.take_wet_material_notice().is_some_and(|(why, error)| error && why.contains("cancelled")));
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let marked = actual(&s);
    assert_eq!(marked.document, expected);
    assert_eq!(references(&marked.document), [b]);
    row_bytes_equal(&marked, &painted);
    assert_eq!(marked.history.0, before_mark.history.0 + 1);

    // Turning on a different row replaces the old real reference;
    // nothing is inferred from the addressed row alone.
    let mut expected = marked.document.clone();
    assert!(expected.set_reference(a, true));
    assert!(s.set_layer_reference(a.0, true));
    let switched = actual(&s);
    assert_eq!(switched.document, expected);
    assert_eq!(references(&switched.document), [a]);
    row_bytes_equal(&switched, &painted);
    assert_eq!(switched.history.0, marked.history.0 + 1);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    for expected in [&marked, &cleared, &painted] {
        assert!(s.undo().is_some());
        let undone = actual(&s);
        assert_eq!(undone.document, expected.document);
        row_bytes_equal(&undone, expected);
    }
    for expected in [&cleared, &marked, &switched] {
        assert!(s.redo().is_some());
        let redone = actual(&s);
        assert_eq!(redone.document, expected.document);
        row_bytes_equal(&redone, expected);
    }
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_reference_noop_and_missing_preserve_legacy_wet_pen() {
    reference_admission_fixture(None, None);
}

#[test]
#[ignore = "requires actual native GPU and original local CIE source files"] // i18n: literal
fn actual_reference_noop_and_missing_preserve_aged_wet_pen() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    reference_admission_fixture(Some(palette), Some(CureSettings::default()));
}

#[test]
fn actual_reference_noop_and_missing_do_not_close_ordinary_pen() {
    let g = gpu().expect("native ordinary pen with reference layer admission requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let [owner, a, b] = reference_rows(&s);
    crate::tests::no_streamline(&s);
    s.set_brush_size(0.19);
    s.set_color(0.9, 0.1, 0.2);
    let blank = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    for (id, on, result) in [(a.0, true, true), (u64::MAX, true, false), (a.0, true, true)] {
        assert_eq!(s.set_layer_reference(id, on), result);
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
    let find = |p: &Actual| p.layers.iter().position(|r| r.0 == owner).unwrap();
    assert_ne!(painted.layers[find(&painted)].2, blank.layers[find(&blank)].2);
    assert_eq!(references(&painted.document), [a]);

    // A genuine reference switch still closes the real ordinary ink
    // and then records its own separate metadata edit.
    let p = points(66., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1], p[2]]);
    assert!(s.shared.lock().stroke.is_some());
    let mut expected = painted.document.clone();
    assert!(expected.set_reference(b, true));
    assert!(s.set_layer_reference(b.0, true));
    assert!(s.shared.lock().stroke.is_none());
    let switched = actual(&s);
    assert_eq!(switched.document, expected);
    assert_eq!(switched.history.0, painted.history.0 + 2);
    assert_ne!(switched.layers[find(&switched)].2, painted.layers[find(&painted)].2);
    s.stroke_end(vec![p[3]]);
    assert_eq!(actual(&s), switched);
    assert!(s.undo().is_some());
    let undone = actual(&s);
    assert_eq!(undone.document, painted.document);
    row_bytes_equal(&undone, &switched);
    assert!(s.undo().is_some());
    row_bytes_equal(&actual(&s), &painted);
    assert_eq!(g.errors(), 0);
}

fn invalid_opacity_calls(s: &CanvasSession, owner: LayerId, unchanged: impl Fn()) {
    let before = s.shared.lock().doc.clone();
    for (id, value) in [(owner, f32::NAN), (owner, f32::INFINITY), (owner, f32::NEG_INFINITY), (LayerId(u64::MAX), 0.5)]
    {
        let mut trial = before.clone();
        assert!(!trial.set_opacity(id, value));
        assert_eq!(trial, before);
        for done in [false, true] {
            assert!(!s.set_layer_opacity(id.0, value, done));
            unchanged();
        }
    }
}

fn opacity_admission_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native invalid opacity and material custody requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let owner = s.shared.lock().doc.current();
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 100_000,
        binder_share: 512,
        deposit: 340,
        mobility: 0,
        pickup: 0,
        drag: 0,
        leveling: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let activate = || {
        assert!(if palette.is_some() {
            s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
        } else {
            s.set_wet_material_settings(Some(recipe))
        })
    };
    activate();
    draw(&s, points(21., 100.));
    if curing.is_some() {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 192));
    }
    let seeded = actual(&s);
    let next = points(43., 500.);
    draw(&s, next);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0);
    assert!(s.undo().is_some());
    activate();
    let before = actual(&s);
    same_material(&before, &seeded, owner);
    assert_eq!(before.history.1, 1);
    assert_eq!(before.document.layer(owner).unwrap().opacity, 1.0);
    let prior_r = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(next[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 91., y: 91., pressure: 1., ..next[2] }]);
    let waiting = queue(&s);
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    let pending = || {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        (
            (p.settings, p.tool, p.layer, p.canvas, p.version, p.pointer),
            p.samples.clone(),
            p.input.clone(),
            p.pressing,
            p.preparation.clone(),
            p.binding.clone(),
            p.refused,
            st.wet_notice.clone(),
        )
    };
    let captured = pending();
    invalid_opacity_calls(&s, owner, || {
        assert!(actual(&s) == before);
        assert!(pending() == captured);
        assert_eq!(queue(&s), waiting);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.wet_material_receipt(), prior_r);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
    });
    assert!(!s.stroke_lift(vec![next[3]]));
    let painted = actual(&s);
    s.shared.set_frames_take_pen(false);
    let _ = s.shared.take_lift_ended();
    assert!(!s.shared.input_waiting() && !s.shared.lift_waits());
    same_material(&painted, &reference, owner);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_eq!(painted.history.1, 0);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    // Genuine live opacity still cancels an unlifted Wet pen.
    // Invalid updates must not touch either that held material or the
    // actual ongoing slider movement; identical done=true completes
    // the valid slider, as it did before.
    activate();
    let before_slider = actual(&s);
    let p = points(66., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    assert_eq!(s.shared.lock().wet_pending.as_ref().unwrap().layer, owner);
    assert!(s.set_layer_opacity(owner.0, 0.63, false));
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.take_wet_material_notice().is_some_and(|(why, error)| error && why.contains("cancelled")));
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let slider = || {
        let st = s.shared.lock();
        (
            st.doc.clone(),
            st.pending_doc.clone(),
            st.pending_name.clone(),
            st.canvas.as_ref().unwrap().history_at(),
            st.revision,
        )
    };
    let active = slider();
    assert_eq!(active.0.layer(owner).unwrap().opacity, 0.63);
    assert_eq!(active.1.as_ref(), Some(&before_slider.document));
    assert_eq!(active.3, before_slider.history);
    invalid_opacity_calls(&s, owner, || assert_eq!(slider(), active));
    assert!(s.set_layer_opacity(owner.0, 0.63, true));
    assert!(slider().1.is_none());
    let changed = actual(&s);
    assert_eq!(changed.document.layer(owner).unwrap().opacity, 0.63);
    assert_eq!(changed.history.0, before_slider.history.0 + 1);
    row_bytes_equal(&changed, &painted);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    assert!(s.undo().is_some());
    let undone = actual(&s);
    assert_eq!(undone.document, before_slider.document);
    row_bytes_equal(&undone, &painted);
    assert!(s.redo().is_some());
    let redone = actual(&s);
    assert_eq!(redone.document, changed.document);
    row_bytes_equal(&redone, &changed);

    // Finite values outside the range still take the old clamp path,
    // including a same/clamped-value release of a real movement.
    assert!(s.set_layer_opacity(owner.0, -2.0, false));
    assert_eq!(slider().0.layer(owner).unwrap().opacity, 0.0);
    assert!(s.set_layer_opacity(owner.0, -1.0, true));
    let zero = actual(&s);
    assert_eq!(zero.document.layer(owner).unwrap().opacity, 0.0);
    assert_eq!(zero.history.0, changed.history.0 + 1);
    row_bytes_equal(&zero, &painted);
    assert!(s.set_layer_opacity(owner.0, 2.0, true));
    let full = actual(&s);
    assert_eq!(full.document.layer(owner).unwrap().opacity, 1.0);
    row_bytes_equal(&full, &painted);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_invalid_opacity_preserves_legacy_wet_pen_and_slider_completion() {
    opacity_admission_fixture(None, None);
}

#[test]
#[ignore = "requires actual native GPU and original local CIE source files"] // i18n: literal
fn actual_invalid_opacity_preserves_aged_wet_pen_and_slider_completion() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    opacity_admission_fixture(Some(palette), Some(CureSettings::default()));
}

#[test]
fn actual_invalid_opacity_does_not_close_ordinary_pen_or_unrelated_blend() {
    let g = gpu().expect("native ordinary pen and opacity refusal requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let owner = s.shared.lock().doc.current();
    crate::tests::no_streamline(&s);
    s.set_brush_size(0.19);
    s.set_color(0.9, 0.1, 0.2);
    let blank = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    invalid_opacity_calls(&s, owner, || {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        assert_eq!(st.doc, blank.document);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
        assert_eq!(st.revision, revision);
    });
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let painted = actual(&s);
    assert_eq!(painted.history.0, blank.history.0 + 1);
    assert_ne!(painted.layers[0].2, blank.layers[0].2);

    // An invalid opacity command is not authority to commit another
    // real open slider, which is a distinct path from a dry pen.
    assert!(s.preview_layer_blend(owner.0, BlendMode::Multiply.id()));
    let slider = || {
        let st = s.shared.lock();
        (
            st.doc.clone(),
            st.pending_doc.clone(),
            st.pending_name.clone(),
            st.canvas.as_ref().unwrap().history_at(),
            st.revision,
        )
    };
    let blend = slider();
    assert_eq!(blend.1.as_ref(), Some(&painted.document));
    assert_eq!(blend.2.as_deref(), Some(crate::layers::BLEND_MODE_STEP));
    invalid_opacity_calls(&s, owner, || assert_eq!(slider(), blend));
    assert!(s.finish_layer_blend());
    let blended = actual(&s);
    assert_eq!(blended.history.0, painted.history.0 + 1);
    assert_eq!(blended.layers[0].2, painted.layers[0].2);

    // Valid opacity movement still closes ordinary ink before its own
    // coalesced edit. Lifting the same value completes exactly once.
    let p = points(66., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1], p[2]]);
    assert!(s.shared.lock().stroke.is_some());
    assert!(s.set_layer_opacity(owner.0, 0.4, false));
    assert!(s.shared.lock().stroke.is_none());
    let active = slider();
    invalid_opacity_calls(&s, owner, || assert_eq!(slider(), active));
    assert!(s.set_layer_opacity(owner.0, 0.4, true));
    let changed = actual(&s);
    assert_eq!(changed.history.0, blended.history.0 + 2);
    assert_eq!(changed.document.layer(owner).unwrap().opacity, 0.4);
    assert_ne!(changed.layers[0].2, blended.layers[0].2);
    s.stroke_end(vec![p[3]]);
    assert_eq!(actual(&s), changed);
    assert!(s.undo().is_some());
    let undone = actual(&s);
    assert_eq!(undone.document, blended.document);
    row_bytes_equal(&undone, &changed);
    assert!(s.undo().is_some());
    row_bytes_equal(&actual(&s), &blended);
    assert_eq!(g.errors(), 0);
}

const FIRST_FIXTURE_MARK: &str = "org.example.mark0";
const EXTRA_FIXTURE_MARK: &str = "org.example.extra";

fn full_label_row(s: &CanvasSession) -> LayerId {
    use menrva_engine::document::MOST_MARKS;
    let owner = s.shared.lock().doc.current();
    for i in 0..MOST_MARKS {
        assert!(s.set_layer_mark(&format!("org.example.mark{i}"), owner.0, (i + 1) as i64));
    }
    let st = s.shared.lock();
    assert_eq!(st.doc.layer(owner).unwrap().marks.len(), MOST_MARKS);
    assert_eq!(st.doc.layer(owner).unwrap().mark(FIRST_FIXTURE_MARK), 1);
    owner
}

fn refused_label_calls(s: &CanvasSession, owner: LayerId, unchanged: impl Fn()) {
    let too_long = "é".repeat(129);
    let before = s.shared.lock().doc.clone();
    for (id, key, number) in [
        (owner, FIRST_FIXTURE_MARK, 1),
        (owner, EXTRA_FIXTURE_MARK, 3),
        (owner, EXTRA_FIXTURE_MARK, 0),
        (owner, "", 1),
        (owner, too_long.as_str(), 1),
        (LayerId(u64::MAX), FIRST_FIXTURE_MARK, 2),
        (owner, FIRST_FIXTURE_MARK, 1),
    ] {
        let mut trial = before.clone();
        assert!(!trial.can_set_mark(id, key, number));
        assert!(!trial.set_mark(id, key, number));
        assert_eq!(trial, before);
        assert!(!s.set_layer_mark(key, id.0, number));
        unchanged();
    }
}

fn label_admission_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native plugin label and material custody requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let owner = full_label_row(&s);
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 100_000,
        binder_share: 512,
        deposit: 340,
        mobility: 0,
        pickup: 0,
        drag: 0,
        leveling: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let activate = || {
        assert!(if palette.is_some() {
            s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
        } else {
            s.set_wet_material_settings(Some(recipe))
        })
    };
    activate();
    draw(&s, points(21., 100.));
    if curing.is_some() {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 192));
    }
    let seeded = actual(&s);
    let next = points(43., 500.);
    draw(&s, next);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0);
    assert!(s.undo().is_some());
    activate();
    let before = actual(&s);
    same_material(&before, &seeded, owner);
    assert_eq!(before.history.1, 1);
    let prior_r = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(next[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 91., y: 91., pressure: 1., ..next[2] }]);
    let waiting = queue(&s);
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    let pending = || {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        (
            (p.settings, p.tool, p.layer, p.canvas, p.version, p.pointer),
            p.samples.clone(),
            p.input.clone(),
            p.pressing,
            p.preparation.clone(),
            p.binding.clone(),
            p.refused,
            st.wet_notice.clone(),
        )
    };
    let captured = pending();
    refused_label_calls(&s, owner, || {
        assert!(actual(&s) == before);
        assert!(pending() == captured);
        assert_eq!(queue(&s), waiting);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.wet_material_receipt(), prior_r);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
    });
    assert!(!s.stroke_lift(vec![next[3]]));
    let painted = actual(&s);
    s.shared.set_frames_take_pen(false);
    let _ = s.shared.take_lift_ended();
    assert!(!s.shared.input_waiting() && !s.shared.lift_waits());
    same_material(&painted, &reference, owner);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_eq!(painted.history.1, 0);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    // An already-owned mark can truly change even at capacity.
    // This genuine metadata edit keeps the existing open-Wet
    // cancellation policy and the original store.
    activate();
    let before_label = actual(&s);
    let mut expected = before_label.document.clone();
    assert!(expected.set_mark(owner, FIRST_FIXTURE_MARK, -7));
    let p = points(66., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    assert_eq!(s.shared.lock().wet_pending.as_ref().unwrap().layer, owner);
    assert!(s.set_layer_mark(FIRST_FIXTURE_MARK, owner.0, -7));
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.take_wet_material_notice().is_some_and(|(why, error)| error && why.contains("cancelled")));
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let changed = actual(&s);
    assert_eq!(changed.document, expected);
    assert_eq!(changed.history.0, before_label.history.0 + 1);
    assert_eq!(s.layer_mark(FIRST_FIXTURE_MARK, owner.0), -7);
    row_bytes_equal(&changed, &painted);

    // Removing one real label creates precisely one free slot. A new
    // owner is admitted then. Each real action is a separate undo
    // step; refused repeats do not modify the existing raster/stock.
    let mut expected = changed.document.clone();
    assert!(expected.set_mark(owner, FIRST_FIXTURE_MARK, 0));
    assert!(s.set_layer_mark(FIRST_FIXTURE_MARK, owner.0, 0));
    let removed = actual(&s);
    assert_eq!(removed.document, expected);
    assert_eq!(removed.history.0, changed.history.0 + 1);
    assert!(!s.set_layer_mark(FIRST_FIXTURE_MARK, owner.0, 0));
    assert!(actual(&s) == removed);
    assert!(expected.set_mark(owner, EXTRA_FIXTURE_MARK, 3));
    assert!(s.set_layer_mark(EXTRA_FIXTURE_MARK, owner.0, 3));
    let added = actual(&s);
    assert_eq!(added.document, expected);
    assert_eq!(added.history.0, removed.history.0 + 1);
    assert_eq!(s.layer_mark(EXTRA_FIXTURE_MARK, owner.0), 3);
    row_bytes_equal(&added, &painted);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    for expected in [&removed, &changed, &painted] {
        assert!(s.undo().is_some());
        let undone = actual(&s);
        assert_eq!(undone.document, expected.document);
        row_bytes_equal(&undone, expected);
    }
    for expected in [&changed, &removed, &added] {
        assert!(s.redo().is_some());
        let redone = actual(&s);
        assert_eq!(redone.document, expected.document);
        row_bytes_equal(&redone, expected);
    }
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_label_refusal_preserves_legacy_wet_pen_and_mark_capacity() {
    label_admission_fixture(None, None);
}

#[test]
#[ignore = "requires actual native GPU and original local CIE source files"] // i18n: literal
fn actual_label_refusal_preserves_aged_wet_pen_and_mark_capacity() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    label_admission_fixture(Some(palette), Some(CureSettings::default()));
}

#[test]
fn actual_label_refusal_does_not_close_ordinary_pen() {
    let g = gpu().expect("native ordinary pen with plugin label admission requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let owner = full_label_row(&s);
    crate::tests::no_streamline(&s);
    s.set_brush_size(0.19);
    s.set_color(0.9, 0.1, 0.2);
    let blank = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    refused_label_calls(&s, owner, || {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        assert_eq!(st.doc, blank.document);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
        assert_eq!(st.revision, revision);
    });
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let painted = actual(&s);
    assert_eq!(painted.history.0, blank.history.0 + 1);
    assert_ne!(painted.layers[0].2, blank.layers[0].2);

    // A genuine mark update still closes actual ordinary ink, then
    // makes one independent metadata/history change as before.
    let p = points(66., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1], p[2]]);
    assert!(s.shared.lock().stroke.is_some());
    let mut expected = painted.document.clone();
    assert!(expected.set_mark(owner, FIRST_FIXTURE_MARK, -7));
    assert!(s.set_layer_mark(FIRST_FIXTURE_MARK, owner.0, -7));
    assert!(s.shared.lock().stroke.is_none());
    let changed = actual(&s);
    assert_eq!(changed.document, expected);
    assert_eq!(changed.history.0, painted.history.0 + 2);
    assert_ne!(changed.layers[0].2, painted.layers[0].2);
    s.stroke_end(vec![p[3]]);
    assert_eq!(actual(&s), changed);
    assert!(s.undo().is_some());
    let undone = actual(&s);
    assert_eq!(undone.document, painted.document);
    row_bytes_equal(&undone, &changed);
    assert!(s.undo().is_some());
    row_bytes_equal(&actual(&s), &painted);
    assert_eq!(g.errors(), 0);
}

fn fixture_text_info(text: &str) -> crate::TextInfo {
    use crate::{TextAlignment, TextInfo};
    TextInfo {
        text: text.to_owned(),
        font: "sans-serif".to_owned(),
        style: "Regular".to_owned(), // i18n: literal
        size: 20.0,
        kerning: 0.0,
        tracking: 0.0,
        leading: 0.0,
        baseline: 0.0,
        opacity: 1.0,
        align: TextAlignment::Left,
        underline: false,
        outline: false,
        vertical: false,
        all_caps: false,
        r: 1.0,
        g: 0.0,
        b: 0.0,
        x: 2.0,
        y: 2.0,
        width: 0.0,
        runs: Vec::new(),
    }
}

fn rasterize_rows(s: &CanvasSession) -> [LayerId; 3] {
    use menrva_engine::document::LayerFilter;
    let owner = s.shared.lock().doc.current();
    let text = LayerId(s.text_begin(None, fixture_text_info("R")).unwrap());
    // Actual host text-pixel upload, deterministic premultiplied image
    // receipt, independent of system font availability in tests.
    let mut rgba = vec![0; 96 * 96 * 4];
    for y in 3..15 {
        for x in 4..17 {
            let at = (y * 96 + x) * 4;
            rgba[at..at + 4].copy_from_slice(&[255, 0, 0, 255]);
        }
    }
    assert!(s.put_text_pixels(rgba.clone()));
    s.text_end(true);
    // A valid persisted filter-only row whose plugin is unavailable.
    // It is drawn_from_data, but Document::rasterize does not remove
    // a filter. Use the real documented metadata owner constructor.
    let filter = s
        .change(crate::message!("new layer"), |d| {
            Some(d.add_filter_layer(LayerFilter::new("org.example.fixture.filter", []), "fixture.filter"))
        })
        .unwrap();
    assert!(s.select_layer(owner.0));
    let image = actual(s);
    let text_bytes = image.layers.iter().find(|r| r.0 == text).unwrap();
    assert_eq!(text_bytes.2, rgba);
    assert!(image.document.layer(text).unwrap().text.is_some());
    assert!(image.document.layer(filter).unwrap().drawn_from_data());
    assert!(image.document.layer(filter).unwrap().filter.is_some());
    [owner, text, filter]
}

fn refused_rasterize_calls(s: &CanvasSession, ids: [LayerId; 3], unchanged: impl Fn()) {
    let [owner, _, filter] = ids;
    let before = s.shared.lock().doc.clone();
    for id in [owner, filter, LayerId(u64::MAX), owner] {
        let mut trial = before.clone();
        assert!(!trial.rasterize(id));
        assert_eq!(trial, before);
        assert!(!s.rasterize_layer(id.0));
        unchanged();
    }
}

fn rasterize_admission_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native rasterize refusal and material custody requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let rows = rasterize_rows(&s);
    let [owner, text, filter] = rows;
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 100_000,
        binder_share: 512,
        deposit: 340,
        mobility: 0,
        pickup: 0,
        drag: 0,
        leveling: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let activate = || {
        assert!(if palette.is_some() {
            s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
        } else {
            s.set_wet_material_settings(Some(recipe))
        })
    };
    activate();
    draw(&s, points(21., 100.));
    if curing.is_some() {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 192));
    }
    let seeded = actual(&s);
    let next = points(43., 500.);
    draw(&s, next);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0);
    assert!(s.undo().is_some());
    activate();
    let before = actual(&s);
    same_material(&before, &seeded, owner);
    assert_eq!(before.history.1, 1);
    let prior_r = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(next[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 91., y: 91., pressure: 1., ..next[2] }]);
    let waiting = queue(&s);
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    let pending = || {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        (
            (p.settings, p.tool, p.layer, p.canvas, p.version, p.pointer),
            p.samples.clone(),
            p.input.clone(),
            p.pressing,
            p.preparation.clone(),
            p.binding.clone(),
            p.refused,
            st.wet_notice.clone(),
        )
    };
    let captured = pending();
    refused_rasterize_calls(&s, rows, || {
        assert!(actual(&s) == before);
        assert!(pending() == captured);
        assert_eq!(queue(&s), waiting);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.wet_material_receipt(), prior_r);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
    });
    assert!(!s.stroke_lift(vec![next[3]]));
    let painted = actual(&s);
    s.shared.set_frames_take_pen(false);
    let _ = s.shared.take_lift_ended();
    assert!(!s.shared.input_waiting() && !s.shared.lift_waits());
    same_material(&painted, &reference, owner);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_eq!(painted.history.1, 0);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    // Genuine rasterization of an independent text layer still uses
    // the old pen settlement boundary, removes only text metadata and
    // keeps all actual text bytes and the untouched wet-material owner.
    activate();
    let before_raster = actual(&s);
    let mut expected = before_raster.document.clone();
    assert!(expected.rasterize(text));
    let p = points(66., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    assert_eq!(s.shared.lock().wet_pending.as_ref().unwrap().layer, owner);
    assert!(s.rasterize_layer(text.0));
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.take_wet_material_notice().is_some_and(|(why, error)| error && why.contains("cancelled")));
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let rasterized = actual(&s);
    assert_eq!(rasterized.document, expected);
    assert!(s.layer_text(text.0).is_none());
    assert!(rasterized.document.layer(filter).unwrap().filter.is_some());
    assert_eq!(rasterized.document.current(), owner);
    assert_eq!(rasterized.history.0, before_raster.history.0 + 1);
    row_bytes_equal(&rasterized, &painted);

    // Actual now-rasterized text is precisely the stale row that used
    // to be eligible. A later request must not close a new Wet pen.
    activate();
    let before_stale = actual(&s);
    let p = points(76., 1500.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let captured = pending();
    assert!(!s.rasterize_layer(text.0));
    assert!(actual(&s) == before_stale);
    assert!(pending() == captured);
    s.stroke_cancel();
    assert!(actual(&s) == before_stale);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    assert!(s.undo().is_some());
    let undone = actual(&s);
    assert_eq!(undone.document, before_raster.document);
    assert!(s.layer_text(text.0).is_some());
    row_bytes_equal(&undone, &before_raster);
    assert!(s.redo().is_some());
    let redone = actual(&s);
    assert_eq!(redone.document, rasterized.document);
    assert!(s.layer_text(text.0).is_none());
    row_bytes_equal(&redone, &rasterized);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_rasterize_refusal_preserves_legacy_wet_pen_and_text_raster() {
    rasterize_admission_fixture(None, None);
}

#[test]
#[ignore = "requires actual native GPU and original local CIE source files"] // i18n: literal
fn actual_rasterize_refusal_preserves_aged_wet_pen_and_text_raster() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    rasterize_admission_fixture(Some(palette), Some(CureSettings::default()));
}

#[test]
fn actual_rasterize_refusal_does_not_close_ordinary_pen() {
    let g = gpu().expect("native ordinary pen and rasterize admission requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let rows = rasterize_rows(&s);
    let [owner, text, _] = rows;
    crate::tests::no_streamline(&s);
    s.set_brush_size(0.19);
    s.set_color(0.9, 0.1, 0.2);
    let blank = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    refused_rasterize_calls(&s, rows, || {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        assert_eq!(st.doc, blank.document);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
        assert_eq!(st.revision, revision);
    });
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let painted = actual(&s);
    assert_eq!(painted.history.0, blank.history.0 + 1);
    let find = |p: &Actual, id: LayerId| p.layers.iter().position(|r| r.0 == id).unwrap();
    assert_ne!(painted.layers[find(&painted, owner)].2, blank.layers[find(&blank, owner)].2);

    // Genuine rasterization still closes the real ordinary ink and
    // creates a separate edit without changing the text pixels.
    let p = points(66., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1], p[2]]);
    assert!(s.shared.lock().stroke.is_some());
    let mut expected = painted.document.clone();
    assert!(expected.rasterize(text));
    assert!(s.rasterize_layer(text.0));
    assert!(s.shared.lock().stroke.is_none());
    let rasterized = actual(&s);
    assert_eq!(rasterized.document, expected);
    assert_eq!(rasterized.history.0, painted.history.0 + 2);
    assert_ne!(rasterized.layers[find(&rasterized, owner)].2, painted.layers[find(&painted, owner)].2);
    assert_eq!(rasterized.layers[find(&rasterized, text)].2, painted.layers[find(&painted, text)].2);
    s.stroke_end(vec![p[3]]);
    assert_eq!(actual(&s), rasterized);
    assert!(s.undo().is_some());
    let undone = actual(&s);
    assert_eq!(undone.document, painted.document);
    row_bytes_equal(&undone, &rasterized);
    assert!(s.undo().is_some());
    row_bytes_equal(&actual(&s), &painted);
    assert_eq!(g.errors(), 0);
}

fn text_begin_rows(s: &CanvasSession) -> [LayerId; 4] {
    let [owner, text, filter] = rasterize_rows(s);
    assert!(s.select_layer(filter.0));
    let locked = LayerId(s.text_begin(None, fixture_text_info("L")).unwrap());
    assert!(s.put_text_pixels([0u8, 0, 255, 255].repeat(96 * 96)));
    s.text_end(true);
    // The separate text row itself stays unlocked: the actual group
    // supplies its inherited lock. The owner and first text stay public.
    let group = LayerId(s.combine_down(locked.0).unwrap());
    assert!(s.set_layer_locked(group.0, true));
    assert!(s.select_layer(owner.0));
    let st = s.shared.lock();
    assert!(st.doc.layer(locked).unwrap().text.is_some());
    assert!(!st.doc.layer(locked).unwrap().locked);
    assert!(st.doc.is_locked(locked));
    assert!(!st.doc.is_locked(text) && !st.doc.is_locked(owner));
    [owner, text, filter, locked]
}

fn refused_text_begin_calls(s: &CanvasSession, ids: [LayerId; 4], unchanged: impl Fn()) {
    let [owner, _, filter, locked] = ids;
    let before = s.shared.lock().doc.clone();
    for id in [owner, filter, locked, LayerId(u64::MAX)] {
        assert!(before.layer(id).is_none_or(|l| l.text.is_none() || before.is_locked(id)));
        assert!(s.text_begin(Some(id.0), fixture_text_info("X")).is_none());
        unchanged();
    }
}

fn text_edit_snapshot(s: &CanvasSession) -> (Actual, u64, Document, bool, bool) {
    let picture = actual(s);
    let id = s.editing_text().unwrap();
    let st = s.shared.lock();
    let edit = st.text_edit.as_ref().unwrap();
    (picture, id, edit.before.clone(), edit.has_step(true), edit.has_step(false))
}

fn change_and_finish_actual_text(s: &CanvasSession, text: LayerId, rows: [LayerId; 4]) -> Vec<u8> {
    assert_eq!(s.editing_text(), Some(text.0));
    let info = s.layer_text(text.0).unwrap();
    assert!(s.set_text(crate::TextInfo { text: "RR".to_owned(), ..info }).is_some());
    let mut pixels = vec![0; 96 * 96 * 4];
    for y in 3..15 {
        for x in 4..17 {
            let at = (y * 96 + x) * 4;
            pixels[at..at + 4].copy_from_slice(&[0, 255, 0, 255]);
        }
    }
    assert!(s.put_text_pixels(pixels.clone()));
    let active = text_edit_snapshot(s);
    // Stale/locked requests cannot end this different real existing
    // text edit, its held pixels, or the pending undo transaction.
    refused_text_begin_calls(s, rows, || assert!(text_edit_snapshot(s) == active));
    s.text_end(true);
    assert!(s.editing_text().is_none());
    assert_eq!(s.layer_text(text.0).unwrap().text, "RR");
    pixels
}

#[test]
fn text_begin_capacity_projects_the_actual_prior_edit_keep_or_restore() {
    use menrva_engine::document::MOST_LAYERS;
    // Actual native session and Document admission, no GPU or global
    // budget changes. Fill one-pixel metadata to the hard cap minus one.
    let s = CanvasSession::new(1, 1);
    let before = {
        let mut st = s.shared.lock();
        assert_eq!(st.doc.layer_cap(), MOST_LAYERS);
        while st.doc.has_room(2) {
            st.doc.add_layer();
        }
        assert!(st.doc.has_room(1));
        st.doc.clone()
    };
    let empty = LayerId(s.text_begin(None, fixture_text_info("")).unwrap());
    let snapshot = || {
        let st = s.shared.lock();
        (st.doc.clone(), st.text_edit.as_ref().unwrap().before.clone(), st.revision)
    };
    let empty_state = snapshot();
    assert!(!empty_state.0.has_room(1));
    // Reopening this provisional empty row would discard it, then
    // fail. Preserve the actual edit instead.
    assert!(s.text_begin(Some(empty.0), fixture_text_info("")).is_none());
    assert_eq!(s.editing_text(), Some(empty.0));
    assert_eq!(snapshot(), empty_state);
    // A different new text is valid: Keep removes the empty row and
    // creates one free slot, preserving the old replacement semantics.
    let full = LayerId(s.text_begin(None, fixture_text_info("R")).unwrap());
    assert_ne!(empty, full);
    assert_eq!(s.editing_text(), Some(full.0));
    let full_state = snapshot();
    assert!(full_state.0.layer(empty).is_none());
    assert!(!full_state.0.has_room(1));
    // Nonempty current text would be kept at capacity; another new
    // row refuses without ending that actual edit.
    assert!(s.text_begin(None, fixture_text_info("X")).is_none());
    assert_eq!(s.editing_text(), Some(full.0));
    assert_eq!(snapshot(), full_state);
    s.text_end(false);
    assert!(s.editing_text().is_none());
    same_document_with_retained_ids(&before, &s.shared.lock().doc);
}

fn text_begin_admission_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native text begin refusal and material custody requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let rows = text_begin_rows(&s);
    let [owner, text, _, _] = rows;
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 100_000,
        binder_share: 512,
        deposit: 340,
        mobility: 0,
        pickup: 0,
        drag: 0,
        leveling: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let activate = || {
        assert!(if palette.is_some() {
            s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
        } else {
            s.set_wet_material_settings(Some(recipe))
        })
    };
    activate();
    draw(&s, points(21., 100.));
    if curing.is_some() {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 192));
    }
    let seeded = actual(&s);
    let next = points(43., 500.);
    draw(&s, next);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0);
    assert!(s.undo().is_some());
    activate();
    let before = actual(&s);
    same_material(&before, &seeded, owner);
    assert_eq!(before.history.1, 1);
    let prior_r = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(next[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 91., y: 91., pressure: 1., ..next[2] }]);
    let waiting = queue(&s);
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    let pending = || {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        (
            (p.settings, p.tool, p.layer, p.canvas, p.version, p.pointer),
            p.samples.clone(),
            p.input.clone(),
            p.pressing,
            p.preparation.clone(),
            p.binding.clone(),
            p.refused,
            st.wet_notice.clone(),
        )
    };
    let captured = pending();
    refused_text_begin_calls(&s, rows, || {
        assert!(actual(&s) == before);
        assert!(pending() == captured);
        assert_eq!(queue(&s), waiting);
        assert!(s.editing_text().is_none());
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.wet_material_receipt(), prior_r);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
    });
    assert!(!s.stroke_lift(vec![next[3]]));
    let painted = actual(&s);
    s.shared.set_frames_take_pen(false);
    let _ = s.shared.take_lift_ended();
    assert!(!s.shared.input_waiting() && !s.shared.lift_waits());
    same_material(&painted, &reference, owner);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_eq!(painted.history.1, 0);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    // An actual unlocked text row stays eligible and still cancels
    // a genuine different unlifted Wet stroke under the old policy.
    activate();
    let before_edit = actual(&s);
    let p = points(66., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    assert_eq!(s.shared.lock().wet_pending.as_ref().unwrap().layer, owner);
    assert_eq!(s.text_begin(Some(text.0), s.layer_text(text.0).unwrap()), Some(text.0));
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.take_wet_material_notice().is_some_and(|(why, error)| error && why.contains("cancelled")));
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let pixels = change_and_finish_actual_text(&s, text, rows);
    let edited = actual(&s);
    assert_eq!(edited.document.current(), text);
    assert_eq!(edited.history.0, before_edit.history.0 + 1);
    assert_eq!(edited.layers.iter().find(|r| r.0 == text).unwrap().2, pixels);
    same_material(&edited, &painted, owner);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    assert!(s.undo().is_some());
    let undone = actual(&s);
    assert_eq!(undone.document, before_edit.document);
    row_bytes_equal(&undone, &before_edit);
    assert!(s.redo().is_some());
    let redone = actual(&s);
    assert_eq!(redone.document, edited.document);
    row_bytes_equal(&redone, &edited);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_text_begin_refusal_preserves_legacy_wet_pen_and_current_edit() {
    text_begin_admission_fixture(None, None);
}

#[test]
#[ignore = "requires actual native GPU and original local CIE source files"] // i18n: literal
fn actual_text_begin_refusal_preserves_aged_wet_pen_and_current_edit() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    text_begin_admission_fixture(Some(palette), Some(CureSettings::default()));
}

#[test]
fn actual_text_begin_refusal_does_not_close_ordinary_pen() {
    let g = gpu().expect("native ordinary pen and text begin admission requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let rows = text_begin_rows(&s);
    let [owner, text, _, _] = rows;
    crate::tests::no_streamline(&s);
    s.set_brush_size(0.19);
    s.set_color(0.9, 0.1, 0.2);
    let blank = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    refused_text_begin_calls(&s, rows, || {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        assert_eq!(st.doc, blank.document);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
        assert_eq!(st.revision, revision);
    });
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let painted = actual(&s);
    assert_eq!(painted.history.0, blank.history.0 + 1);
    let find = |p: &Actual, id: LayerId| p.layers.iter().position(|r| r.0 == id).unwrap();
    assert_ne!(painted.layers[find(&painted, owner)].2, blank.layers[find(&blank, owner)].2);
    let p = points(66., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1], p[2]]);
    assert!(s.shared.lock().stroke.is_some());
    assert_eq!(s.text_begin(Some(text.0), s.layer_text(text.0).unwrap()), Some(text.0));
    assert!(s.shared.lock().stroke.is_none());
    s.stroke_end(vec![p[3]]);
    let pixels = change_and_finish_actual_text(&s, text, rows);
    let edited = actual(&s);
    assert_eq!(edited.history.0, painted.history.0 + 2);
    assert_ne!(edited.layers[find(&edited, owner)].2, painted.layers[find(&painted, owner)].2);
    assert_eq!(edited.layers[find(&edited, text)].2, pixels);
    assert!(s.undo().is_some());
    let undone = actual(&s);
    assert_eq!(undone.document, painted.document);
    assert_eq!(undone.layers[find(&undone, text)].2, painted.layers[find(&painted, text)].2);
    assert_eq!(undone.layers[find(&undone, owner)].2, edited.layers[find(&edited, owner)].2);
    assert!(s.undo().is_some());
    row_bytes_equal(&actual(&s), &painted);
    assert_eq!(g.errors(), 0);
}

fn fill_admission_rows(s: &CanvasSession) -> [LayerId; 6] {
    let [owner, text, filter, locked_text] = text_begin_rows(s);
    let spare = LayerId(s.add_layer());
    let locked = LayerId(s.add_layer());
    s.set_color(0.1, 0.7, 0.3);
    assert!(s.fill_layer(locked.0));
    let upper = LayerId(s.add_layer());
    let group = LayerId(s.combine_down(upper.0).unwrap());
    assert!(s.set_layer_locked(group.0, true));
    assert!(s.select_layer(owner.0));
    let st = s.shared.lock();
    assert_eq!(st.doc.group_of(locked), Some(group));
    assert!(!st.doc.layer(locked).unwrap().locked);
    assert!(st.doc.is_locked(locked));
    assert!(!st.doc.is_locked(owner) && !st.doc.is_locked(spare));
    assert!(!st.doc.layer(locked).unwrap().drawn_from_data());
    [owner, spare, text, filter, locked_text, locked]
}

fn refused_fill_calls(s: &CanvasSession, ids: [LayerId; 6], unchanged: impl Fn()) {
    let [_, _, text, filter, locked_text, locked] = ids;
    let before = s.shared.lock().doc.clone();
    for id in [text, filter, locked_text, locked, LayerId(u64::MAX), locked] {
        assert!(before.layer(id).is_none_or(|l| l.drawn_from_data() || before.is_locked(id)));
        assert!(!s.fill_layer(id.0));
        unchanged();
    }
}

fn fill_admission_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native fill refusal and material custody requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let rows = fill_admission_rows(&s);
    let [owner, spare, _, _, _, _] = rows;
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 100_000,
        binder_share: 512,
        deposit: 340,
        mobility: 0,
        pickup: 0,
        drag: 0,
        leveling: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let activate = || {
        assert!(if palette.is_some() {
            s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
        } else {
            s.set_wet_material_settings(Some(recipe))
        })
    };
    activate();
    draw(&s, points(21., 100.));
    if curing.is_some() {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 192));
    }
    let seeded = actual(&s);
    let next = points(43., 500.);
    draw(&s, next);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0);
    assert!(s.undo().is_some());
    activate();
    let before = actual(&s);
    same_material(&before, &seeded, owner);
    assert_eq!(before.history.1, 1);
    let prior_r = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(next[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 91., y: 91., pressure: 1., ..next[2] }]);
    let waiting = queue(&s);
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    let pending = || {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        (
            (p.settings, p.tool, p.layer, p.canvas, p.version, p.pointer),
            p.samples.clone(),
            p.input.clone(),
            p.pressing,
            p.preparation.clone(),
            p.binding.clone(),
            p.refused,
            st.wet_notice.clone(),
        )
    };
    let captured = pending();
    refused_fill_calls(&s, rows, || {
        assert!(actual(&s) == before);
        assert!(pending() == captured);
        assert_eq!(queue(&s), waiting);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.wet_material_receipt(), prior_r);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
    });
    assert!(!s.stroke_lift(vec![next[3]]));
    let painted = actual(&s);
    s.shared.set_frames_take_pen(false);
    let _ = s.shared.take_lift_ended();
    assert!(!s.shared.input_waiting() && !s.shared.lift_waits());
    same_material(&painted, &reference, owner);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_eq!(painted.history.1, 0);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    // A genuine Fill on an unlocked ordinary sibling still cancels
    // the real unlifted Wet pen under old policy. It paints only the
    // addressed sibling, not whichever material owner is current.
    activate();
    s.set_color(0.2, 0.4, 0.8);
    let before_fill = actual(&s);
    let p = points(66., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    assert_eq!(s.shared.lock().wet_pending.as_ref().unwrap().layer, owner);
    assert!(s.fill_layer(spare.0));
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.take_wet_material_notice().is_some_and(|(why, error)| error && why.contains("cancelled")));
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let filled = actual(&s);
    assert_eq!(filled.document, before_fill.document);
    assert_eq!(filled.history.0, before_fill.history.0 + 1);
    let find = |x: &Actual, id: LayerId| x.layers.iter().position(|r| r.0 == id).unwrap();
    assert_ne!(filled.layers[find(&filled, spare)].2, before_fill.layers[find(&before_fill, spare)].2);
    assert!(filled.layers[find(&filled, spare)].2.as_chunks::<4>().0.iter().all(|p| *p == [51, 102, 204, 255]));
    for old in &before_fill.layers {
        if old.0 != spare {
            let now = &filled.layers[find(&filled, old.0)];
            assert_eq!((&old.2, &old.3, &old.4), (&now.2, &now.3, &now.4));
        }
    }
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    assert!(s.undo().is_some());
    let undone = actual(&s);
    assert_eq!(undone.document, before_fill.document);
    row_bytes_equal(&undone, &before_fill);
    assert!(s.redo().is_some());
    let redone = actual(&s);
    assert_eq!(redone.document, filled.document);
    row_bytes_equal(&redone, &filled);

    // Old genuine Fill on the material owner is an explicit
    // raster edit. With material mode deliberately exited, its
    // existing GPU history must retain the finite store as an inverse.
    assert!(s.set_wet_material_settings(None));
    s.set_color(1.0, 0.0, 0.0);
    let before_flatten = actual(&s);
    assert!(s.fill_layer(owner.0));
    let flattened = actual(&s);
    let flat = &flattened.layers[find(&flattened, owner)];
    assert!(flat.3.is_none() && flat.4.is_empty());
    assert!(flat.2.as_chunks::<4>().0.iter().all(|p| *p == [255, 0, 0, 255]));
    assert_eq!(flattened.document, before_flatten.document);
    assert_eq!(flattened.history.0, before_flatten.history.0 + 1);
    assert!(s.has_private_oil_material_for_export());
    assert!(s.undo().is_some());
    let restored = actual(&s);
    assert_eq!(restored.document, before_flatten.document);
    row_bytes_equal(&restored, &before_flatten);
    assert!(s.redo().is_some());
    let reapplied = actual(&s);
    assert_eq!(reapplied.document, flattened.document);
    row_bytes_equal(&reapplied, &flattened);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_fill_refusal_preserves_legacy_wet_pen_and_genuine_fill() {
    fill_admission_fixture(None, None);
}

#[test]
#[ignore = "requires actual native GPU and original local CIE source files"] // i18n: literal
fn actual_fill_refusal_preserves_aged_wet_pen_and_genuine_fill() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    fill_admission_fixture(Some(palette), Some(CureSettings::default()));
}

// Undo and redo return the optional label, not an assertion of movement.
// Witness the realized history transfer on the same canvas independently
// of the name, in addition to each fixture's exact document/pixel checks.
fn assert_selection_fill_history_move(s: &CanvasSession, undo: bool) {
    let read = || {
        let st = s.shared.state.lock();
        let c = st.canvas.as_deref().unwrap();
        let counts = c.history_at();
        assert_eq!(c.undo_steps(), counts.0);
        assert_eq!(c.steps_made(), counts.2);
        (c.id(), counts, [c.undo_step(), c.redo_step()], [c.undo_name(), c.redo_name()])
    };
    let before = read();
    let from = usize::from(!undo);
    let to = 1 - from;
    let made = before.2[from].unwrap();
    let named = if undo { s.undo() } else { s.redo() };
    let after = read();
    assert_eq!(after.0, before.0);
    let (u, r, n) = before.1;
    assert_eq!(after.1, if undo { (u - 1, r + 1, n) } else { (u + 1, r - 1, n) });
    assert_eq!(after.2[to], Some(made));
    assert_ne!(after.2[from], Some(made));
    assert_eq!(after.3[to], before.3[from]);
    assert_eq!(named, before.3[from]);
}

fn selected_fill_noop_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    use crate::selection::SelectionJoin;
    let g = gpu().expect("native Selection Fill material custody requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let owner = s.shared.lock().doc.current();
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 100_000,
        binder_share: 512,
        deposit: 340,
        mobility: 0,
        pickup: 0,
        drag: 0,
        leveling: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    assert!(if palette.is_some() {
        s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
    } else {
        s.set_wet_material_settings(Some(recipe))
    });
    draw(&s, points(21., 100.));
    if curing.is_some() {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 192));
        assert_eq!(s.bound_wet_material_info().unwrap().clock, 192);
    }
    let seeded = actual(&s);
    assert!(seeded.layers[0].3.is_some() && !seeded.layers[0].4.is_empty());
    assert!(s.set_wet_material_settings(None));
    assert!(s.set_layer_alpha_lock(owner.0, true));
    // Select an empty far corner, proving the actual selected coverage
    // is nonempty but every selected premultiplied texel is zero.
    s.select_shape(false, 78., 78., 94., 94., SelectionJoin::Add);
    let selection = || s.shared.lock().selection.clone();
    let mask = selection().unwrap();
    assert!(mask.data.iter().any(|&v| v != 0));
    let seeded_pixels = &seeded.layers[0].2;
    assert!(mask.data.iter().zip(seeded_pixels.as_chunks::<4>().0.iter()).all(|(&m, p)| m == 0 || *p == [0; 4]));
    assert!(seeded_pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 0 && p[..3].iter().any(|&v| v != 0)));
    // An actual visibility step in redo, with this same selection
    // and material owner still live. A redundant raster write used
    // to discard it along with the complete material store.
    assert!(s.set_layer_visible(owner.0, false));
    let hidden = actual(&s);
    assert!(s.undo().is_some());
    s.set_color(0., 0., 0.);
    let before = actual(&s);
    let image = composite(&s);
    let receipt = s.wet_material_receipt();
    let age = s.wet_cohort_receipt();
    assert_eq!(before.history.1, 1);
    same_material(&before, &seeded, owner);
    assert_eq!(selection(), Some(mask.clone()));
    for _ in 0..2 {
        s.fill_selection();
        assert_eq!(actual(&s), before);
        assert_eq!(composite(&s), image);
        assert_eq!(selection(), Some(mask.clone()));
        assert_eq!(s.wet_material_receipt(), receipt);
        assert_eq!(s.wet_cohort_receipt(), age);
    }
    assert!(s.redo().is_some());
    let redone = actual(&s);
    assert_eq!(redone.document, hidden.document);
    row_bytes_equal(&redone, &hidden);
    assert_eq!(selection(), Some(mask.clone()));
    assert!(s.undo().is_some());
    // A Color Fill tool close with the same zero-effect fill is
    // still successful: it clears only selection, as a real step.
    let before_close = actual(&s);
    assert!(s.close_selection_tool(true));
    assert!(!s.has_selection());
    let closed = actual(&s);
    assert_eq!(closed.history.0, before_close.history.0 + 1);
    same_material(&closed, &before_close, owner);
    assert_eq!(composite(&s), image);
    assert!(s.undo().is_some());
    assert_eq!(selection(), Some(mask));
    same_material(&actual(&s), &before_close, owner);
    // A contrasting fill over real painted pixels still genuinely
    // changes the raw raster and retires material only as an
    // undoable explicit raster edit.
    s.select_none();
    s.select_shape(false, 0., 0., 96., 96., SelectionJoin::Add);
    let before_fill = actual(&s);
    let painted_selection = selection();
    s.fill_selection();
    let filled = actual(&s);
    assert_eq!(filled.document, before_fill.document);
    assert_eq!(filled.history.0, before_fill.history.0 + 1);
    assert!(filled.layers[0].3.is_none() && filled.layers[0].4.is_empty());
    assert_ne!(filled.layers[0].2, before_fill.layers[0].2);
    assert!(
        filled.layers[0]
            .2
            .as_chunks::<4>()
            .0
            .iter()
            .zip(before_fill.layers[0].2.as_chunks::<4>().0.iter())
            .all(|(a, b)| a[3] == b[3])
    );
    assert_eq!(selection(), painted_selection);
    assert!(s.has_private_oil_material_for_export());
    assert_selection_fill_history_move(&s, true);
    let restored = actual(&s);
    assert_eq!(restored.document, before_fill.document);
    row_bytes_equal(&restored, &before_fill);
    assert_eq!(selection(), painted_selection);
    assert_selection_fill_history_move(&s, false);
    let reapplied = actual(&s);
    assert_eq!(reapplied.document, filled.document);
    row_bytes_equal(&reapplied, &filled);
    assert_eq!(selection(), painted_selection);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_zero_selection_fill_preserves_wet_store_and_redo() {
    selected_fill_noop_fixture(None, None);
}

#[test]
#[ignore = "requires actual native GPU and original local CIE source files"] // i18n: literal
fn actual_zero_selection_fill_preserves_aged_store_and_redo() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    selected_fill_noop_fixture(Some(palette), Some(CureSettings::default()));
}

#[test]
fn actual_text_and_group_selection_fill_refuse_and_ordinary_raster_and_mask_still_fill() {
    use crate::selection::{SelectionDisplay, SelectionJoin};
    let g = gpu().expect("native Selection Fill editable row custody requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let [owner, text, _] = rasterize_rows(&s);
    let a = LayerId(s.add_layer());
    let b = LayerId(s.add_layer());
    let group = LayerId(s.combine_down(b.0).unwrap());
    assert_eq!(s.shared.lock().doc.group_of(a), Some(group));
    s.select_shape(false, 4., 4., 24., 24., SelectionJoin::Add);
    s.set_selection_display(SelectionDisplay::ColourFill);
    s.set_color(0., 1., 0.);
    for bad in [text, group] {
        assert!(s.select_layer(bad.0));
        let before = actual(&s);
        let mask = s.shared.lock().selection.clone();
        let image = composite(&s);
        assert!(mask.is_some());
        assert!(s.shared.lock().colour_fill_preview().is_none());
        s.fill_selection();
        assert_eq!(actual(&s), before);
        assert_eq!(s.shared.lock().selection, mask);
        assert!(!s.close_selection_tool(true));
        assert_eq!(actual(&s), before);
        assert_eq!(s.shared.lock().selection, mask);
        assert_eq!(composite(&s), image);
    }
    // A real ordinary paint destination still takes the live preview
    // and exactly the selected region on direct Fill.
    assert!(s.select_layer(owner.0));
    let mask = s.shared.lock().selection.clone();
    assert!(s.shared.lock().colour_fill_preview().is_some());
    let before = actual(&s);
    s.fill_selection();
    let filled = actual(&s);
    assert_eq!(filled.history.0, before.history.0 + 1);
    assert_eq!(s.shared.lock().selection, mask);
    let src = filled.layers.iter().find(|r| r.0 == owner).unwrap();
    let at = |x: usize, y: usize| (y * 96 + x) * 4;
    assert_eq!(&src.2[at(12, 12)..at(12, 12) + 4], &[0, 255, 0, 255]);
    assert_eq!(&src.2[at(50, 50)..at(50, 50) + 4], &[0; 4]);
    // An actual attached mask is still editable. Color Fill closes
    // the selection and writes its black pixels in one step.
    let owner_mask = LayerId(s.add_mask(owner.0).unwrap());
    s.set_color(0., 0., 0.);
    assert!(s.shared.lock().colour_fill_preview().is_some());
    let before = actual(&s);
    assert!(s.close_selection_tool(true));
    let filled_mask = actual(&s);
    assert!(!s.has_selection());
    assert_eq!(filled_mask.history.0, before.history.0 + 1);
    let row = filled_mask.layers.iter().find(|r| r.0 == owner_mask).unwrap();
    assert_eq!(&row.2[at(12, 12)..at(12, 12) + 4], &[0, 0, 0, 255]);
    assert_eq!(&row.2[at(50, 50)..at(50, 50) + 4], &[255; 4]);
    assert_selection_fill_history_move(&s, true);
    let restored = actual(&s);
    assert_eq!(restored.document, before.document);
    row_bytes_equal(&restored, &before);
    assert_eq!(s.shared.lock().selection, mask);
    assert_selection_fill_history_move(&s, false);
    row_bytes_equal(&actual(&s), &filled_mask);
    assert!(!s.has_selection());
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_ordinary_same_color_selection_fill_preserves_redo_but_real_fill_changes_it() {
    use crate::selection::SelectionJoin;
    let g = gpu().expect("native ordinary Selection Fill identity requires GPU"); // i18n: literal
    let s = new_canvas(&g, 32, 32);
    let owner = s.shared.lock().doc.current();
    s.set_color(1., 0., 0.);
    assert!(s.fill_layer(owner.0));
    s.select_shape(false, 4., 4., 28., 28., SelectionJoin::Add);
    assert!(s.set_layer_visible(owner.0, false));
    assert!(s.undo().is_some());
    let before = actual(&s);
    assert_eq!(before.history.1, 1);
    let mask = s.shared.lock().selection.clone();
    s.fill_selection();
    assert_eq!(actual(&s), before);
    assert_eq!(s.shared.lock().selection, mask);
    s.set_color(0., 0., 1.);
    s.fill_selection();
    let blue = actual(&s);
    assert_eq!(blue.history.0, before.history.0 + 1);
    assert_eq!(blue.history.1, 0);
    let at = |x: usize, y: usize| (y * 32 + x) * 4;
    let inside: usize = at(16, 16);
    let outside: usize = at(0, 0);
    assert_eq!(&blue.layers[0].2[inside..inside + 4], &[0, 0, 255, 255]);
    assert_eq!(&blue.layers[0].2[outside..outside + 4], &[255, 0, 0, 255]);
    assert_selection_fill_history_move(&s, true);
    row_bytes_equal(&actual(&s), &before);
    assert_selection_fill_history_move(&s, false);
    row_bytes_equal(&actual(&s), &blue);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_fill_refusal_does_not_close_ordinary_pen() {
    let g = gpu().expect("native ordinary pen and fill admission requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let rows = fill_admission_rows(&s);
    let [owner, spare, _, _, _, _] = rows;
    crate::tests::no_streamline(&s);
    s.set_brush_size(0.19);
    s.set_color(0.9, 0.1, 0.2);
    let blank = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    refused_fill_calls(&s, rows, || {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        assert_eq!(st.doc, blank.document);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
        assert_eq!(st.revision, revision);
    });
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let painted = actual(&s);
    assert_eq!(painted.history.0, blank.history.0 + 1);
    let find = |p: &Actual, id: LayerId| p.layers.iter().position(|r| r.0 == id).unwrap();
    assert_ne!(painted.layers[find(&painted, owner)].2, blank.layers[find(&blank, owner)].2);
    // Valid sibling Fill keeps a real unlifted ordinary stroke, then
    // records the independent actual filled raster as a distinct step.
    s.set_color(0.2, 0.4, 0.8);
    let p = points(66., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1], p[2]]);
    assert!(s.shared.lock().stroke.is_some());
    assert!(s.fill_layer(spare.0));
    assert!(s.shared.lock().stroke.is_none());
    let filled = actual(&s);
    assert_eq!(filled.document, painted.document);
    assert_eq!(filled.history.0, painted.history.0 + 2);
    assert_ne!(filled.layers[find(&filled, owner)].2, painted.layers[find(&painted, owner)].2);
    assert!(filled.layers[find(&filled, spare)].2.as_chunks::<4>().0.iter().all(|p| *p == [51, 102, 204, 255]));
    s.stroke_end(vec![p[3]]);
    assert_eq!(actual(&s), filled);
    assert!(s.undo().is_some());
    let undone = actual(&s);
    assert_eq!(undone.document, painted.document);
    assert_eq!(undone.layers[find(&undone, spare)].2, painted.layers[find(&painted, spare)].2);
    assert_eq!(undone.layers[find(&undone, owner)].2, filled.layers[find(&filled, owner)].2);
    assert!(s.undo().is_some());
    row_bytes_equal(&actual(&s), &painted);
    assert_eq!(g.errors(), 0);
}

fn selection_contents_rows(s: &CanvasSession) -> [LayerId; 4] {
    let [owner, text, filter] = rasterize_rows(s);
    let _lower = s.add_layer();
    let upper = LayerId(s.add_layer());
    let group = LayerId(s.combine_down(upper.0).unwrap());
    assert!(s.select_layer(owner.0));
    [owner, text, filter, group]
}

fn refused_selection_contents(s: &CanvasSession, ids: [LayerId; 4], unchanged: impl Fn()) {
    let [_, _, filter, group] = ids;
    for id in [filter, group, LayerId(u64::MAX), group] {
        assert!(!s.select_layer_contents(id.0));
        unchanged();
    }
}

fn actual_selection(s: &CanvasSession) -> (Option<menrva_engine::selection::Mask>, u64, Option<Vec<u8>>) {
    let st = s.shared.lock();
    (st.selection.clone(), st.selection_version, st.canvas.as_ref().unwrap().selection().map(|p| p.to_vec()))
}

fn selection_contents_admission_fixture(
    palette: Option<Arc<crate::spectral_palette::Palette>>,
    curing: Option<CureSettings>,
) {
    let g = gpu().expect("native selection contents refusal and material custody requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let rows = selection_contents_rows(&s);
    let [owner, text, _, _] = rows;
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 100_000,
        binder_share: 512,
        deposit: 340,
        mobility: 0,
        pickup: 0,
        drag: 0,
        leveling: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let activate = || {
        assert!(if palette.is_some() {
            s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
        } else {
            s.set_wet_material_settings(Some(recipe))
        })
    };
    activate();
    draw(&s, points(21., 100.));
    if curing.is_some() {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 192));
    }
    let seeded = actual(&s);
    let next = points(43., 500.);
    draw(&s, next);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0);
    assert!(s.undo().is_some());
    activate();
    let before = actual(&s);
    same_material(&before, &seeded, owner);
    assert_eq!(before.history.1, 1);
    let prior_r = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    let before_selection = actual_selection(&s);
    assert!(before_selection.0.is_none() && before_selection.2.is_none());
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(next[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 91., y: 91., pressure: 1., ..next[2] }]);
    let waiting = queue(&s);
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    let pending = || {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        (
            (p.settings, p.tool, p.layer, p.canvas, p.version, p.pointer),
            p.samples.clone(),
            p.input.clone(),
            p.pressing,
            p.preparation.clone(),
            p.binding.clone(),
            p.refused,
            st.wet_notice.clone(),
        )
    };
    let captured = pending();
    refused_selection_contents(&s, rows, || {
        assert!(actual(&s) == before);
        assert!(actual_selection(&s) == before_selection);
        assert!(pending() == captured);
        assert_eq!(queue(&s), waiting);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.wet_material_receipt(), prior_r);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
    });
    assert!(!s.stroke_lift(vec![next[3]]));
    let painted = actual(&s);
    s.shared.set_frames_take_pen(false);
    let _ = s.shared.take_lift_ended();
    assert!(!s.shared.input_waiting() && !s.shared.lift_waits());
    same_material(&painted, &reference, owner);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_eq!(painted.history.1, 0);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    // Actual text has a valid rendered alpha plane. Selecting its
    // contents still cancels an unlifted Wet pen under old policy and
    // creates precisely the mask of that different row's raw bytes.
    activate();
    let before_select = actual(&s);
    let expected: Vec<_> =
        before_select.layers.iter().find(|r| r.0 == text).unwrap().2.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
    assert!(expected.iter().any(|&p| p != 0) && expected.contains(&0));
    let p = points(66., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    assert_eq!(s.shared.lock().wet_pending.as_ref().unwrap().layer, owner);
    assert!(s.select_layer_contents(text.0));
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.take_wet_material_notice().is_some_and(|(why, error)| error && why.contains("cancelled")));
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let selected = actual(&s);
    assert_eq!(selected.document, before_select.document);
    assert_eq!(selected.history.0, before_select.history.0 + 1);
    let coverage = actual_selection(&s);
    assert_eq!(coverage.0.as_ref().unwrap().data, expected);
    assert_eq!(coverage.2.as_ref(), Some(&expected));
    row_bytes_equal(&selected, &before_select);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    // Stale coverage commands must not replace this actual mask.
    refused_selection_contents(&s, rows, || {
        assert!(actual(&s) == selected);
        assert!(actual_selection(&s) == coverage);
    });
    assert!(s.undo().is_some());
    assert!(actual_selection(&s).0.is_none());
    row_bytes_equal(&actual(&s), &before_select);
    assert!(s.redo().is_some());
    let redone = actual_selection(&s);
    assert_eq!(redone.0.as_ref().unwrap().data, expected);
    assert_eq!(redone.2.as_ref(), Some(&expected));
    row_bytes_equal(&actual(&s), &selected);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_selection_contents_refusal_preserves_legacy_wet_pen_and_selection() {
    selection_contents_admission_fixture(None, None);
}

#[test]
#[ignore = "requires actual native GPU and original local CIE source files"] // i18n: literal
fn actual_selection_contents_refusal_preserves_aged_wet_pen_and_selection() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    selection_contents_admission_fixture(Some(palette), Some(CureSettings::default()));
}

#[test]
fn actual_selection_contents_refusal_does_not_close_ordinary_pen_or_clear_mask() {
    use menrva_engine::{geom::Vec2, selection::Mask};
    let g = gpu().expect("native ordinary pen and layer selection admission requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let rows = selection_contents_rows(&s);
    let [owner, text, _, _] = rows;
    let mask = Mask::rect(96, 96, Vec2::new(18., 18.), Vec2::new(88., 88.));
    s.plugin_set_selection(Some(mask.clone()));
    crate::tests::no_streamline(&s);
    s.set_brush_size(0.19);
    s.set_color(0.9, 0.1, 0.2);
    let blank = actual(&s);
    let before_selection = actual_selection(&s);
    assert_eq!(before_selection.0.as_ref(), Some(&mask));
    assert_eq!(before_selection.2.as_ref(), Some(&mask.data));
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    refused_selection_contents(&s, rows, || {
        assert_eq!(actual_selection(&s), before_selection);
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        assert_eq!(st.doc, blank.document);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
        assert_eq!(st.revision, revision);
    });
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let painted = actual(&s);
    assert_eq!(painted.history.0, blank.history.0 + 1);
    let find = |p: &Actual, id: LayerId| p.layers.iter().position(|r| r.0 == id).unwrap();
    assert_ne!(painted.layers[find(&painted, owner)].2, blank.layers[find(&blank, owner)].2);
    let expected: Vec<_> = painted.layers[find(&painted, text)].2.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
    // A genuine coverage request keeps the real ordinary stroke,
    // then makes the actual different mask as an independent step.
    let p = points(66., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1], p[2]]);
    assert!(s.shared.lock().stroke.is_some());
    assert!(s.select_layer_contents(text.0));
    assert!(s.shared.lock().stroke.is_none());
    let selected = actual(&s);
    assert_eq!(selected.document, painted.document);
    assert_eq!(selected.history.0, painted.history.0 + 2);
    assert_ne!(selected.layers[find(&selected, owner)].2, painted.layers[find(&painted, owner)].2);
    let coverage = actual_selection(&s);
    assert_eq!(coverage.0.as_ref().unwrap().data, expected);
    assert_eq!(coverage.2.as_ref(), Some(&expected));
    s.stroke_end(vec![p[3]]);
    assert_eq!(actual(&s), selected);
    assert!(s.undo().is_some());
    let undone = actual(&s);
    assert_eq!(undone.document, painted.document);
    assert_eq!(actual_selection(&s).0.as_ref(), Some(&mask));
    row_bytes_equal(&undone, &selected);
    assert!(s.undo().is_some());
    row_bytes_equal(&actual(&s), &painted);
    assert_eq!(g.errors(), 0);
}

fn delete_admission_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native delete admission material custody requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let owner = s.shared.lock().doc.current();
    let group = LayerId(s.group_picked());
    assert_ne!(group.0, 0);
    assert!(s.pick_layer(group.0));
    assert_eq!(s.shared.lock().doc.chosen(), [owner, group]);
    assert_eq!(s.shared.lock().doc.group_of(owner), Some(group));
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 100_000,
        binder_share: 512,
        deposit: 340,
        mobility: 0,
        pickup: 0,
        drag: 0,
        leveling: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let activate = || {
        assert!(if palette.is_some() {
            s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
        } else {
            s.set_wet_material_settings(Some(recipe))
        })
    };
    activate();
    draw(&s, points(21., 100.));
    if curing.is_some() {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 192));
    }
    let seeded = actual(&s);
    let next = points(43., 500.);
    draw(&s, next);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0);
    assert!(s.undo().is_some());
    activate();
    let before = actual(&s);
    same_material(&before, &seeded, owner);
    assert_eq!(before.history.1, 1);
    assert_eq!(before.document.chosen(), [owner, group]);
    // The real engine refuses both sole-paint/group removals. Its old
    // false result nevertheless discards the actual picked group, which
    // must stay confined to a disposable trial rather than the document.
    let mut refused = before.document.clone();
    assert!(!refused.delete_chosen());
    assert_eq!(refused.layers(), before.document.layers());
    assert_eq!(refused.chosen(), [owner]);
    assert_ne!(refused, before.document);
    let prior_r = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(next[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 91., y: 91., pressure: 1., ..next[2] }]);
    let waiting = queue(&s);
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    let pending = || {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        (
            (p.settings, p.tool, p.layer, p.canvas, p.version, p.pointer),
            p.samples.clone(),
            p.input.clone(),
            p.pressing,
            p.preparation.clone(),
            p.binding.clone(),
            p.refused,
            st.wet_notice.clone(),
        )
    };
    let captured = pending();
    let unchanged = || {
        assert!(actual(&s) == before);
        assert!(pending() == captured);
        assert_eq!(queue(&s), waiting);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.shared.lock().doc.chosen(), [owner, group]);
        assert_eq!(s.wet_material_receipt(), prior_r);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
    };
    assert!(!s.delete_picked());
    unchanged();
    assert!(!s.delete_layer(u64::MAX));
    unchanged();
    assert!(!s.delete_picked());
    unchanged();
    assert!(!s.stroke_lift(vec![next[3]]));
    let painted = actual(&s);
    s.shared.set_frames_take_pen(false);
    let _ = s.shared.take_lift_ended();
    assert!(!s.shared.input_waiting() && !s.shared.lift_waits());
    same_material(&painted, &reference, owner);
    assert_eq!(painted.document.chosen(), [owner, group]);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_eq!(painted.history.1, 0);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    // The direct row command intentionally differs from Delete Picked:
    // it may replace the last paint inside a group with an empty layer.
    // The real old material belongs to the removed owner and its undo.
    let mut expected = painted.document.clone();
    assert!(!expected.delete_layer(owner));
    assert!(expected.set_current(owner));
    let empty = expected.add_layer();
    assert!(expected.delete_layer(owner));
    let name = format!("Layer {}", expected.layers().len());
    assert!(expected.rename(empty, &name));
    let p = points(65., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    assert_eq!(s.shared.lock().wet_pending.as_ref().unwrap().layer, owner);
    assert!(s.delete_layer(owner.0));
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.wet_material_settings().is_none());
    assert!(s.wet_prepared_palette().is_none());
    assert!(s.take_wet_material_notice().is_some_and(|(why, error)| !error && why.contains("Material mode ended")));
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let replaced = actual(&s);
    assert_eq!(replaced.document, expected);
    assert_eq!(replaced.document.current(), empty);
    assert_eq!(replaced.document.group_of(empty), Some(group));
    assert!(replaced.document.layer(owner).is_none());
    assert_eq!(replaced.layers.len(), 1);
    assert_eq!(replaced.layers[0].0, empty);
    assert!(replaced.layers[0].2.iter().all(|&v| v == 0));
    assert!(replaced.layers[0].3.is_none() && replaced.layers[0].4.is_empty());
    assert!(s.has_private_oil_material_for_export());
    assert_eq!(replaced.history.0, painted.history.0 + 1);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    // Existing allocator watermark is intentionally retained across undo.
    let same_doc = |old: &Document, new: &Document| {
        let mut expected = old.clone();
        expected.keep_ids_from(new);
        assert_eq!(&expected, new);
    };
    assert!(s.undo().is_some());
    let restored = actual(&s);
    same_doc(&painted.document, &restored.document);
    row_bytes_equal(&restored, &painted);
    assert!(s.wet_material_settings().is_none());
    assert!(s.redo().is_some());
    let redone = actual(&s);
    same_doc(&replaced.document, &redone.document);
    row_bytes_equal(&redone, &replaced);
    assert!(s.undo().is_some());

    // With a second real paint row, the same chosen group/owner can now
    // be genuinely deleted as a whole. This is one real destructive
    // step, not the refused last-paint operation becoming a clear.
    assert!(s.select_layer(group.0));
    let spare = LayerId(s.add_layer());
    s.set_color(0.15, 0.3, 0.7);
    assert!(s.fill_layer(spare.0));
    assert!(s.select_layer(owner.0));
    assert!(s.pick_layer(group.0));
    activate();
    let before = actual(&s);
    same_material(&before, &painted, owner);
    let mut expected = before.document.clone();
    assert!(expected.delete_chosen());
    assert_eq!(expected.layers().iter().map(|l| l.id).collect::<Vec<_>>(), [spare]);
    assert_eq!(expected.current(), spare);
    let p = points(75., 1500.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    assert_eq!(s.shared.lock().wet_pending.as_ref().unwrap().layer, owner);
    assert!(s.delete_picked());
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.wet_material_settings().is_none());
    assert!(s.take_wet_material_notice().is_some_and(|(why, error)| !error && why.contains("Material mode ended")));
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let removed = actual(&s);
    assert_eq!(removed.document, expected);
    let old_spare = before.layers.iter().find(|r| r.0 == spare).unwrap();
    assert_eq!(removed.layers.len(), 1);
    assert_eq!(removed.layers[0].0, spare);
    assert_eq!(removed.layers[0].2, old_spare.2);
    assert!(removed.layers[0].3.is_none() && removed.layers[0].4.is_empty());
    assert!(s.has_private_oil_material_for_export());
    assert_eq!(removed.history.0, before.history.0 + 1);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    assert!(s.undo().is_some());
    let restored = actual(&s);
    same_doc(&before.document, &restored.document);
    row_bytes_equal(&restored, &before);
    assert!(s.wet_material_settings().is_none());
    assert!(s.redo().is_some());
    let redone = actual(&s);
    same_doc(&removed.document, &redone.document);
    row_bytes_equal(&redone, &removed);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_last_paint_delete_refusal_preserves_legacy_material_and_picks() {
    delete_admission_fixture(None, None);
}

#[test]
#[ignore = "requires actual native GPU and original local CIE source files"] // i18n: literal
fn actual_last_paint_delete_refusal_preserves_aged_material_and_real_removal_history() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    delete_admission_fixture(Some(palette), Some(CureSettings::default()));
}

#[test]
fn actual_missing_and_last_ordinary_row_delete_refusal_preserve_pen() {
    let g = gpu().expect("native ordinary pen and delete admission requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    crate::tests::no_streamline(&s);
    s.set_brush_size(0.19);
    s.set_color(0.8, 0.1, 0.2);
    let owner = s.shared.lock().doc.current();
    let blank = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    let unchanged = || {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        assert_eq!(st.doc, blank.document);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
        assert_eq!(st.revision, revision);
    };
    assert!(!s.delete_layer(owner.0));
    unchanged();
    assert!(!s.delete_layer(u64::MAX));
    unchanged();
    assert!(!s.delete_picked());
    unchanged();
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let painted = actual(&s);
    assert_eq!(painted.history.0, blank.history.0 + 1);
    assert_ne!(painted.layers[0].2, blank.layers[0].2);

    let spare = LayerId(s.add_layer());
    assert!(s.select_layer(owner.0));
    let before = actual(&s);
    assert!(s.delete_layer(spare.0));
    let removed = actual(&s);
    assert_eq!(removed.document.current(), owner);
    assert_eq!(removed.layers.len(), 1);
    assert_eq!(removed.layers[0].2, painted.layers[0].2);
    assert_eq!(removed.history.0, before.history.0 + 1);
    assert!(s.undo().is_some());
    row_bytes_equal(&actual(&s), &before);
    assert_eq!(g.errors(), 0);
}

fn mask_admission_rows(s: &CanvasSession) -> [LayerId; 4] {
    let owner = s.shared.lock().doc.current();
    let other = LayerId(s.add_layer());
    let mask = LayerId(s.add_mask(other.0).unwrap());
    assert!(s.select_layer(other.0));
    let group = LayerId(s.group_picked());
    assert!(s.select_layer(owner.0));
    let st = s.shared.lock();
    assert_eq!(st.doc.layers().iter().map(|l| l.id).collect::<Vec<_>>(), [owner, other, mask, group]);
    assert_eq!(st.doc.mask_of(other), Some(mask));
    assert_eq!(st.doc.group_of(other), Some(group));
    assert!(st.doc.mask_of(owner).is_none());
    [owner, other, mask, group]
}

fn refused_mask_admission(s: &CanvasSession, other: LayerId, mask: LayerId, group: LayerId, unchanged: impl Fn()) {
    let source = s.shared.lock().doc.clone();
    for id in [other, mask, group, LayerId(u64::MAX)] {
        let mut trial = source.clone();
        assert!(trial.add_mask(id).is_none());
        assert_eq!(trial, source);
        assert!(s.add_mask(id.0).is_none());
        unchanged();
    }
}

fn mask_input_admission_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native mask/material admission requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    let [owner, other, mask, group] = mask_admission_rows(&s);
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 100_000,
        binder_share: 512,
        deposit: 340,
        mobility: 0,
        pickup: 0,
        drag: 0,
        leveling: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    let activate = || {
        assert!(if palette.is_some() {
            s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
        } else {
            s.set_wet_material_settings(Some(recipe))
        })
    };
    activate();
    draw(&s, points(21., 100.));
    if curing.is_some() {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 192));
    }
    let seeded = actual(&s);
    let next = points(43., 500.);
    draw(&s, next);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0);
    assert!(s.undo().is_some());
    activate();
    let before = actual(&s);
    same_material(&before, &seeded, owner);
    assert_eq!(before.history.1, 1);
    let prior_r = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(next[1..3].to_vec());
    s.stroke_predict(vec![PenSample { x: 91., y: 91., pressure: 1., ..next[2] }]);
    let waiting = queue(&s);
    assert_eq!(waiting.0.len(), 2);
    assert!(waiting.1.is_some());
    let pending = || {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        (
            (p.settings, p.tool, p.layer, p.canvas, p.version, p.pointer),
            p.samples.clone(),
            p.input.clone(),
            p.pressing,
            p.preparation.clone(),
            p.binding.clone(),
            p.refused,
            st.wet_notice.clone(),
        )
    };
    let captured = pending();
    refused_mask_admission(&s, other, mask, group, || {
        assert!(actual(&s) == before);
        assert!(pending() == captured);
        assert_eq!(queue(&s), waiting);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.wet_material_receipt(), prior_r);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
    });
    assert!(!s.stroke_lift(vec![next[3]]));
    let painted = actual(&s);
    s.shared.set_frames_take_pen(false);
    let _ = s.shared.take_lift_ended();
    assert!(!s.shared.input_waiting() && !s.shared.lift_waits());
    same_material(&painted, &reference, owner);
    assert_eq!(painted.history.0, before.history.0 + 1);
    assert_eq!(painted.history.1, 0);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);

    // Real attachment keeps the actual finite owner, but the new mask
    // is a distinct plain raster, entirely white before publication.
    // The admitted real document edit keeps the old pen-cancel policy.
    let image = composite(&s);
    let mut expected = painted.document.clone();
    let new_mask = expected.add_mask(owner).unwrap();
    let p = points(65., 1000.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    assert_eq!(s.shared.lock().wet_pending.as_ref().unwrap().layer, owner);
    assert_eq!(s.add_mask(owner.0), Some(new_mask.0));
    assert!(s.shared.lock().wet_pending.is_none());
    assert!(s.take_wet_material_notice().is_some_and(|(why, error)| error && why.contains("cancelled")));
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let masked = actual(&s);
    assert_eq!(masked.document, expected);
    assert_eq!(masked.document.current(), new_mask);
    assert_eq!(masked.document.mask_of(owner), Some(new_mask));
    assert_eq!(masked.document.group_of(other), Some(group));
    assert_eq!(masked.document.mask_of(other), Some(mask));
    same_material(&masked, &painted, owner);
    for old in &painted.layers {
        let new = masked.layers.iter().find(|r| r.0 == old.0).unwrap();
        assert_eq!((&new.2, &new.3, &new.4), (&old.2, &old.3, &old.4));
    }
    let new = masked.layers.iter().find(|r| r.0 == new_mask).unwrap();
    assert_eq!(new.2, vec![255; 96 * 96 * 4]);
    assert!(new.3.is_none() && new.4.is_empty());
    assert_eq!(composite(&s), image, "new white mask leaves the actual painting visible");
    assert_eq!(masked.history.0, painted.history.0 + 1);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    assert!(s.undo().is_some());
    let undone = actual(&s);
    let mut expected = painted.document.clone();
    expected.keep_ids_from(&undone.document);
    assert_eq!(undone.document, expected);
    row_bytes_equal(&undone, &painted);
    assert_eq!(composite(&s), image);
    assert!(s.redo().is_some());
    let redone = actual(&s);
    assert_eq!(redone.document, masked.document);
    row_bytes_equal(&redone, &masked);
    assert_eq!(composite(&s), image);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_invalid_mask_request_preserves_legacy_material_pen_and_white_mask() {
    mask_input_admission_fixture(None, None);
}

#[test]
#[ignore = "requires actual native GPU and original local CIE source files"] // i18n: literal
fn actual_invalid_mask_request_preserves_aged_material_pen_and_white_mask() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    mask_input_admission_fixture(Some(palette), Some(CureSettings::default()));
}

#[test]
fn actual_invalid_mask_request_preserves_ordinary_pen_and_real_white_mask() {
    let g = gpu().expect("native ordinary pen and mask admission requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    crate::tests::no_streamline(&s);
    let [owner, other, mask, group] = mask_admission_rows(&s);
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
    refused_mask_admission(&s, other, mask, group, || {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        assert_eq!(st.doc, blank.document);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
        assert_eq!(st.revision, revision);
    });
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let painted = actual(&s);
    assert_eq!(painted.history.0, blank.history.0 + 1);
    let row = |pic: &Actual| pic.layers.iter().position(|r| r.0 == owner).unwrap();
    assert_ne!(painted.layers[row(&painted)].2, blank.layers[row(&blank)].2);

    let p = points(68., 500.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1], p[2]]);
    assert!(s.shared.lock().stroke.is_some());
    let new_mask = LayerId(s.add_mask(owner.0).unwrap());
    assert!(s.shared.lock().stroke.is_none());
    let changed = actual(&s);
    let new = changed.layers.iter().find(|r| r.0 == new_mask).unwrap();
    assert_eq!(new.2, vec![255; 96 * 96 * 4]);
    assert_eq!(changed.document.current(), new_mask);
    assert_eq!(changed.document.mask_of(owner), Some(new_mask));
    assert_ne!(changed.layers[row(&changed)].2, painted.layers[row(&painted)].2);
    assert_eq!(changed.history.0, painted.history.0 + 2);
    s.stroke_end(vec![p[3]]);
    assert_eq!(actual(&s), changed);
    assert!(s.undo().is_some());
    let unmasked = actual(&s);
    assert!(unmasked.document.mask_of(owner).is_none());
    assert_eq!(unmasked.layers[row(&unmasked)].2, changed.layers[row(&changed)].2);
    assert!(s.undo().is_some());
    row_bytes_equal(&actual(&s), &painted);
    assert_eq!(g.errors(), 0);
}

// The only paint rows consumed are lower and upper, and their own
// masks. For the group case a third locked child remains entirely outside
// that pair. Make both masks nontrivial actual native raster sources.
fn locked_merge_mask_rows(s: &CanvasSession, grouped: bool, lock_upper: bool) -> ([LayerId; 5], LayerId, LayerId) {
    let unrelated = s.shared.lock().doc.current();
    let lower = LayerId(s.add_layer());
    s.set_color(0.15, 0.35, 0.8);
    assert!(s.fill_layer(lower.0));
    let group = grouped.then(|| LayerId(s.combine_down(lower.0).unwrap()));
    let upper = LayerId(s.add_layer());
    let upper_mask = LayerId(s.add_mask(upper.0).unwrap());
    s.set_color(0.3, 0.3, 0.3);
    assert!(s.fill_layer(upper_mask.0));
    let lower_mask = LayerId(s.add_mask(lower.0).unwrap());
    s.set_color(0.7, 0.7, 0.7);
    assert!(s.fill_layer(lower_mask.0));
    let locked = if lock_upper { upper_mask } else { lower_mask };
    assert!(s.set_layer_locked(unrelated.0, true));
    assert!(s.set_layer_locked(locked.0, true));
    assert!(s.select_layer(upper.0));
    let request = group.unwrap_or(upper);
    let st = s.shared.lock();
    assert_eq!(st.doc.merge_down_pair(request), Some((upper, lower)));
    assert_eq!(st.doc.admitted_merge_down_pair(request), None);
    assert!(!st.doc.is_locked(upper) && !st.doc.is_locked(lower));
    assert!(st.doc.is_locked(locked));
    if let Some(group) = group {
        assert!(st.doc.destructive_unit_locked(group) && !st.doc.is_locked(group));
    }
    ([unrelated, lower, upper, lower_mask, upper_mask], request, locked)
}

fn locked_merge_mask_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    use crate::layers::LayerOption;
    let g = gpu().expect("native locked Merge Down mask custody requires GPU"); // i18n: literal
    for (grouped, lock_upper) in [(false, true), (true, false)] {
        let s = new_canvas(&g, 96, 96);
        let ([unrelated, lower, upper, lower_mask, upper_mask], request, locked) =
            locked_merge_mask_rows(&s, grouped, lock_upper);
        assert!(!s.layer_options(request.0).iter().any(|r| r.option == LayerOption::MergeDown));
        s.set_brush_size(0.19);
        s.set_brush_opacity(0.84);
        let recipe = WetSettings {
            continuous_contact: true,
            stroke_load: 100_000,
            binder_share: 512,
            deposit: 340,
            mobility: 0,
            pickup: 0,
            drag: 0,
            leveling: 0,
            ..WetSettings::default()
        };
        let activate = || {
            assert!(if palette.is_some() {
                s.set_bound_wet_material_settings(recipe, palette.clone(), curing)
            } else {
                s.set_wet_material_settings(Some(recipe))
            })
        };
        activate();
        draw(&s, points(21., 100.));
        if curing.is_some() {
            assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 192));
        }
        let seeded = actual(&s);
        for mask in [lower_mask, upper_mask] {
            assert!(seeded.layers.iter().find(|r| r.0 == mask).unwrap().2.iter().any(|&v| v != 255));
        }
        let next = points(43., 500.);
        draw(&s, next);
        let reference = actual(&s);
        let receipt = s.wet_material_receipt().unwrap();
        let age = s.wet_cohort_receipt();
        assert!(receipt.deposited > 0);
        assert!(s.undo().is_some());
        activate();
        let before = actual(&s);
        same_material(&before, &seeded, upper);
        assert_eq!(before.history.1, 1);
        let prior_receipt = s.wet_material_receipt();
        let prior_age = s.wet_cohort_receipt();

        s.stroke_begin(PointerKind::Stylus, vec![next[0]]);
        s.shared.set_frames_take_pen(true);
        s.stroke_add(next[1..3].to_vec());
        s.stroke_predict(vec![PenSample { x: 91., y: 91., pressure: 1., ..next[2] }]);
        let waiting = queue(&s);
        let pending = || {
            let st = s.shared.lock();
            let p = st.wet_pending.as_ref().unwrap();
            (
                (p.settings, p.tool, p.layer, p.canvas, p.version, p.pointer),
                p.samples.clone(),
                p.input.clone(),
                p.pressing,
                p.preparation.clone(),
                p.binding.clone(),
                p.refused,
                st.wet_notice.clone(),
            )
        };
        let captured = pending();
        assert!(!s.merge_down(request.0));
        assert_eq!(actual(&s), before);
        assert!(pending() == captured);
        assert_eq!(queue(&s), waiting);
        assert!(s.shared.input_waiting() && s.shared.stroke_open.load(Ordering::Acquire));
        assert_eq!(s.wet_material_receipt(), prior_receipt);
        assert_eq!(s.wet_cohort_receipt(), prior_age);
        assert_eq!(s.shared.lock().doc.mask_of(upper), Some(upper_mask));
        assert_eq!(s.shared.lock().doc.mask_of(lower), Some(lower_mask));

        // The genuine pen that a refused Merge Down must not cancel.
        assert!(!s.stroke_lift(vec![next[3]]));
        let painted = actual(&s);
        s.shared.set_frames_take_pen(false);
        let _ = s.shared.take_lift_ended();
        same_material(&painted, &reference, upper);
        assert_eq!(painted.history.0, before.history.0 + 1);
        assert_eq!(painted.history.1, 0);
        assert_eq!(s.wet_material_receipt(), Some(receipt));
        assert_eq!(s.wet_cohort_receipt(), age);

        // Unlocking exactly the consumed mask allows the old merge,
        // even while the requested group contains an unrelated locked row.
        assert!(s.set_layer_locked(locked.0, false));
        assert!(s.layer_options(request.0).iter().any(|r| r.option == LayerOption::MergeDown));
        let before_merge = actual(&s);
        let image = composite(&s);
        let mut expected = before_merge.document.clone();
        assert!(expected.finish_merge_down(request));
        assert!(s.merge_down(request.0));
        let merged = actual(&s);
        assert_eq!(merged.document, expected);
        assert_eq!(merged.history.0, before_merge.history.0 + 1);
        assert!(merged.document.layer(unrelated).is_some_and(|l| l.locked));
        for removed in [upper, upper_mask, lower_mask] {
            assert!(merged.document.layer(removed).is_none());
            assert!(!merged.layers.iter().any(|r| r.0 == removed));
        }
        assert!(merged.layers.iter().find(|r| r.0 == lower).unwrap().3.is_none());
        assert!(s.undo().is_some());
        let restored = actual(&s);
        let mut expected = before_merge.document.clone();
        expected.keep_ids_from(&restored.document);
        assert_eq!(restored.document, expected);
        assert_eq!(restored.document.mask_of(lower), Some(lower_mask));
        assert_eq!(restored.document.mask_of(upper), Some(upper_mask));
        row_bytes_equal(&restored, &before_merge);
        same_material(&restored, &before_merge, upper);
        assert_eq!(composite(&s), image);
        assert!(s.redo().is_some());
        let redone = actual(&s);
        assert_eq!(redone.document, merged.document);
        row_bytes_equal(&redone, &merged);
        assert_eq!(g.errors(), 0);
    }
}

#[test]
fn actual_locked_merge_down_masks_preserve_legacy_material_pen_and_restore_both_masks() {
    locked_merge_mask_fixture(None, None);
}

#[test]
#[ignore = "requires actual native GPU and original local CIE source files"] // i18n: literal
fn actual_locked_merge_down_masks_preserve_aged_material_pen_and_restore_both_masks() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    locked_merge_mask_fixture(Some(palette), Some(CureSettings::default()));
}

#[test]
fn actual_locked_merge_down_masks_preserve_ordinary_pen_and_redo() {
    let g = gpu().expect("native ordinary Merge Down mask admission requires GPU"); // i18n: literal
    for (grouped, lock_upper) in [(false, false), (true, true)] {
        let s = new_canvas(&g, 96, 96);
        crate::tests::no_streamline(&s);
        let ([_, _, upper, _, _], request, _) = locked_merge_mask_rows(&s, grouped, lock_upper);
        s.set_brush_size(0.19);
        s.set_color(0.8, 0.1, 0.2);
        draw(&s, points(21., 100.));
        assert!(s.undo().is_some());
        let before = actual(&s);
        assert_eq!(before.history.1, 1);
        let p = points(43., 500.);
        s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
        s.stroke_add(vec![p[1]]);
        let (history, revision) = {
            let st = s.shared.lock();
            assert!(st.stroke.is_some());
            (st.canvas.as_ref().unwrap().history_at(), st.revision)
        };
        assert!(!s.merge_down(request.0));
        {
            let st = s.shared.lock();
            assert!(st.stroke.is_some());
            assert_eq!(st.doc, before.document);
            assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
            assert_eq!(st.revision, revision);
        }
        s.stroke_add(vec![p[2]]);
        s.stroke_end(vec![p[3]]);
        let after = actual(&s);
        assert_eq!(after.history.0, before.history.0 + 1);
        assert_eq!(after.history.1, 0);
        let row = |pic: &Actual| pic.layers.iter().position(|r| r.0 == upper).unwrap();
        assert_ne!(after.layers[row(&after)].2, before.layers[row(&before)].2);
        assert_eq!(g.errors(), 0);
    }
}

#[test]
fn actual_unshown_new_mask_has_white_pixels_on_initial_canvas_and_save_reopen() {
    use crate::history_size_tests::{folder, opened, show, text};

    let g = gpu().expect("native initial white-mask custody requires GPU"); // i18n: literal
    for save_first in [false, true] {
        let s = CanvasSession::new(48, 40);
        let owner = s.shared.lock().doc.current();
        let mask = LayerId(s.add_mask(owner.0).unwrap());
        {
            let st = s.shared.lock();
            assert!(st.canvas.is_none());
            assert_eq!(st.doc.mask_of(owner), Some(mask));
            // A wholly new document previously discarded this source
            // because there were no other pending opened pixels.
            let [(id, crate::project::Opened::Pixels(white))] = st.pending_pixels.as_slice() else {
                panic!("actual pending white-mask source missing"); // i18n: literal
            };
            assert_eq!(*id, mask);
            assert_eq!(white.len(), 48 * 40 * 4);
            assert!(white.iter().all(|&v| v == 255));
        }
        let path = folder("initial-white-mask");
        let s = if save_first {
            s.save(text(&path)).unwrap();
            drop(s);
            opened(&path, &g)
        } else {
            show(&s, &g);
            s
        };
        let initial = actual(&s);
        let white = initial.layers.iter().find(|r| r.0 == mask).unwrap();
        assert_eq!(white.2, vec![255; 48 * 40 * 4]);
        assert!(white.3.is_none());
        assert!(s.shared.lock().pending_pixels.is_empty());
        assert!(s.select_layer(owner.0));
        s.set_color(1., 0., 0.);
        assert!(s.fill_layer(owner.0));
        // The actual shader's mask luma must show the full red owner,
        // not the transparent texture that masked it before this fix.
        let red = composite(&s);
        assert!(red.as_chunks::<4>().0.iter().all(|p| *p == [255, 0, 0, 255]));
        assert!(s.select_layer(mask.0));
        s.set_color(0., 0., 0.);
        assert!(s.fill_layer(mask.0));
        let hidden = composite(&s);
        assert!(hidden.as_chunks::<4>().0.iter().all(|p| *p == [255, 255, 255, 255]));
        assert!(s.undo().is_some());
        assert_eq!(composite(&s), red);
        drop(s);
        if save_first {
            std::fs::remove_dir_all(path).unwrap();
        }
    }
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_redundant_numeric_and_row_reorder_do_not_finish_an_ordinary_pen() {
    let g = gpu().expect("actual ordinary reorder GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    crate::tests::no_streamline(&s);
    let rows = reorder_rows(&s);
    s.set_color(0.9, 0.15, 0.1);
    s.set_brush_size(0.19);
    let blank = actual(&s);
    let p = points(43., 100.);
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    let (history, revision) = {
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        (st.canvas.as_ref().unwrap().history_at(), st.revision)
    };
    redundant_reorders(&s, rows, |changed| {
        assert!(!changed);
        let st = s.shared.lock();
        assert!(st.stroke.is_some());
        assert_eq!(st.doc, blank.document);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), history);
        assert_eq!(st.revision, revision);
    });
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let painted = actual(&s);
    assert_eq!(painted.history.0, blank.history.0 + 1);
    let owner = rows[1];
    assert_ne!(
        painted.layers.iter().find(|r| r.0 == owner).unwrap().2,
        blank.layers.iter().find(|r| r.0 == owner).unwrap().2
    );
    assert_eq!(g.errors(), 0);
}
