//! Real native settled material input keeps its admitted Paint tool.
//! A chosen or borrowed next tool is not a new material admission.
use super::*;
use crate::history_size_tests::{gpu, new_canvas};
use crate::{GestureAction, TouchSettings};
use menrva_engine::document::Document;
use menrva_gpu::{Gpu, LayerStore};
use std::sync::{Arc, atomic::Ordering};

#[derive(Debug, PartialEq)]
struct Actual {
    canvas: u64,
    document: Document,
    history: (usize, usize, u64),
    revision: u64,
    version: u64,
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
        store.as_ref().map(|r| r.planes.iter().map(|id| c.read_layer(g, *id).unwrap()).collect()).unwrap_or_default();
    Actual {
        canvas: c.id(),
        document: st.doc.clone(),
        history: c.history_at(),
        revision: st.revision,
        version: c.layer_version(layer),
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
fn recipe() -> WetSettings {
    WetSettings {
        continuous_contact: true,
        stroke_load: 90_000,
        binder_share: t::ONE / 2,
        deposit: t::ONE / 3,
        drag: 0,
        leveling: 0,
        pickup: 0,
        ..WetSettings::default()
    }
}
fn activate(s: &CanvasSession, palette: &Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    if palette.is_some() {
        assert!(s.set_bound_wet_material_settings(recipe(), palette.clone(), curing));
    } else {
        assert!(s.set_wet_material_settings(Some(recipe())));
    }
}
fn points(y: f32, time: f64) -> [PenSample; 4] {
    let pen =
        |x, pressure, dt| PenSample { x, y, pressure, tilt: 0.47, orientation: 0.6, roll: 0.1, time_ms: time + dt };
    [pen(26., 0.42, 0.), pen(32., 0.9, 10.), pen(39., 0.55, 20.), pen(47., 0.83, 30.)]
}
fn draw(s: &CanvasSession, p: [PenSample; 4]) {
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
}
fn touch_draw(s: &CanvasSession, id: u64, p: [PenSample; 4]) {
    s.touch_down(id, PointerKind::Stylus, vec![p[0]]);
    s.touch_move(id, vec![p[1]]);
    s.touch_move(id, vec![p[2]]);
    s.touch_up(id, vec![p[3]]);
}
fn setup(g: &Gpu) -> Arc<CanvasSession> {
    let s = new_canvas(g, 96, 96);
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.84);
    s.set_touch_settings(TouchSettings {
        pen_button: Some(GestureAction::Erase),
        draw_and_hold: false,
        ..TouchSettings::default()
    });
    s
}

fn direct_tool_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native chosen material tool fixture requires GPU"); // i18n: literal
    let s = setup(&g);
    activate(&s, &palette, curing);
    draw(&s, points(21., 100.));
    let seed = actual(&s);
    let p = points(43., 200.);
    draw(&s, p);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert!(receipt.deposited > 0);
    assert_ne!(reference.raw, seed.raw);
    assert!(s.undo().is_some());

