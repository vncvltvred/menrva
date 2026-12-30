//! Painting a model carries on only what each frame has changed: the same texels as carrying the
//! whole stroke each time, for a small part of the drawing; and a bench of what it costs.

use std::sync::Arc;
use std::time::{Duration, Instant};

use menrva_engine::geom::IRect;
use menrva_gpu::{Gpu, Orbit, wgpu};

use crate::{CanvasSession, PenSample, PointerKind};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Two parts: a square leaning back and one in front of it over its right, each with its own
/// texture.
const TWO_PARTS: &str = "v -1 -1 0\nv 1 -1 0\nv 1 1 -0.6\nv -1 1 -0.6\nv 0.3 -0.8 0.4\nv 1.2 -0.8 0.4\nv 1.2 0.2 0.4\nv 0.3 0.2 0.4\n\
                         vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n\
                         usemtl a\nf 1/1 2/2 3/3 4/4\nusemtl b\nf 5/1 6/2 7/3 8/4\n";

/// A cube whose every face covers the whole texture.
const CUBE: &str = "v -1 -1 -1\nv 1 -1 -1\nv 1 1 -1\nv -1 1 -1\nv -1 -1 1\nv 1 -1 1\nv 1 1 1\nv -1 1 1\n\
                    vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n\
                    f 1/1 4/4 3/3 2/2\nf 5/1 6/2 7/3 8/4\nf 4/1 8/2 7/3 3/4\n\
                    f 1/1 2/2 6/3 5/4\nf 2/1 3/2 7/3 6/4\nf 1/1 5/2 8/3 4/4\n";

fn sample(x: f32, y: f32, t: f64) -> PenSample {
    PenSample { x, y, pressure: 0.8, tilt: 0.0, orientation: 0.0, time_ms: t, roll: 0.0 }
}

/// A model open in a window, and the window.
struct Shown {
    s: Arc<CanvasSession>,
    gpu: Gpu,
    view: wgpu::TextureView,
    window: (u32, u32),
}

