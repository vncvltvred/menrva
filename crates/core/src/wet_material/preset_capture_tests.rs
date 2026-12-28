//! Actual same-tool brush preset and pressure/contact ownership boundary.
//! RGB brush records are not native Wet Material recipes; an already
//! admitted settled material stroke uses its own captured inputs.
use super::*;
use crate::history_size_tests::{gpu, new_canvas};
use menrva_engine::document::Document;
use menrva_gpu::LayerStore;
use std::sync::{Arc, atomic::Ordering};

#[derive(Debug, PartialEq)]
struct Actual {
    doc: Document,
    canvas: u64,
    owner: LayerId,
    version: u64,
    revision: u64,
    history: (usize, usize, u64),
    visible: Vec<u8>,
    store: LayerStore,
    raw: Vec<Vec<u8>>,
}

fn actual(s: &CanvasSession) -> Actual {
    let mut st = s.shared.lock();
    st.flush();
    let owner = st.doc.current();
    let (c, g) = (st.canvas.as_ref().unwrap(), st.gpu.as_ref().unwrap());
    let store = c.store(owner).unwrap().clone();
    assert_eq!(store.planes.len(), planes::PLANES);
    Actual {
        doc: st.doc.clone(),
        canvas: c.id(),
        owner,
        version: c.layer_version(owner),
        revision: st.revision,
        history: c.history_at(),
        visible: c.read_layer(g, owner).unwrap(),
        raw: store.planes.iter().map(|id| c.read_layer(g, *id).unwrap()).collect(),
        store,
    }
}

fn same_material(a: &Actual, b: &Actual) {
    assert_eq!(a.canvas, b.canvas);
    assert_eq!(a.owner, b.owner);
    assert!(a.visible == b.visible && a.raw == b.raw);
    // After a real undo, a replay can use the retained allocation
    // watermark rather than reissue historical private plane IDs.
    assert_eq!((a.store.kind, &a.store.material), (b.store.kind, &b.store.material));
}

fn assert_stock(before: &Actual, after: &Actual, r: WetReceipt) {
    let extent = planes::Extent::new(96, 96).unwrap();
    let old = planes::validate_full(extent, &before.raw).unwrap();
    let new = planes::validate_full(extent, &after.raw).unwrap();
    for i in 0..t::CHANNELS {
        assert_eq!(
            old.mobile[i] + old.fixed[i] + u64::from(r.source[i]),
            new.mobile[i] + new.fixed[i] + u64::from(r.returned_stock[i])
        );
    }
    assert!(r.deposited > 0 && r.continuous_dabs > 0);
    assert_eq!((r.picked, r.moved, r.fixed), (0, 0, 0));
    assert_eq!(r.deposited + u64::from(r.returned), u64::from(r.introduced));
}

fn points(y: f32, time: f64) -> [PenSample; 4] {
    let pen =
        |x, pressure, dt| PenSample { x, y, pressure, tilt: 0.46, orientation: 0.6, roll: 0.12, time_ms: time + dt };
    [pen(26., 0.31, 0.), pen(34., 0.8, 10.), pen(42., 0.45, 20.), pen(50., 0.92, 30.)]
}

fn draw(s: &CanvasSession, pointer: PointerKind, p: &[PenSample; 4]) {
    s.stroke_begin(pointer, vec![p[0]]);
    s.stroke_add(p[1..3].to_vec());
    s.stroke_end(vec![p[3]]);
}

const A: [f32; 3] = [0.21, 0.75, 0.42];
const B: [f32; 3] = [0.28, 0.86, 0.85];
const C: [f32; 3] = [0.31, 0.94, 0.91];

fn sliders(s: &CanvasSession, [size, opacity, pressure]: [f32; 3]) {
    s.set_brush_size(size);
    s.set_brush_opacity(opacity);
    s.set_brush_pressure(pressure);
}

fn given_sliders(s: &CanvasSession) -> [f32; 3] {
    let st = s.shared.lock();
    assert_eq!(st.tool, ToolKind::Paint);
    let r = st.sliders(ToolKind::Paint);
    [r.size, r.opacity, r.pressure]
}