    for (tool, frames) in [(ToolKind::Erase, false), (ToolKind::Smudge, true)] {
        s.set_tool(ToolKind::Paint);
        activate(&s, &palette, curing);
        let before = actual(&s);
        assert_eq!(before.history.1, 1);
        let previous_receipt = s.wet_material_receipt();
        let previous_age = s.wet_cohort_receipt();
        s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
        s.shared.set_frames_take_pen(frames);
        s.stroke_add(vec![p[1]]);
        let captured = {
            let st = s.shared.lock();
            let pending = st.wet_pending.as_ref().unwrap();
            assert_eq!(pending.tool, ToolKind::Paint);
            (
                pending.settings,
                pending.tool,
                pending.pointer,
                pending.diameter.to_bits(),
                pending.opacity.to_bits(),
                pending.pressing,
                pending.samples.clone(),
                pending.layer,
                pending.canvas,
                pending.version,
            )
        };
        s.set_tool(tool);
        s.set_brush_size(0.12);
        s.set_brush_opacity(0.35);
        {
            let st = s.shared.lock();
            assert_eq!((st.tool, st.previous_tool), (tool, Some(ToolKind::Paint)));
            let pending = st.wet_pending.as_ref().unwrap();
            assert_eq!(
                (
                    pending.settings,
                    pending.tool,
                    pending.pointer,
                    pending.diameter.to_bits(),
                    pending.opacity.to_bits(),
                    pending.pressing,
                    pending.samples.clone(),
                    pending.layer,
                    pending.canvas,
                    pending.version,
                ),
                captured,
            );
        }
        assert!(actual(&s) == before, "choosing the next tool must not change unsettled material or history");
        assert_eq!(s.wet_material_receipt(), previous_receipt);
        assert_eq!(s.wet_cohort_receipt(), previous_age);
        s.stroke_add(vec![p[2]]);
        if frames {
            assert!(s.shared.input_waiting());
            assert!(!s.stroke_lift(vec![p[3]]));
            // The real native lock orders this already queued lift.
            assert!(s.shared.lock().wet_pending.is_none());
            assert!(!s.shared.lift_waits());
            let _ = s.shared.take_lift_ended();
        } else {
            s.stroke_end(vec![p[3]]);
        }
        s.shared.set_frames_take_pen(false);
        let completed = actual(&s);
        same_material(&completed, &reference);
        assert_eq!(s.wet_material_receipt(), Some(receipt));
        assert_eq!(s.wet_cohort_receipt(), age);
        assert_eq!(completed.history.0, before.history.0 + 1);
        assert_eq!(completed.history.1, 0);
        assert_eq!(s.info().tool, tool);
        assert_eq!(s.shared.lock().previous_tool, Some(ToolKind::Paint));

        // The chosen non-Paint tool is still authoritative for a new
        // Begin. No previously admitted Paint authority leaks to it.
        let later = points(69., 400.);
        s.stroke_begin(PointerKind::Stylus, vec![later[0]]);
        assert!(s.shared.lock().wet_pending.is_none());
        s.stroke_add(later[1..3].to_vec());
        s.stroke_end(vec![later[3]]);
        let (why, error) = s.take_wet_material_notice().unwrap();
        assert!(error);
        assert_eq!(why, "Choose Paint for Wet Material.");
        assert_eq!(actual(&s), completed);
        assert_eq!(s.wet_material_receipt(), Some(receipt));
        assert_eq!(s.wet_cohort_receipt(), age);
        assert!(s.undo().is_some());
    }
    // A valid open held pen captures Paint during its actual Begin on
    // replay, even though the newer direct selector is restored after
    // replay. The later physical lift owns the original material stroke.
    s.set_tool(ToolKind::Paint);
    activate(&s, &palette, curing);
    let held_before = actual(&s);
    let step = s.plugin_step();
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    s.set_tool(ToolKind::Smudge);
    assert!(s.shared.lock().wet_pending.is_none());
    drop(step);
    {
        let st = s.shared.lock();
        assert_eq!(st.tool, ToolKind::Smudge);
        assert_eq!(st.wet_pending.as_ref().unwrap().tool, ToolKind::Paint);
        assert!(st.held_wet_material_input());
    }
    assert_eq!(actual(&s), held_before);
    s.stroke_add(vec![p[2]]);
    s.stroke_end(vec![p[3]]);
    let held_completed = actual(&s);
    same_material(&held_completed, &reference);
    assert_eq!(held_completed.history.0, held_before.history.0 + 1);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    assert_eq!(s.info().tool, ToolKind::Smudge);
    assert!(!s.shared.lock().held_wet_material_input());
    assert!(s.undo().is_some());

    s.set_tool(ToolKind::Paint);
    activate(&s, &palette, curing);
    let before = actual(&s);
    let prior_receipt = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    // The captured tool is the only changed admission check. A real,
    // unsupported assist change during the pen still refuses the edit.
    s.stroke_begin(PointerKind::Stylus, vec![p[0]]);
    s.stroke_add(vec![p[1]]);
    s.set_tool(ToolKind::Erase);
    s.set_stroke_assist(true);
    s.stroke_end(vec![p[3]]);
    s.set_stroke_assist(false);
    let (why, error) = s.take_wet_material_notice().unwrap();
    assert!(error);
    assert_eq!(why, "Wet Material does not yet admit drawing assist.");
    assert_eq!(actual(&s), before);
    assert_eq!(s.wet_material_receipt(), prior_receipt);
    assert_eq!(s.wet_cohort_receipt(), prior_age);
    assert_eq!(g.errors(), 0);
}