impl Shown {
    fn new(gpu: &Gpu, model: &str, side: u32, window: (u32, u32)) -> Shown {
        let s = CanvasSession::open_model(model.into(), "model.obj".into(), Vec::new(), "Model".into(), side).unwrap();
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test window"),
            size: wgpu::Extent3d { width: window.0, height: window.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        {
            let mut st = s.shared.lock();
            st.window_size = window;
            st.gpu = Some(gpu.clone());
            st.ensure_canvas();
        }
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let shown = Shown { s, gpu: gpu.clone(), view, window };
        shown.frame();
        shown
    }

    /// As it was before: strokes carried on whole each frame, and all the texture's levels made.
    fn carried_whole(self) -> Shown {
        self.s.shared.lock().scene.as_mut().unwrap().view.as_mut().unwrap().carry_whole_each_time(true);
        self
    }

    fn frame(&self) {
        self.s.shared.lock().render_scene(&self.view, FORMAT, self.window, None);
    }

    /// A frame, and the GPU done with it.
    fn frame_done(&self) -> Duration {
        let began = Instant::now();
        self.frame();
        let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        began.elapsed()
    }

    fn turn(&self, yaw: f32) {
        let mut st = self.s.shared.lock();
        let view = st.scene.as_mut().unwrap().view.as_mut().unwrap();
        view.orbit = Orbit { rotation: Orbit::rotation_of(yaw, 0.35), ..view.orbit };
    }

    fn texels_drawn(&self) -> u64 {
        self.s.shared.lock().scene.as_ref().unwrap().view.as_ref().unwrap().texels_drawn()
    }

    /// The current part's colour, roughness and metalness as they are.
    fn textures(&self) -> Vec<Vec<u8>> {
        let mut guard = self.s.shared.lock();
        let st = &mut *guard;
        let canvas = st.canvas.as_mut().unwrap();
        canvas.render(&self.gpu, &mut st.doc, None);
        let mut all = vec![canvas.read_composite(&self.gpu).unwrap()];
        let scene = st.scene.as_mut().unwrap();
        let part = scene.current;
        for set in scene.channels.get_mut(part).into_iter().flatten().flatten() {
            if let Some(canvas) = set.canvas.as_mut() {
                canvas.render(&self.gpu, &mut set.doc, None);
                all.push(canvas.read_composite(&self.gpu).unwrap());
            }
        }
        all
    }

    /// A stroke winding across the window, a frame every five samples (and one with none new), the
    /// model turned under it halfway if `turned`; the textures halfway and at its end.
    fn wind(&self, start: f64, turned: bool) -> [Vec<Vec<u8>>; 2] {
        let (w, h) = (self.window.0 as f32, self.window.1 as f32);
        let at = |i: usize| {
            let t = i as f32 / 60.0;
            sample(w * (0.25 + 0.5 * t), h * (0.5 + 0.2 * (t * 7.0).sin()), start + i as f64 * 8.0)
        };
        self.s.stroke_begin(PointerKind::Stylus, vec![at(0)]);
        let mut halfway = Vec::new();
        for i in 1..60 {
            self.s.stroke_add(vec![at(i)]);
            let advance = (i == 30).then(|| {
                let st = self.s.shared.lock();
                assert!(!self.s.shared.input_waiting());
                let screen = &st.scene.as_ref().unwrap().screen.as_ref().unwrap().1;
                screen.stroke_stamps_queued().then(|| (screen.id(), screen.composites()))
            });
            if i % 5 == 0 {
                self.frame();
            }
            if let Some(advance) = advance {
                self.frame();
                super::settle_model_preview_for_test(&self.s, &self.gpu, advance);
                halfway = self.textures();
                if turned {
                    self.turn(0.5);
                }
            }
        }
        self.s.stroke_end(vec![at(60)]);
        self.frame();
        [halfway, self.textures()]
    }
}

/// A model's screen-space builder supplies the actual pressure-dependent footprint, without
/// the retained flat UV view's scale or turn. Projection and channel changes also retire it.
#[test]
fn actual_model_pressure_cursor_uses_screen_stamps_and_retires_with_owner() {
    use menrva_engine::{geom::Vec2, stroke::StrokeBuilder, view::View};
    use std::f32::consts::FRAC_PI_2;

    let Ok(gpu) = Gpu::headless() else { return eprintln!("SKIPPED MODEL PRESSURE CURSOR NATIVE") };
    let shown = Shown::new(&gpu, CUBE, 256, (256, 256));
    let s = &shown.s;
    s.set_brush_size(0.3);
    {
        let mut st = s.shared.lock();
        let (set, index) = st.brush_ref(st.tool);
        let brush = &mut st.library[set].brushes[index];
        for (key, value) in [
            ("streamline", 0.0),
            ("stabilization", 0.0),
            ("motion_filtering", 0.0),
            ("pen_taper_start", 0.0),
            ("pen_taper_end", 0.0),
            ("shape_rotation", 0.0),
            ("input_style", 1.0),
            ("relative_to_stroke", 0.0),
            ("orient_to_screen", 0.0),
            ("randomized", 0.0),
            ("scatter", 0.0),
            ("pressure_size_response", 0.0),
        ] {
            brush.set_setting(key, value);
        }
        brush.shape.rotation = 0.37;
        brush.pressure_size = 1.0;
        brush.min_size = 0.0;
        brush.pressure_smoothing = 0.0;
    }
    // Establish an actual flat view before returning to the model. The old affine deliberately
    // remains on State, and must not be used by the screen-space stroke.
    let retained_flat = || {
        assert!(s.model_flat());
        let mut st = s.shared.lock();
        let mut view = View::fit((256, 256), (256, 256));
        view.gesture(Vec2::new(128.0, 128.0), Vec2::ZERO, 3.0, FRAC_PI_2);
        st.view = Some(view);
        view
    };
    s.set_model_flat(true);
    let retained = retained_flat();
    s.set_model_flat(false);
    {
        let st = s.shared.lock();
        assert!(st.scene_shown());
        assert_eq!(st.view, Some(retained));
        assert!((retained.zoom() - 3.0).abs() < 1e-6);
        assert!((retained.rotation() - FRAC_PI_2).abs() < 1e-6);
    }
    let low = || {
        (0..12)
            .map(|i| PenSample {
                pressure: 0.2,
                orientation: 0.25,
                ..sample(82.0 + i as f32 * 4.0, 128.0, f64::from(i) * 8.0)
            })
            .collect::<Vec<_>>()
    };
    let high = || {
        (12..26)
            .map(|i| PenSample {
                pressure: 0.8,
                orientation: 1.1,
                ..sample(82.0 + i as f32 * 4.0, 128.0, f64::from(i) * 8.0)
            })
            .collect::<Vec<_>>()
    };
    let check_actual = |screen: bool| {
        let st = s.shared.lock();
        assert_eq!(st.scene_shown(), screen);
        let stamp = st.stroke.as_deref().and_then(StrokeBuilder::newest_stamp).expect("real native stamp");
        let own = st.brush(st.tool).shape.rotation;
        let (zoom, turn) = if screen {
            (1.0, 0.0)
        } else {
            let view = st.view.unwrap();
            (view.zoom(), view.rotation())
        };
        let radius = stamp.radius * zoom;
        let angle = stamp.angle - own + turn;
        assert!(radius.is_finite() && radius > 0.0 && angle.is_finite());
        // Read the public atomics while the actual State is held: they must not wait on it.
        assert_eq!(s.cursor_radius().map(f32::to_bits), Some(radius.to_bits()));
        assert_eq!(s.cursor_turn().to_bits(), angle.to_bits());
        (radius, angle)
    };
    let hovered = s.cursor_hovers(82.0, 128.0, None);
    assert_eq!(hovered, 0.0, "model hover also has no flat canvas turn");
    assert_eq!(s.cursor_radius(), None);
    let blank = shown.textures().remove(0);
    s.stroke_begin(PointerKind::Stylus, Vec::new());
    assert!(s.shared.lock().stroke.as_deref().and_then(StrokeBuilder::newest_stamp).is_none());
    assert_eq!(s.cursor_radius(), None);
    s.stroke_cancel();

    s.stroke_begin(PointerKind::Stylus, low());
    let light = check_actual(true);
    s.stroke_add(high());
    let heavy = check_actual(true);
    assert!(heavy.0 > light.0 * 1.5, "pressure: {light:?} -> {heavy:?}");
    assert!((heavy.1 - light.1).abs() > 0.2, "pen rotation: {light:?} -> {heavy:?}");
    // Model prediction is deliberately not laid; it cannot supply a newer cursor footprint.
    s.stroke_predict(vec![PenSample { pressure: 0.0, orientation: 2.4, ..sample(212.0, 128.0, 240.0) }]);
    assert_eq!(check_actual(true), heavy);
    s.stroke_cancel();
    assert_eq!(s.cursor_radius(), None);
    assert_eq!(s.cursor_turn(), hovered);
    assert_eq!(shown.textures().remove(0), blank, "cancellation kept no texture paint");

    // An ordinary direct lift may first drain a queued move; publication for that last real
    // move must not resurrect a cursor after the model stroke has been kept.
    s.stroke_begin(PointerKind::Stylus, low());
    check_actual(true);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(high());
    assert!(s.shared.input_waiting());
    s.stroke_end(Vec::new());
    s.shared.set_frames_take_pen(false);
    assert!(!s.shared.input_waiting());
    assert!(s.shared.lock().stroke.is_none());
    assert_eq!(s.cursor_radius(), None);
    assert_eq!(s.cursor_turn(), hovered);
    assert_ne!(shown.textures().remove(0), blank, "the real model pen stroke painted texture");
    assert!(s.info().can_undo);

    // A save/export's State::finish_stroke does not have to send a Shared frame. It still
    // retires the real screen footprint.
    s.stroke_begin(PointerKind::Stylus, low());
    check_actual(true);
    s.shared.lock().finish_stroke();
    assert!(s.shared.lock().stroke.is_none());
    assert_eq!(s.cursor_radius(), None);
    assert_eq!(s.cursor_turn(), hovered);

    // Actual projector transitions terminate the previous owner. The returned flat texture
    // uses its own scale and angle, exactly as the ordinary 2D path has always done.
    s.stroke_begin(PointerKind::Stylus, low());
    check_actual(true);
    s.set_model_flat(true);
    assert!(s.model_flat());
    assert!(s.shared.lock().stroke.is_none());
    assert_eq!(s.cursor_radius(), None);
    retained_flat();
    s.stroke_begin(PointerKind::Stylus, low());
    check_actual(false);
    s.shared.set_frames_take_pen(true);
    s.stroke_add(high());
    assert!(s.shared.input_waiting());
    s.stroke_end(Vec::new());
    s.shared.set_frames_take_pen(false);
    assert!(!s.shared.input_waiting());
    assert_eq!(s.cursor_radius(), None);
    s.stroke_begin(PointerKind::Stylus, low());
    check_actual(false);
    s.set_model_flat(false);
    assert!(s.shared.lock().stroke.is_none());
    assert_eq!(s.cursor_radius(), None);
    s.stroke_begin(PointerKind::Stylus, low());
    check_actual(true);
    s.set_model_channel(1);
    assert_eq!(s.model_channel(), 1);
    assert!(s.shared.lock().stroke.is_none());
    assert_eq!(s.cursor_radius(), None);
    assert_eq!(s.cursor_turn(), hovered);

    assert_eq!(gpu.errors(), 0);
    eprintln!(
        "ACTUAL MODEL PRESSURE CURSOR NATIVE: begin/add, screen transform, pressure/angle, cancel, queued model/flat lifts, direct finish, flat/channel transitions"
    );
}

fn differs(a: &[Vec<u8>], b: &[Vec<u8>]) -> Vec<(usize, u8)> {
    assert_eq!(a.len(), b.len(), "as many textures");
    a.iter()
        .zip(b)
        .map(|(a, b)| {
            assert_eq!(a.len(), b.len());
            a.iter().zip(b).fold((0, 0), |(n, most), (a, b)| (n + usize::from(a != b), most.max(a.abs_diff(*b))))
        })
        .collect()
}

/// A stroke carried onto a model only where each frame changed it lands on the same texels as one
/// carried on whole each frame, colour, roughness and metalness, byte for byte: while it is drawn,
/// once it is kept, after the model turned under it, after one over it, and undone. With the brush
/// as it comes, a smudge (which changes what is under it) and an eraser; on a model whose faces
/// share texels too, and painting through it.
#[test]
fn actual_model_flat_uv_refuses_oil_stores_but_keeps_ordinary_paint() {
    use crate::{
        live_oil::OilReliefPreset,
        oil_curing::Environment,
        wet_material::{CureSettings, WetSettings},
    };
    let Ok(gpu) = Gpu::headless() else { return eprintln!("SKIPPED MODEL OIL ADMISSION NATIVE") };
    let shown = Shown::new(&gpu, CUBE, 64, (400, 300));
    let s = &shown.s;
    let id = menrva_engine::document::LayerId(s.add_layer());
    assert_ne!(id.0, 0);
    let guard = "Oil material stores are not yet supported on model texture sets.";
    let actual = || {
        let mut st = s.shared.lock();
        let st = &mut *st;
        let canvas = st.canvas.as_mut().unwrap();
        canvas.render(&gpu, &mut st.doc, None);
        assert!(canvas.stores().iter().all(|(_, v)| !menrva_gpu::is_oil_kind(v.kind)));
        (canvas.read_layer(&gpu, id).unwrap(), canvas.steps_made())
    };
    let before = actual();
    assert!(before.0.iter().all(|&v| v == 0), "real newly added blank model layer");
    for flat in [false, true] {
        s.set_model_flat(flat);
        shown.frame();
        assert_eq!(s.model_flat(), flat);
        assert!(!s.set_live_oil_preset(Some(OilReliefPreset::Body)));
        assert_eq!(s.take_live_oil_notice(), Some((guard.into(), true)));
        assert!(s.live_oil_preset().is_none());
        let wet = WetSettings::default();
        assert!(!s.set_wet_material_settings(Some(wet)));
        assert_eq!(s.take_wet_material_notice(), Some((guard.into(), true)));
        assert!(!s.set_bound_wet_material_settings(wet, None, None));
        assert_eq!(s.take_wet_material_notice(), Some((guard.into(), true)));
        let aged = WetSettings { drag: 0, leveling: 0, pickup: 0, ..wet };
        assert!(!s.set_bound_wet_material_settings(aged, None, Some(CureSettings::default())));
        assert_eq!(s.take_wet_material_notice(), Some((guard.into(), true)));
        assert!(!s.apply_wet_setting_target(12345));
        assert_eq!(s.take_wet_material_notice(), Some((guard.into(), true)));
        assert!(!s.advance_bound_wet_material(Environment::default(), 1));
        assert_eq!(s.take_wet_material_notice(), Some((guard.into(), true)));
        assert!(s.wet_material_settings().is_none());
        assert!(s.wet_prepared_palette().is_none());
        assert_eq!(actual(), before, "refusal must not edit actual raw texture or history");
    }
    // Actual ordinary UV paint remains admitted, not a blanket model refusal.
    assert!(s.model_flat());
    s.set_color(0.9, 0.2, 0.1);
    s.set_brush_size(0.20);
    s.stroke_begin(PointerKind::Stylus, vec![sample(200., 150., 100.)]);
    s.stroke_add(vec![sample(204., 150., 108.)]);
    s.stroke_end(vec![sample(208., 150., 116.)]);
    let painted = actual();
    assert_ne!(painted.0, before.0);
    assert!(painted.0.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
    assert!(painted.1 > before.1);
    assert_eq!(gpu.errors(), 0);
    eprintln!("MODEL OIL ADMISSION NATIVE EXECUTED: real shown and flat model refusal, ordinary UV paint intact");
}

#[test]
fn actual_model_albedo_region_palette_exact_source_set_channel_and_stale_refusal() {
    use crate::{
        ScientificRoute, ScientificSnapshotError, ScientificSource,
        scientific_analysis::{AnalysisOptions, Region},
    };
    let Ok(gpu) = Gpu::headless() else { return eprintln!("SKIPPED MODEL ALBEDO REGION PALETTE NATIVE") };
    let shown = Shown::new(&gpu, TWO_PARTS, 64, (400, 300));
    let s = &shown.s;
    assert_eq!(s.model_info().unwrap().texture_sets.len(), 2);
    assert!(s.set_model_texture(0, 0, [180, 31, 57, 255].repeat(64 * 64)));
    assert!(s.set_model_texture(1, 0, [17, 93, 201, 255].repeat(64 * 64)));
    shown.frame();
    let owner = crate::Palettes::in_memory();
    let n = owner.list().len();
    let src = ScientificSource::ModelAlbedo;
    let opts = AnalysisOptions::new(Region { x: 5, y: 7, width: 11, height: 13 });
    let capture = || {
        shown.frame();
        match s.scientific_snapshot(src) {
            Ok(v) => v,
            Err(ScientificSnapshotError::Changed) => {
                shown.frame();
                s.scientific_snapshot(src).expect("actual settled texture capture")
            }
            Err(e) => panic!("current model albedo source refused: {e}"),
        }
    };
    shown.frame();
    let before = (s.edits(), s.color(), s.layers(), s.current_brush(), shown.textures());
    let a = capture();
    assert_eq!(a.stamp.route, ScientificRoute::ModelAlbedoSrgb);
    assert_eq!(a.stamp.model_texture_set(), Some(0));
    assert_eq!(&a.pixels.rgba, before.4.first().unwrap());
    let d = s.prepare_scientific_region_palette(&a, &opts).unwrap();
    assert_eq!(d.entries().len(), 1);
    assert_eq!(d.entries()[0].rgb, 0xb41f39);
    assert_eq!(d.entries()[0].count, 143);
    assert_eq!(d.entries()[0].weight, 143 * 255);
    let nearest = crate::munsell::nearest(0xb41f39).unwrap();
    assert_eq!(d.entries()[0].nearest, nearest.0);
    assert_eq!(d.entries()[0].delta_e00, nearest.1);
    // Unchanged actual owner, changed public bytes are not a native receipt.
    let mut forged = a.clone();
    forged.pixels.rgba[0] ^= 1;
    assert!(s.prepare_scientific_region_palette(&forged, &opts).is_err());
    assert_eq!(owner.list().len(), n);
    // Prepare is read-only; explicit writes use the existing palette owner.
    assert!(s.save_scientific_region_palette(&owner, &d, false).unwrap().added);
    assert!(s.save_scientific_region_palette(&owner, &d, true).unwrap().added);
    let list = owner.list();
    assert_eq!(list.len(), n + 2);
    assert_eq!(list[n].colors.iter().flatten().copied().collect::<Vec<_>>(), [0xb41f39]);
    assert_eq!(
        list[n + 1].colors.iter().flatten().copied().collect::<Vec<_>>(),
        [crate::munsell::chips().get(nearest.0).unwrap().rgb]
    );
    assert_eq!((s.edits(), s.color(), s.layers(), s.current_brush(), shown.textures()), before);

    // Data channels may contain genuine native grey values, but are not
    // scientifically valid display-color snapshots or palette owners.
    s.set_model_flat(true);
    for channel in [1, 2] {
        s.set_model_channel(channel);
        shown.frame();
        assert_eq!(s.model_channel(), channel);
        assert!(matches!(s.scientific_snapshot(src), Err(ScientificSnapshotError::ModelColorOnly)));
        assert!(matches!(s.scientific_snapshot(ScientificSource::Canvas), Err(ScientificSnapshotError::FlatOnly)));
        assert!(s.save_scientific_region_palette(&owner, &d, true).is_err());
        assert!(s.prepare_scientific_region_palette(&a, &opts).is_err());
        assert_eq!(owner.list().len(), n + 2);
    }
    s.set_model_channel(0);
    s.set_model_flat(false);
    shown.frame();
    s.choose_texture_set(1);
    shown.frame();
    let b = capture();
    assert_eq!(b.stamp.model_texture_set(), Some(1));
    assert_ne!(b.stamp, a.stamp);
    assert!(s.save_scientific_region_palette(&owner, &d, false).is_err());
    assert!(s.prepare_scientific_region_palette(&a, &opts).is_err());
    let second = s.prepare_scientific_region_palette(&b, &opts).unwrap();
    assert_eq!(second.entries().len(), 1);
    assert_eq!(second.entries()[0].rgb, 0x115dc9);
    assert!(s.save_scientific_region_palette(&owner, &second, false).unwrap().added);
    assert_eq!(owner.list().len(), n + 3);
    assert_eq!(owner.list()[n + 2].colors.iter().flatten().copied().collect::<Vec<_>>(), [0x115dc9]);
    assert_eq!(capture().pixels, b.pixels);
    let foreign = Shown::new(&gpu, TWO_PARTS, 64, (400, 300));
    assert!(foreign.s.save_scientific_region_palette(&owner, &second, false).is_err());
    assert!(foreign.s.prepare_scientific_region_palette(&b, &opts).is_err());
    assert_eq!(owner.list().len(), n + 3);
    assert_eq!(gpu.errors(), 0);
    eprintln!(
        "MODEL ALBEDO REGION PALETTE NATIVE EXECUTED: actual texture RGB and Munsell owner, immutable source, stale channel/set and foreign refusal"
    );
}

#[test]
fn actual_model_albedo_scientific_texture_owner_and_view_independence() {
    use crate::{ScientificRoute, ScientificSnapshotError, ScientificSource, scientific_analysis::Encoding};
    let Ok(gpu) = Gpu::headless() else { return eprintln!("SKIPPED MODEL ALBEDO SCIENTIFIC NATIVE") };
    let shown = Shown::new(&gpu, TWO_PARTS, 64, (400, 300));
    let s = &shown.s;
    assert_eq!(s.model_info().unwrap().texture_sets.len(), 2);
    assert!(s.set_model_texture(0, 0, [180, 31, 57, 255].repeat(64 * 64)));
    assert!(s.set_model_texture(1, 0, [17, 93, 201, 255].repeat(64 * 64)));
    shown.frame();
    let src = ScientificSource::ModelAlbedo;
    let capture = || {
        shown.frame();
        match s.scientific_snapshot(src) {
            Ok(v) => v,
            Err(ScientificSnapshotError::Changed) => {
                shown.frame();
                s.scientific_snapshot(src).expect("settled actual texture")
            }
            Err(e) => panic!("actual model albedo snapshot refused: {e}"),
        }
    };
    let before = s.edits();
    let profile = s.profile();
    let colour = s.color();
    let layers = s.layers();
    let a = capture();
    assert_eq!(a.stamp.route, ScientificRoute::ModelAlbedoSrgb);
    assert_eq!(a.stamp.model_texture_set(), Some(0));
    assert_eq!(a.encoding, Encoding::SrgbPremultipliedRgba8);
    assert_eq!(a.source_dimensions, [64, 64]);
    assert_eq!(a.pixels.rgba, shown.textures().first().unwrap().clone());
    assert!(a.pixels.rgba.as_chunks::<4>().0.iter().all(|p| *p == [180, 31, 57, 255]));
    assert_eq!(s.edits(), before);
    assert_eq!(s.profile(), profile);
    assert_eq!(s.color(), colour);
    assert_eq!(s.layers(), layers);
    assert!(matches!(s.scientific_snapshot(ScientificSource::Canvas), Err(ScientificSnapshotError::FlatOnly)));
    shown.turn(0.7);
    s.set_model_exposure(0.35);
    assert_eq!(capture().pixels, a.pixels, "camera/light does not recolor the texture owner");
    s.set_model_flat(true);
    assert_eq!(capture().pixels, a.pixels);
    assert!(matches!(s.scientific_snapshot(ScientificSource::Canvas), Err(ScientificSnapshotError::FlatOnly)));
    s.set_model_channel(1);
    shown.frame();
    assert!(matches!(s.scientific_snapshot(src), Err(ScientificSnapshotError::ModelColorOnly)));
    s.set_model_channel(2);
    shown.frame();
    assert!(matches!(s.scientific_stamp(src), Err(ScientificSnapshotError::ModelColorOnly)));
    s.set_model_channel(0);
    s.set_model_flat(false);
    shown.frame();
    s.choose_texture_set(1);
    shown.frame();
    let b = capture();
    assert_eq!(b.stamp.model_texture_set(), Some(1));
    assert_ne!(a.stamp, b.stamp);
    assert!(b.pixels.rgba.as_chunks::<4>().0.iter().all(|p| *p == [17, 93, 201, 255]));
    assert_eq!(b.pixels.rgba, shown.textures().first().unwrap().clone());
    // Actual ordinary projected pen reaches the selected set, not invented UVs.
    // Find a real point belonging to its visible mesh through the native hit owner.
    shown.turn(0.);
    shown.frame();
    let at = {
        let st = s.shared.lock();
        (20..280)
            .step_by(5)
            .find_map(|y| {
                (20..380).step_by(5).find_map(|x| st.scene_texel(x as f32, y as f32).map(|_| (x as f32, y as f32)))
            })
            .expect("visible selected set through actual camera")
    };
    s.set_color(0.8, 0.6, 0.1);
    s.set_brush_size(0.15);
    s.stroke_begin(PointerKind::Stylus, vec![sample(at.0, at.1, 100.)]);
    assert!(matches!(s.scientific_stamp(src), Err(ScientificSnapshotError::Changed)));
    s.stroke_end(vec![sample(at.0, at.1, 108.)]);
    shown.frame();
    let c = capture();
    assert_eq!(c.stamp.model_texture_set(), Some(1));
    assert_ne!(c.stamp, b.stamp);
    assert_ne!(c.pixels, b.pixels);
    assert_eq!(c.pixels.rgba, shown.textures().first().unwrap().clone());
    s.choose_texture_set(0);
    shown.frame();
    assert_eq!(capture().pixels, a.pixels, "other set did not acquire selected mesh's paint");
    assert_eq!(gpu.errors(), 0);
    eprintln!(
        "MODEL ALBEDO SCIENTIFIC NATIVE EXECUTED: actual texture owner, lit-vs-flat, material channel refusal, scoped projected pen"
    );
}

#[test]
fn native_model_uv_report_is_actual_selected_set_not_color_or_view() {
    use menrva_engine::mesh::uv_diagnostic::Coverage;
    // Two imported actual texture sets: first fills a square, second repeats.
    let obj = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 2 0 0\nv 3 0 0\nv 2 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvt 2 0\nusemtl first\nf 1/1 2/2 3/3\nf 1/1 3/3 4/4\nusemtl second\nf 5/1 6/5 7/4\n";
    let s = CanvasSession::open_model(obj.as_bytes().to_vec(), "uv.obj".into(), Vec::new(), "UV".into(), 128).unwrap();
    assert_eq!(s.model_info().unwrap().texture_sets.len(), 2);
    let before = (s.edits(), s.current_brush(), s.layers(), s.model_channel(), s.model_flat());
    let a = s.model_uv_diagnostic().unwrap().unwrap();
    assert_eq!((a.set, a.texture_side, a.triangles), (0, 128, 2));
    assert!(matches!(a.coverage, Coverage::Sampled { unused: 0, unique: 65536, shared: 0, .. }));
    assert_eq!((s.edits(), s.current_brush(), s.layers(), s.model_channel(), s.model_flat()), before);
    s.set_model_flat(true);
    s.set_model_channel(1);
    assert_eq!(
        s.model_uv_diagnostic().unwrap().unwrap(),
        a,
        "geometry report independent of scalar vs color channel or camera"
    );
    s.choose_texture_set(1);
    let b = s.model_uv_diagnostic().unwrap().unwrap();
    assert_eq!((b.set, b.texture_side, b.triangles), (1, 128, 1));
    assert_eq!(b.outside_unit, 1);
    assert_eq!(b.coverage, Coverage::OutsideUnitDomain);
    s.choose_texture_set(0);
    assert_eq!(s.model_uv_diagnostic().unwrap().unwrap(), a);
    eprintln!("NATIVE MODEL UV REPORT EXECUTED: actual selected OBJ set, unique/repeat semantics, no source mutation");
}

#[test]
fn a_stroke_carried_where_it_changed_lands_as_one_carried_whole() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    for (name, model) in [("two parts", TWO_PARTS), ("cube", CUBE)] {
        let shown = || Shown::new(&gpu, model, 512, (400, 300));
        let (kept, whole) = (shown(), shown().carried_whole());
        // (each stroke lays roughness and metalness down too)
        for shown in [&kept, &whole] {
            shown.s.studio_begin();
            shown.s.set_studio_setting("roughness_amount".into(), 0.2);
            shown.s.set_studio_setting("metallic_amount".into(), 0.7);
            shown.s.studio_end(true);
        }
        let blank = kept.textures();
        let mut last = blank.clone();
        for (k, (tool, turned, through)) in [
            (crate::ToolKind::Paint, false, false),
            (crate::ToolKind::Paint, true, false),
            (crate::ToolKind::Smudge, false, false),
            (crate::ToolKind::Erase, true, false),
            (crate::ToolKind::Paint, false, true),
        ]
        .into_iter()
        .enumerate()
        {
            let wound = [&kept, &whole].map(|shown| {
                shown.s.set_tool(tool);
                shown.s.set_brush_size(0.3);
                shown.s.set_color(0.8, 0.2 * k as f32, 0.3);
                shown.s.shared.lock().scene.as_mut().unwrap().paint_through = through;
                shown.turn(0.2);
                shown.frame();
                shown.wind(k as f64 * 2000.0, turned)
            });
            let [kept_now, whole_now] = &wound;
            for (when, (kept, whole)) in ["halfway", "kept"].iter().zip(kept_now.iter().zip(whole_now)) {
                let differ = differs(kept, whole);
                assert!(differ.iter().all(|d| d.0 == 0), "{name}, {tool:?} {k}, {when}: {differ:?}");
            }
            assert!(differs(&kept_now[1][..1], &last[..1])[0].0 > 100, "{name}, {tool:?} {k} changed the texture");
            last = kept_now[1].clone();
        }
        for shown in [&kept, &whole] {
            for _ in 0..5 {
                let _ = shown.s.undo();
            }
            shown.frame();
            assert_eq!(differs(&shown.textures()[..1], &blank[..1])[0].0, 0, "{name}, undone");
        }
        let (kept, whole) = (kept.textures(), whole.textures());
        assert_eq!(kept.len(), 3, "{name}: the colour, roughness and metalness");
        assert!(differs(&kept, &whole).iter().all(|d| d.0 == 0), "{name}, all undone");
    }
    assert_eq!(gpu.errors(), 0);
}

/// Painting a model with 4096 texel textures draws, a frame, a small part of what it did before:
/// at most a tenth of the texels (the stroke carried on, and the levels it is shown through), and
/// none at all in a frame with nothing new from the pen.
#[test]
fn painting_a_model_draws_only_what_changed_of_its_textures() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let drawn = |shown: &Shown| {
        shown.s.stroke_begin(PointerKind::Stylus, vec![sample(300.0, 400.0, 0.0)]);
        shown.frame();
        let before = shown.texels_drawn();
        let mut advance = None;
        for i in 1..=20 {
            shown.s.stroke_add(vec![sample(300.0 + 12.0 * i as f32, 400.0, 16.0 * f64::from(i))]);
            if i == 20 {
                let st = shown.s.shared.lock();
                assert!(!shown.s.shared.input_waiting());
                let screen = &st.scene.as_ref().unwrap().screen.as_ref().unwrap().1;
                advance = screen.stroke_stamps_queued().then(|| (screen.id(), screen.composites()));
            }
            shown.frame();
        }
        let moved = shown.texels_drawn();
        let moving = (moved - before) / 20;
        // A frame can still owe a previous Color or material projection. Finish
        // the last input at its actual landing, then show and prove its albedo.
        super::settle_model_preview_for_test(&shown.s, &shown.gpu, advance);
        shown.frame();
        {
            let mut st = shown.s.shared.lock();
            let canvas = st.canvas.as_deref().unwrap();
            assert!(canvas.waiting_to_composite().is_empty());
            let active = super::ModelCompositeBinding::of(canvas, true);
            let scene = st.scene.as_mut().unwrap();
            scene.resolve_albedo_frame(&shown.gpu, true);
            assert!(scene.albedo_proved());
            assert_eq!(scene.composites_shown.get(scene.current).and_then(|row| row[0]), Some(active));
        }
        let before = shown.texels_drawn();
        for _ in 0..5 {
            shown.frame();
        }
        // Assert the full delta. Averaging first would hide one to four texels.
        let still = shown.texels_drawn() - before;
        eprintln!("texels completing the preview and its display frame: {}", before - moved);
        shown.s.stroke_end(vec![sample(540.0, 400.0, 400.0)]);
        shown.frame();
        (moving, still)
    };
    let shown = || Shown::new(&gpu, TWO_PARTS, 4096, (1200, 800));
    let now = drawn(&shown());
    let before = drawn(&shown().carried_whole());
    eprintln!(
        "texels drawn a frame: {:.2} M moving, {:.2} M still; before {:.1} M, {:.1} M",
        now.0 as f64 / 1e6,
        now.1 as f64 / 5e6,
        before.0 as f64 / 1e6,
        before.1 as f64 / 5e6
    );
    assert!(now.0 > 0 && now.0 * 10 < before.0, "{now:?} {before:?}");
    assert_eq!(now.1, 0);
    assert_eq!(gpu.errors(), 0);
}