fn original_input(s: &CanvasSession) {
    s.set_input_settings(0., 0., 0., 0., true, vec![]);
    s.set_pen_pressure_scale(1.);
    s.set_pen_tilt_known(true);
    s.set_speed_distance(1.);
    s.set_finger_pressure(true);
}

fn next_input(s: &CanvasSession) {
    s.set_input_settings(0.15, 0.45, 0.25, 0.12, false, vec![0., 0., 0.35, 0.8, 1., 1.]);
    s.set_pen_pressure_scale(2.5);
    s.set_pen_tilt_known(false);
    s.set_speed_distance(0.4);
}

fn fixture(palette: Option<Arc<crate::spectral_palette::Palette>>, curing: Option<CureSettings>, pointer: PointerKind) {
    let g = gpu().expect("native wet preset ownership fixture requires GPU"); // i18n: literal
    let s = new_canvas(&g, 96, 96);
    // Actual first-party editable catalogue copies, not synthetic brush
    // records or two arbitrary indices chosen from a different library.
    let start = s.add_oil_study_brushes().unwrap() as usize;
    let sets = s.brush_library();
    let a = sets[start + 1].brushes[0].id; // OIL-011 Amber Film
    let b = sets[start + 7].brushes[0].id; // OIL-071 Broad Knife Lay
    assert_ne!(a, b);
    assert!(s.select_brush_by_id(b));
    sliders(&s, B);
    let ordinary_b = s.shared.lock().brush(ToolKind::Paint).clone();
    assert!(s.select_brush_by_id(a));
    sliders(&s, A);
    let ordinary_a = s.shared.lock().brush(ToolKind::Paint).clone();
    assert_ne!(ordinary_a.shape.image, ordinary_b.shape.image);
    assert_ne!(ordinary_a.size_curve, ordinary_b.size_curve);
    assert_ne!(ordinary_a.opacity_curve, ordinary_b.opacity_curve);
    assert_eq!(given_sliders(&s), A);
    original_input(&s);

    // The ordinary installed RGB brush and this explicitly applied
    // virtual native recipe are independent authorities.
    let base = WetSettings {
        continuous_contact: true,
        bristle: WetBristle::Round,
        binder_share: 512,
        mobility: 0,
        drag: 0,
        ..WetSettings::default()
    };
    let hint = |r: WetSettings, id| {
        let authored = if curing.is_some() { r.with_oil_study_aged_flow(id) } else { r.with_oil_study(id, false) };
        authored.unwrap()
    };
    let old_recipe = hint(base, 11);
    let new_recipe =
        hint(WetSettings { bristle: WetBristle::Fan, ribbon_strain: 500, bundle_cohesion: 450, ..base }, 71);
    assert_eq!((old_recipe.stroke_load, old_recipe.deposit), (238_000, 41));
    assert_eq!((new_recipe.stroke_load, new_recipe.deposit), (833_000, t::ONE));
    assert_eq!(old_recipe.bristle, WetBristle::Round);
    assert_eq!(new_recipe.bristle, WetBristle::Fan);
    let activate = |r| {
        if palette.is_some() {
            s.set_bound_wet_material_settings(r, palette.clone(), curing)
        } else {
            s.set_wet_material_settings(Some(r))
        }
    };
    assert!(activate(old_recipe));
    draw(&s, pointer, &points(27., 100.));
    assert!(s.wet_material_receipt().is_some_and(|r| r.deposited > 0 && r.introduced == old_recipe.stroke_load));
    if curing.is_some() {
        assert!(s.advance_bound_wet_material(crate::oil_curing::Environment::default(), 8 * 24));
        assert_eq!(s.bound_wet_material_info().unwrap().clock, 8 * 24);
    }
    let seed = actual(&s);
    let next = points(57., 1000.);
    draw(&s, pointer, &next);
    let reference = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    let age = s.wet_cohort_receipt();
    assert_eq!(receipt.introduced, old_recipe.stroke_load);
    assert_stock(&seed, &reference, receipt);
    assert!(s.undo().is_some());
    assert!(activate(old_recipe));
    let before = actual(&s);
    same_material(&before, &seed);
    assert_eq!(before.history.1, 1);
    let prior_receipt = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();

    let frozen = |p: &Pending| {
        (
            (p.settings, p.tool, p.pointer, p.layer, p.canvas, p.version),
            (
                p.diameter.to_bits(),
                p.opacity.to_bits(),
                p.scale.to_bits(),
                p.rotation.to_bits(),
                p.turns,
                p.canvas_per_point.to_bits(),
            ),
            (p.input.clone(), p.pressing, p.view, p.preparation.clone(), p.binding.clone()),
        )
    };
    s.stroke_begin(pointer, vec![next[0]]);
    let (captured, first_samples, first_diameter, first_input) = {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        assert_eq!(p.settings, old_recipe);
        assert_eq!(p.tool, ToolKind::Paint);
        assert_eq!(p.input, st.input);
        assert_eq!(p.opacity, A[1]);
        assert_eq!(p.diameter, live_oil::diameter(A[0], p.scale).clamp(2., 48.));
        assert_eq!(p.pressing.given, pointer == PointerKind::Finger);
        assert_eq!(p.samples[0].pressure, if pointer == PointerKind::Finger { A[2] } else { next[0].pressure });
        (frozen(p), p.samples.clone(), p.diameter, p.input.clone())
    };
    s.shared.set_frames_take_pen(true);
    s.stroke_add(vec![next[1]]);
    assert!(s.shared.input_waiting());

    // Choose a different actual brush with its own saved sliders,
    // then edit those next-stroke values and the global force/tilt
    // settings. The admitted tool remains Paint throughout.
    assert!(s.select_brush_by_id(b));
    assert_eq!(s.current_brush().id, b);
    assert_eq!(given_sliders(&s), B);
    sliders(&s, C);
    next_input(&s);
    assert_eq!(given_sliders(&s), C);
    let final_input = {
        let st = s.shared.lock();
        assert_eq!(st.input.stabilization, 0.15);
        assert_eq!(st.input.motion_filtering, 0.45);
        assert_eq!(st.input.pressure_scale, 2.5);
        assert_eq!(st.input.speed_distance, 0.4);
        assert!(!st.input.tip_attached && !st.input.tilt_known);
        assert_ne!(st.input.pressure_curve, first_input.pressure_curve);
        assert_ne!(st.input, first_input);
        let p = st.wet_pending.as_ref().unwrap();
        assert!(frozen(p) == captured);
        assert_eq!(p.samples, first_samples);
        st.input.clone()
    };
    // A live native contact/load recipe change has a different contract:
    // explicit refusal until lift, not changing an admitted stroke.
    assert!(!activate(new_recipe));
    let (why, error) = s.take_wet_material_notice().unwrap();
    assert!(error && why.contains("Lift the pen"));
    assert_eq!(s.wet_material_settings(), Some(old_recipe));
    assert!(actual(&s) == before);
    assert_eq!(s.wet_material_receipt(), prior_receipt);
    assert_eq!(s.wet_cohort_receipt(), prior_age);
    {
        let mut st = s.shared.lock();
        s.shared.take_queued_input(&mut st);
        let p = st.wet_pending.as_ref().unwrap();
        assert!(frozen(p) == captured);
        assert_eq!(p.samples.len(), 2);
        assert_eq!(p.samples[0], first_samples[0]);
        assert_eq!(p.samples[1].pressure, if pointer == PointerKind::Finger { A[2] } else { next[1].pressure });
    }
    s.stroke_add(vec![next[2]]);
    s.stroke_predict(vec![PenSample { x: 90., y: 90., pressure: 1., ..next[2] }]);
    assert!(!s.stroke_lift(vec![next[3]]));
    let completed = actual(&s);
    s.shared.set_frames_take_pen(false);
    let _ = s.shared.take_lift_ended();
    assert!(!s.shared.input_waiting() && !s.shared.lift_waits());
    assert!(!s.shared.stroke_open.load(Ordering::Acquire));
    same_material(&completed, &reference);
    assert_stock(&before, &completed, receipt);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    assert_eq!(completed.history.0, before.history.0 + 1);
    assert_eq!(completed.history.1, 0);
    assert_eq!(s.current_brush().id, b);
    assert_eq!(given_sliders(&s), C);

    // Independently demonstrate the RGB library brush itself is not the
    // native bristle recipe: use B before a new Begin, but restore the
    // same original sliders and global input/recipe on the same actual
    // retained source. Its different ordinary curve/shape must not leak
    // into the native material even for this newly admitted stroke.
    assert!(s.undo().is_some());
    let old_source = actual(&s);
    same_material(&old_source, &seed);
    assert_eq!(old_source.history.1, 1);
    assert_eq!(s.current_brush().id, b);
    sliders(&s, A);
    original_input(&s);
    assert!(activate(old_recipe));
    draw(&s, pointer, &next);
    let only_ordinary_b = actual(&s);
    same_material(&only_ordinary_b, &reference);
    assert_stock(&old_source, &only_ordinary_b, receipt);
    assert_eq!(s.wet_material_receipt(), Some(receipt));
    assert_eq!(s.wet_cohort_receipt(), age);
    assert_eq!(only_ordinary_b.history.0, old_source.history.0 + 1);

    // Same starting real material and physical trace again, this time
    // explicitly admit the new native contact recipe after the lift.
    // The next pen must capture the new live brush sliders/input; it
    // must not accidentally persist the old admitted snapshot.
    assert!(s.undo().is_some());
    let same_source = actual(&s);
    same_material(&same_source, &seed);
    assert_eq!(same_source.history.1, 1);
    sliders(&s, C);
    next_input(&s);
    assert_eq!(s.shared.lock().input, final_input);
    assert!(activate(new_recipe));
    assert_eq!(s.wet_material_settings(), Some(new_recipe));
    s.stroke_begin(pointer, vec![next[0]]);
    {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        assert_eq!(p.settings, new_recipe);
        assert_eq!(p.tool, ToolKind::Paint);
        assert_eq!(p.input, final_input);
        assert_eq!(p.opacity, C[1]);
        assert_eq!(p.diameter, live_oil::diameter(C[0], p.scale).clamp(2., 48.));
        assert_ne!(p.diameter, first_diameter);
        assert_eq!(p.pressing.given, pointer == PointerKind::Finger);
        assert_eq!(p.samples[0].pressure, if pointer == PointerKind::Finger { C[2] } else { next[0].pressure });
    }
    s.stroke_add(next[1..3].to_vec());
    s.stroke_end(vec![next[3]]);
    let changed = actual(&s);
    let new_receipt = s.wet_material_receipt().unwrap();
    assert_eq!(new_receipt.introduced, new_recipe.stroke_load);
    assert_ne!(new_receipt.source, receipt.source);
    assert!(changed.raw != reference.raw && changed.visible != reference.visible);
    assert_stock(&same_source, &changed, new_receipt);
    assert_eq!(changed.history.0, same_source.history.0 + 1);
    assert_eq!(changed.history.1, 0);
    assert_eq!(s.current_brush().id, b);
    assert_eq!(given_sliders(&s), C);
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_wet_same_paint_brush_preset_switch_preserves_admitted_recipe_and_force() {
    fixture(None, None, PointerKind::Stylus);
    fixture(None, None, PointerKind::Finger);
}

#[test]
#[ignore = "requires native GPU and original CIE D65 and 1931 2 degree source files"] // i18n: literal
fn actual_bound_aged_same_paint_brush_preset_switch_preserves_material_admission() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    fixture(Some(palette.clone()), None, PointerKind::Finger);
    fixture(Some(palette), Some(CureSettings::default()), PointerKind::Stylus);
}