fn borrowed_tool_fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>) {
    let g = gpu().expect("native borrowed material tool fixture requires GPU"); // i18n: literal
    let reference = setup(&g);
    activate(&reference, &palette, curing);
    touch_draw(&reference, 1, points(21., 100.));
    let seed = actual(&reference);
    assert_eq!(seed.raw.len(), 7);
    let p = points(43., 200.);
    touch_draw(&reference, 2, p);
    let completed_reference = actual(&reference);
    let receipt = reference.wet_material_receipt().unwrap();
    let age = reference.wet_cohort_receipt();
    assert_ne!(completed_reference.raw, seed.raw);

    // Fresh identical native sessions preserve the exact input clock
    // and starting material. Exercise the actual Touch/Pen button route,
    // both ordinary delivery and queued tool-in-turn controls.
    for frames in [false, true] {
        let s = setup(&g);
        activate(&s, &palette, curing);
        touch_draw(&s, 1, points(21., 100.));
        let before = actual(&s);
        same_material(&before, &seed);
        let previous_tool = s.shared.lock().previous_tool;
        s.touch_down(2, PointerKind::Stylus, vec![p[0]]);
        s.shared.set_frames_take_pen(frames);
        s.touch_move(2, vec![p[1]]);
        assert!(s.touch_pen_button(false, p[1].x, p[1].y).is_empty());
        assert_eq!(s.info().tool, ToolKind::Erase);
        {
            let st = s.shared.lock();
            assert_eq!(st.previous_tool, previous_tool);
            assert_eq!(st.wet_pending.as_ref().unwrap().tool, ToolKind::Paint);
        }
        s.touch_move(2, vec![p[2]]);
        s.touch_up(2, vec![p[3]]);
        let completed = actual(&s); // take the real queued lift, if any
        s.shared.set_frames_take_pen(false);
        let _ = s.shared.take_lift_ended();
        assert!(!s.shared.lift_waits());
        assert!(!s.shared.stroke_open.load(Ordering::Acquire));
        same_material(&completed, &completed_reference);
        assert_eq!(s.wet_material_receipt(), Some(receipt));
        assert_eq!(s.wet_cohort_receipt(), age);
        assert_eq!(completed.history.0, before.history.0 + 1);
        assert_eq!(s.info().tool, ToolKind::Erase, "the borrow is still held for the next gesture");
        assert!(s.touch_pen_button_up(false));
        assert_eq!(s.info().tool, ToolKind::Paint);
        assert_eq!(s.shared.lock().previous_tool, previous_tool);

        // Conversely, a pen that BEGINS with the borrowed eraser never
        // enters Wet Material. Giving the tool back before lift is not
        // allowed to manufacture an admitted material stroke.
        let later = points(69., 400.);
        assert!(s.touch_pen_button(false, later[0].x, later[0].y).is_empty());
        s.touch_down(3, PointerKind::Stylus, vec![later[0]]);
        assert!(s.shared.lock().wet_pending.is_none());
        assert!(s.touch_pen_button_up(false));
        assert_eq!(s.info().tool, ToolKind::Paint);
        s.touch_move(3, later[1..3].to_vec());
        s.touch_up(3, vec![later[3]]);
        assert_eq!(actual(&s), completed);
        assert_eq!(s.wet_material_receipt(), Some(receipt));
        assert_eq!(s.wet_cohort_receipt(), age);
        assert_eq!(s.shared.lock().previous_tool, previous_tool);
        assert_eq!(g.errors(), 0);
    }
}

#[test]
fn actual_wet_paint_keeps_admitted_tool_during_direct_choice_or_pen_borrow() {
    direct_tool_fixture(None, None);
    borrowed_tool_fixture(None, None);
}
#[test]
#[ignore = "requires native GPU and exact original CIE reference files"] // i18n: literal
fn actual_bound_and_chronological_paint_keep_admitted_tool_during_choice_or_borrow() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    for cure in [None, Some(CureSettings::default())] {
        direct_tool_fixture(Some(palette.clone()), cure);
        borrowed_tool_fixture(Some(palette.clone()), cure);
    }
}