fn quantile(times: &[f64], q: f64) -> f64 {
    let mut sorted = times.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted.get(((sorted.len().max(1) - 1) as f64 * q).round() as usize).copied().unwrap_or_default()
}

/// What painting a model costs (two parts, 4096 texel textures, a 1600 × 1000 window): a pen at
/// 200 Hz moving 900 px a second in real time, a frame each 60 Hz refresh with the samples there
/// are by then, the GPU waited for. Printed, now and as it was before: each frame's time, how long
/// after a sample its paint was drawn, the frames in a second, and the first frame of a stroke and
/// its last. Run by hand with `--ignored --nocapture` (`WGPU_POWER_PREF=low` for a built-in GPU).
#[test]
#[ignore = "a bench"]
fn model_stroke_bench() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    eprintln!("on {}", gpu.adapter.get_info().name);
    let refresh = Duration::from_micros(16_667);
    for (name, before, size) in
        [("before", true, 0.15), ("now", false, 0.15), ("before, big brush", true, 0.6), ("now, big brush", false, 0.6)]
    {
        let shown = Shown::new(&gpu, TWO_PARTS, 4096, (1600, 1000));
        let shown = if before { shown.carried_whole() } else { shown };
        shown.s.set_brush_size(size);
        for _ in 0..3 {
            shown.frame_done();
        }
        for stroke in 0..3 {
            let at = |ms: f64| {
                let t = ms / 1000.0;
                let (x, y) = (450.0 + 500.0 * t, 500.0 + 150.0 * (t * 5.0).sin());
                sample(x as f32, y as f32, f64::from(stroke) * 5000.0 + ms)
            };
            let begun = Instant::now();
            shown.s.stroke_begin(PointerKind::Stylus, vec![at(0.0)]);
            shown.frame_done();
            let first = begun.elapsed().as_secs_f64() * 1e3;
            let start = Instant::now();
            let (mut fed, mut frames, mut trail) = (0usize, Vec::new(), Vec::new());
            let mut tick = refresh;
            while start.elapsed() < Duration::from_millis(1300) {
                while start.elapsed() < tick {
                    std::thread::yield_now();
                }
                let due = (start.elapsed().as_secs_f64() * 200.0) as usize;
                let samples: Vec<PenSample> = (fed + 1..=due).map(|k| at(k as f64 * 5.0)).collect();
                shown.s.stroke_add(samples);
                frames.push(shown.frame_done().as_secs_f64() * 1e3);
                let done = start.elapsed().as_secs_f64() * 1e3;
                trail.extend((fed + 1..=due).map(|k| done - k as f64 * 5.0));
                fed = due;
                while tick <= start.elapsed() {
                    tick += refresh;
                }
            }
            let took = start.elapsed().as_secs_f64();
            // (the last of them carried on whole as the pen lifts, to tell what lifting costs by itself)
            if stroke == 2 && !before {
                shown.s.shared.lock().scene.as_mut().unwrap().view.as_mut().unwrap().carry_whole_each_time(true);
            }
            let lifted = Instant::now();
            shown.s.stroke_end(vec![]);
            shown.frame_done();
            let last = lifted.elapsed().as_secs_f64() * 1e3;
            eprintln!(
                "{name}, stroke {}: frame median {:.1} ms, worst {:.1}; paint behind the pen median {:.1} ms, 95% {:.1}; {:.0} frames a second; first frame {first:.1} ms, lift {last:.1} ms",
                stroke + 1,
                quantile(&frames, 0.5),
                quantile(&frames, 1.0),
                quantile(&trail, 0.5),
                quantile(&trail, 0.95),
                frames.len() as f64 / took,
            );
        }
        let still: Vec<f64> = (0..30).map(|_| shown.frame_done().as_secs_f64() * 1e3).collect();
        eprintln!("{name}: a frame at rest {:.2} ms", quantile(&still, 0.5));
    }
    assert_eq!(gpu.errors(), 0);
}

/// A canvas says where its picture was redrawn since a count of redraws, and that it can't for one
/// it never had.
#[test]
fn a_canvas_says_where_it_was_redrawn_since() {
    use menrva_engine::document::Document;
    use menrva_engine::geom::Vec2;
    use menrva_engine::stroke::Stamp;
    use menrva_gpu::{Canvas, StrokeStyle, StrokeTool};
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let mut doc = Document::new(256, 256);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.render(&gpu, &mut doc, None);
    let count = canvas.composites();
    assert_eq!(canvas.composited_since(count), Some(Vec::new()));
    assert_eq!(canvas.composited_since(count + 1000), None);
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0));
    let mut dab = |x: f32| {
        canvas.add_stamps(&[Stamp::round(Vec2::new(x, 40.0), 6.0, 1.0)]);
        canvas.render(&gpu, &mut doc, None);
    };
    dab(30.0);
    dab(200.0);
    let parts = canvas.composited_since(count).unwrap();
    let holds = |x: i32| parts.iter().any(|p| !p.intersect(IRect::new(x, 40, x + 1, 41)).is_empty());
    assert!(holds(30) && holds(200), "{parts:?}");
    assert!(parts.iter().all(|p| p.y1 < 80), "{parts:?}");
}
