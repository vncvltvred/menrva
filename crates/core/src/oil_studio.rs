//! Original oil-study brush recipes. These are editable presets for the existing
//! native brush/stamp/color-mix owner, not a pigment or oil rheology simulation.
//! Future material priors are never copied into Brush.extra or a rendering stamp.

use menrva_engine::brush::{Brush, GrainMode, Taper};
use menrva_engine::curve::Curve;
use menrva_engine::geom::Vec2;

pub const CATALOGUE_VERSION: u8 = 1;
pub const PRESET_COUNT: usize = 100;
pub const PRESETS_PER_FAMILY: usize = 10;

/// Dimensionless, authored design priors for a *future* explicit oil material
/// owner. 0..=100 is a relative artistic choice, never measured mass,
/// viscosity, concentration, drying time, or optical pigment transmittance.
/// In particular, deposit_amount is not active PickUp.height or a 2D layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FutureMaterial {
    pub deposit_amount: u8,
    pub load_capacity: u8,
    pub pickup_fraction: u8,
    pub adhesion: u8,
    pub flow_resistance: u8,
    pub leveling: u8,
    pub set_mobility: u8,
    pub glaze_transmission_hint: u8,
}

impl FutureMaterial {
    const fn from_array(p: [u8; 8]) -> Self {
        Self {
            deposit_amount: p[0],
            load_capacity: p[1],
            pickup_fraction: p[2],
            adhesion: p[3],
            flow_resistance: p[4],
            leveling: p[5],
            set_mobility: p[6],
            glaze_transmission_hint: p[7],
        }
    }

    pub const fn values(self) -> [u8; 8] {
        [
            self.deposit_amount,
            self.load_capacity,
            self.pickup_fraction,
            self.adhesion,
            self.flow_resistance,
            self.leveling,
            self.set_mobility,
            self.glaze_transmission_hint,
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Family {
    pub name: &'static str,
    pub purpose: &'static str,
}

pub const FAMILIES: [Family; 10] = [
    Family { name: "Oil / Ground", purpose: "Underpainting, blocked masses, working grounds." },
    Family { name: "Oil / Glaze", purpose: "Early oil and Renaissance-inspired thin translucent marks." },
    Family { name: "Oil / Bristle", purpose: "Baroque and direct bristle modeling." },
    Family { name: "Oil / Model", purpose: "Academic and portrait edge modeling." },
    Family { name: "Oil / Scumble", purpose: "Feathered, broken, lightly applied atmosphere." },
    Family { name: "Oil / Broken", purpose: "Impressionist-inspired discrete and directional strokes." },
    Family { name: "Oil / Wet", purpose: "Alla prima opt-in native wet-color mixing." },
    Family { name: "Oil / Knife", purpose: "Firm, flat, substantial-looking edge deposits; no 2D relief yet." },
    Family { name: "Oil / Detail", purpose: "Small liners, drawn filaments and articulate marks." },
    Family { name: "Oil / Gesture", purpose: "Modern expressive and mixed mark grammars." },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Texture {
    index: u32,
    moving: bool,
    depth: u8,
    scale: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Response {
    Even,
    Early,
    Late,
    Firm,
    Soft,
    Tip,
    Lean,
    Scatter,
    Inverse,
}

/// All values use the existing Brush Studio control units (hundredths,
/// not physical units); shape angle is a share of one full turn.
/// Size controls use the actual spacing-dependent native size scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Recipe {
    shape: Option<u32>,
    grain: Option<Texture>,
    // spacing, roundness, follow, angle, scatter, count, lateral jitter
    geometry: [i16; 7],
    // flow, max opacity, min size, max size, hardness, pressure size, pressure opacity
    mark: [i16; 7],
    response: Response,
    rendering: u8,
    // dilution, charge, pull, attack, grade, blur, body on/off
    wet: Option<[i16; 7]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OilPreset {
    /// Stable catalogue number, rendered as OIL-001 ... OIL-100.
    /// Existing Brush library IDs are independent, fresh per editable copy.
    pub id: u16,
    pub family: usize,
    pub name: &'static str,
    /// The intended mark behavior, never a guarantee of a physical medium.
    pub effect: &'static str,
    recipe: Recipe,
    pub future: FutureMaterial,
}

macro_rules! preset {
    ($id:expr, $family:expr, $name:expr, $effect:expr, $shape:expr, $grain:expr,
      $geometry:expr, $mark:expr, $response:ident, $rendering:expr, $wet:expr, $future:expr $(,)?) => {
        OilPreset {
            id: $id,
            family: $family,
            name: $name,
            effect: $effect,
            recipe: Recipe {
                shape: $shape,
                grain: $grain,
                geometry: $geometry,
                mark: $mark,
                response: Response::$response,
                rendering: $rendering,
                wet: $wet,
            },
            future: FutureMaterial::from_array($future),
        }
    };
}

mod catalogue;
pub use catalogue::PRESETS;

pub fn preset(id: u16) -> Option<&'static OilPreset> {
    PRESETS.get(usize::from(id.checked_sub(1)?)).filter(|p| p.id == id)
}

impl OilPreset {
    pub fn key(self) -> String {
        format!("OIL-{:03}", self.id)
    }

    /// An ordinary editable Paint brush. The color, layer, tool, geometry
    /// of the artwork, other brushes and physical owner are not changed.
    pub fn brush(self) -> Brush {
        let r = self.recipe;
        let u = |v: i16| f32::from(v) / 100.0;
        let [spacing, roundness, follow, angle, scatter, count, jitter] = r.geometry;
        let [flow, opacity, min_size, max_size, hardness, pressure_size, pressure_opacity] = r.mark;
        let mut b = Brush::round_pen();
        b.name = format!("{} ({:03})", self.name, self.id);
        b.stock_name = Some(false);
        b.shape.image = r.shape;
        b.hardness = u(hardness);
        // Explicit authored mark; avoid inheriting a pen's implicit taper.
        b.pen_taper = Taper::NONE;
        b.touch_taper = Taper::NONE;
        b.set_settings([
            ("spacing", u(spacing)),
            ("roundness", u(roundness)),
            ("shape_rotation", u(follow)),
            ("shape_angle", u(angle)),
            ("scatter", u(scatter)),
            ("count", f32::from(count - 1) / 15.0),
            ("randomized", if scatter >= 40 { 1.0 } else { 0.0 }),
            ("jitter_lateral", u(jitter)),
            ("jitter_linear", u(jitter) * 0.5),
            ("jitter_size", u(jitter) * 0.65),
            ("jitter_opacity", u(jitter) * 0.45),
            ("flow", u(flow)),
            ("max_opacity", u(opacity)),
            ("min_opacity", 0.0),
            ("pressure_size", u(pressure_size)),
            ("pressure_opacity", u(pressure_opacity)),
            ("max_size", u(max_size)),
            ("min_size", u(min_size)),
            ("rendering_mode", f32::from(r.rendering)),
        ]);
        // Real pressure splines; different response families can be inspected
        // and freely edited in Brush Studio under Size and Opacity.
        let mid = |y: f32| Curve::new(&[Vec2::new(0.0, 0.0), Vec2::new(0.5, y), Vec2::new(1.0, 1.0)]);
        let (size, alpha) = match r.response {
            Response::Even => (0.50, 0.50),
            Response::Early => (0.74, 0.68),
            Response::Late => (0.23, 0.16),
            Response::Firm => (0.77, 0.82),
            Response::Soft => (0.39, 0.27),
            Response::Tip => (0.20, 0.67),
            Response::Lean => (0.57, 0.44),
            Response::Scatter => (0.61, 0.39),
            Response::Inverse => (0.43, 0.72),
        };
        b.size_curve = mid(size);
        b.opacity_curve = mid(alpha);
        if r.response == Response::Tip {
            b.set_settings([
                ("pen_taper_start", 0.17),
                ("pen_taper_end", 0.35),
                ("pen_taper_size", 0.72),
                ("pen_taper_opacity", 0.2),
                ("touch_taper_start", 0.12),
                ("touch_taper_end", 0.27),
                ("touch_taper_size", 0.65),
            ]);
        }
        if r.response == Response::Lean {
            // Real pen azimuth, lean and flattening; no fake input on a mouse.
            b.set_settings([
                ("input_style", 1.0),
                ("tilt_angle", 0.56),
                ("tilt_roundness", 0.41),
                ("tilt_roundness_max", 0.42),
                ("tilt_opacity", 0.13),
            ]);
        }
        if r.response == Response::Scatter {
            b.set_settings([("count_jitter", 0.44), ("spacing_jitter", 0.18), ("randomized", 1.0)]);
        }
        if let Some(g) = r.grain {
            b.grain.image = Some(g.index);
            b.set_settings([
                ("grain_behavior", if g.moving { 0.0 } else { 1.0 }),
                ("grain_scale", f32::from(g.scale) / 100.0),
                ("grain_depth", f32::from(g.depth) / 100.0),
                // Native grain bleed with pressure; particularly visible in Late/early-tooth styles.
                (
                    "pressure_bleed",
                    if r.response == Response::Late {
                        0.54
                    } else if r.response == Response::Early {
                        0.31
                    } else {
                        0.0
                    },
                ),
            ]);
        } else {
            b.grain.image = None;
            b.grain.mode = GrainMode::Texturized;
        }
        if let Some([dilution, charge, pull, attack, grade, blur, body]) = r.wet {
            // These are the app's existing WET COLOR MIXING analogues, not a
            // measurement or model of oil, thickness, chemistry or drying.
            b.set_settings([
                ("wet_dilution", u(dilution)),
                ("wet_charge", u(charge)),
                ("wet_pull", u(pull)),
                ("wet_attack", u(attack)),
                ("wet_grade", u(grade)),
                ("wet_blur", u(blur)),
                ("wet_body", f32::from(body)),
                ("wet_thins", 0.18),
            ]);
        }
        b
    }
}

/// Explicitly append a fresh editable copy of all ten Oil Study sets to the
/// CURRENT native brush library. Never modify shipped origins, existing sets
/// or selected tools, colors, canvas, or saved artwork. Repeating this action
/// deliberately creates new copies (fresh real slot IDs and noncolliding
/// display names), so an artist's previous edits are never overwritten.
impl crate::CanvasSession {
    pub fn add_oil_study_brushes(&self) -> Option<u32> {
        use crate::brush_library::{LibrarySet, Slot, next_number, shipped_icon};
        // Stage the bounded catalogue before taking the real library lock.
        let mut groups = Vec::with_capacity(FAMILIES.len());
        let (families, tail) = PRESETS.as_chunks::<PRESETS_PER_FAMILY>();
        if !tail.is_empty() || families.len() != FAMILIES.len() {
            return None;
        }
        for (i, (family, rows)) in FAMILIES.iter().zip(families).enumerate() {
            if rows.iter().any(|p| p.family != i) {
                return None;
            }
            groups.push((family.name, rows.iter().copied().map(OilPreset::brush).collect::<Vec<Brush>>()));
        }
        let mut st = self.shared.lock();
        let start = u32::try_from(st.library.len()).ok()?;
        start.checked_add(u32::try_from(groups.len()).ok()?)?;
        let mut names: std::collections::HashSet<String> = st.library.iter().map(|s| s.name.clone()).collect();
        let mut staged = Vec::with_capacity(groups.len());
        for (base, brushes) in groups {
            let mut name = base.to_owned();
            let mut suffix = 2u32;
            while names.contains(&name) {
                name = format!("{base} ({suffix})");
                suffix = suffix.checked_add(1)?;
            }
            names.insert(name.clone());
            let slots = Slot::fresh(brushes.len());
            staged.push(LibrarySet {
                id: next_number(),
                name,
                stock_name: Some(false),
                brushes,
                slots,
                icon: shipped_icon("Oils"),
                plugin: None,
            });
        }
        // Only append; all prior (set,index) owner refs including studio,
        // recents, quick menu and tool selections stay at their exact places.
        st.library.extend(staged);
        Some(start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use menrva_engine::input::{Pointer, Sample};
    use menrva_engine::stroke::StrokeBuilder;
    use menrva_engine::textures;
    use menrva_gpu::{StrokeStyle, StrokeTool};
    use std::collections::HashSet;

    fn q(v: f32) -> i32 {
        assert!(v.is_finite());
        (4096.0 * v).round() as i32
    }
    fn mask(index: Option<u32>, shape: bool) -> i32 {
        index.map_or(-1, |index| {
            let p = if shape { textures::shape_image(index) } else { textures::grain_image(index) }.unwrap();
            assert_eq!(p.pixels.len(), textures::TEXTURE_SIZE * textures::TEXTURE_SIZE);
            // Actual native mask bytes, not a catalogue name/index as distinctness witness.
            p.pixels.iter().fold(2166136261u32, |h, b| (h ^ u32::from(*b)).wrapping_mul(16777619)) as i32
        })
    }

    // Distinctness fingerprint only uses actual GPU style inputs and actual emitted
    // native stamp geometry on a fixed pressure/tilt/turn path, no name, ID, future
    // hints, color variation, or inactive controls. This is not a rendered-image test.
    fn signature(brush: &Brush) -> Vec<i32> {
        let opacity = brush.opacity(0.77);
        let style = StrokeStyle::for_brush(brush, StrokeTool::Paint, [0.32, 0.48, 0.61], opacity, false);
        let mut out = vec![
            mask(style.shape, true),
            mask(style.grain, false),
            style.rendering as i32,
            if style.grain.is_some() { q(style.grain_scale) } else { 0 },
            if style.grain.is_some() { q(style.grain_depth) } else { 0 },
            if style.grain.is_some() { style.grain_mode as i32 } else { 0 },
            if style.shape.is_none() { q(style.hardness) } else { 0 },
            q(style.opacity),
            style.mixes as i32,
            style.laid_in_place as i32,
            style.wet_pull.map_or(-1, q),
            style.wet_from_before as i32,
            q(style.load),
            q(style.dilution),
            q(style.attack),
            q(style.grade),
            q(style.blur),
            style.body.map_or(-1, q),
        ];
        // Fixed starting diameter for all: changing only a size label cannot
        // make two strokes distinct. Turning and pressure ramp exercise tip
        // orientation, response, overlap, count, scatter and transfer.
        let points: Vec<Sample> = (0..=48)
            .map(|i| {
                let t = i as f32 / 48.0;
                Sample {
                    pos: Vec2::new(16.0 + 132.0 * t, 40.0 + 19.0 * (t * 7.1).sin()),
                    pressure: 0.19 + 0.77 * (1.0 - (2.0 * t - 1.0).abs()),
                    tilt: t * 1.16,
                    azimuth: t * 1.9,
                    roll: 0.25 * t,
                    time_ms: f64::from(i) * 8.0,
                }
            })
            .collect();
        let mut builder = StrokeBuilder::with_seed(brush.clone(), 24.0, Pointer::Stylus, 0x6f69_6c31).exact_path();
        builder.add(&points);
        let stamps = builder.finish();
        assert!(!stamps.is_empty() && stamps.len() < 16_384, "{}", brush.name);
        assert!(stamps.iter().any(|s| s.alpha > 0.0));
        out.push(stamps.len() as i32);
        for s in stamps {
            assert!(s.pick_up.is_none(), "ordinary Brush does not own plugin relief");
            out.extend([
                q(s.center.x),
                q(s.center.y),
                q(s.radius),
                q(s.alpha),
                q(s.angle),
                q(s.roundness),
                q(s.transfer),
                q(s.overlap),
                q(s.taper),
            ]);
            if style.grain.is_some() {
                out.extend([
                    q(s.grain_offset.x),
                    q(s.grain_offset.y),
                    q(s.grain_turn),
                    q(s.grain_press),
                    q(s.grain_bleed),
                    q(s.grain_depth),
                    q(s.grain_size),
                ]);
            }
            if style.wet_pull.is_some() {
                out.push(q(s.attack));
                out.extend(s.wet.map(q));
            }
        }
        out
    }

    #[test]
    fn oil_studio_all_100_exact_native_masks_styles_and_stroke_signatures() {
        let mut keys = HashSet::new();
        let mut names = HashSet::new();
        let mut fingerprints = HashSet::new();
        let mut wet = 0;
        let mut before = 0;
        let mut current = 0;
        let mut shape_masks = HashSet::new();
        for (i, p) in PRESETS.iter().enumerate() {
            assert_eq!(p.id as usize, i + 1);
            assert_eq!(p.family, i / PRESETS_PER_FAMILY);
            assert_eq!(preset(p.id), Some(p));
            assert!(keys.insert(p.key()) && names.insert(p.name));
            assert!(!p.effect.is_empty() && p.future.values().into_iter().all(|v| v <= 100));
            let r = p.recipe;
            let [spacing, roundness, follow, angle, scatter, count, jitter] = r.geometry;
            assert!((8..=100).contains(&spacing) && (1..=100).contains(&roundness));
            assert!((-100..=100).contains(&follow) && (0..100).contains(&angle));
            assert!((0..=100).contains(&scatter) && (1..=8).contains(&count) && (0..=100).contains(&jitter));
            let [flow, opacity, min, max, hard, ps, po] = r.mark;
            assert!((1..=100).contains(&flow) && (1..=100).contains(&opacity) && min >= 0 && min < max && max <= 100);
            assert!((0..=100).contains(&hard) && (-100..=100).contains(&ps) && (-100..=100).contains(&po));
            assert!(r.shape.is_none_or(|v| v < textures::SHAPE_COUNT) && r.rendering < 6);
            assert!(r.grain.is_none_or(|g| g.index < textures::GRAIN_COUNT
                && (1..=100).contains(&g.depth)
                && (1..=100).contains(&g.scale)));
            let b = p.brush();
            let style = StrokeStyle::for_brush(&b, StrokeTool::Paint, [0.5; 3], 1.0, false);
            assert!(
                b.engine.is_none() && b.secondary.is_none() && b.shape.source.is_none() && b.grain.source.is_none()
            );
            assert_eq!(style.shape, r.shape);
            assert_eq!(style.grain, r.grain.map(|g| g.index));
            assert!(!b.extra.contains_key("height_amount") && !b.extra.contains_key("height_scale"));
            assert_eq!(style.store, 0);
            assert_eq!(style.wet_pull.is_some(), r.wet.is_some());
            if let Some([d, c, pull, a, g, blur, body]) = r.wet {
                assert!(
                    (1..=100).contains(&d)
                        && [c, pull, a, blur].into_iter().all(|v| (0..=100).contains(&v))
                        && (-100..=100).contains(&g)
                        && (0..=1).contains(&body)
                );
                wet += 1;
                if style.wet_from_before {
                    before += 1;
                } else {
                    current += 1;
                }
                assert_eq!(style.wet_from_before, r.rendering < 4);
                assert_eq!(style.body.is_some(), body == 1);
            }
            assert!(b.biggest() >= b.min_size && b.min_size >= 0.0);
            assert!(fingerprints.insert(signature(&b)), "identical active mark: {}", p.key());
            shape_masks.insert(mask(style.shape, true));
        }
        assert_eq!(keys.len(), PRESET_COUNT);
        assert_eq!(fingerprints.len(), PRESET_COUNT);
        assert_eq!(wet, 19);
        assert!(before > 0 && current > 0);
        assert!(shape_masks.len() >= 30);
        assert!(preset(0).is_none() && preset(101).is_none() && preset(u16::MAX).is_none());
    }

    #[test]
    fn oil_studio_future_material_priors_are_not_live_brush_or_layer_authority() {
        let p = PRESETS[70];
        let changed = OilPreset { future: FutureMaterial::from_array([0; 8]), ..p };
        assert_ne!(changed.future, p.future);
        assert_eq!(p.brush(), changed.brush());
        assert_eq!(signature(&p.brush()), signature(&changed.brush()));
        let glaze = PRESETS[10].brush();
        let bristle = PRESETS[20].brush();
        let knife = PRESETS[70].brush();
        let wet = PRESETS[60].brush();
        assert!(glaze.max_opacity < 0.3 && bristle.grain.depth > 0.5 && knife.max_opacity > 0.95);
        assert!(
            !glaze.mixes_wet()
                && !bristle.mixes_wet()
                && !knife.mixes_wet()
                && wet.mixes_wet()
                && wet.mixes_with_stroke()
        );
    }
    fn compare_restored(a: &Brush, b: &Brush) {
        assert_eq!(a.name, b.name);
        assert_eq!(a.shape.image, b.shape.image);
        assert_eq!(a.grain.image, b.grain.image);
        assert_eq!(a.grain.mode, b.grain.mode);
        assert_eq!(a.rendering, b.rendering);
        assert!((a.hardness - b.hardness).abs() < 1e-6);
        assert_eq!(a.pressure_curve, b.pressure_curve);
        assert_eq!(a.size_curve, b.size_curve);
        assert_eq!(a.opacity_curve, b.opacity_curve);
        assert_eq!(a.pressure_curves, b.pressure_curves);
        for k in menrva_engine::studio::DRAWN.into_iter().chain(a.extra.keys().map(String::as_str)) {
            assert!(
                (a.setting(k) - b.setting(k)).abs() < 1e-5,
                "{} control {k}: {} != {}",
                a.name,
                a.setting(k),
                b.setting(k)
            );
        }
        assert!((a.biggest() - b.biggest()).abs() < 0.02);
        assert!((a.min_size - b.min_size).abs() < 0.02);
    }

    #[test]
    fn oil_studio_native_library_opt_in_actual_studio_edit_and_disk_restore() {
        use crate::CanvasSession;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("procraft-oil-studio-{}-{stamp}", std::process::id()));
        let path = dir.to_string_lossy().into_owned();
        let first = CanvasSession::new(64, 64);
        first.open_brushes(path.clone());
        let old = first.brush_library();
        let current = first.current_brush();
        let before = first.info();
        let color = first.color();
        assert!(!old.is_empty());
        let start = first.add_oil_study_brushes().unwrap() as usize;
        assert_eq!(start, old.len());
        let added = first.brush_library();
        assert_eq!(&added[..start], old.as_slice());
        assert_eq!(first.current_brush(), current);
        assert_eq!(first.color(), color);
        assert_eq!(first.info().revision, before.revision);
        assert_eq!(first.info().can_undo, before.can_undo);
        assert_eq!(first.info().can_redo, before.can_redo);
        assert_eq!(added.len(), start + 10);
        let mut ids = HashSet::new();
        for (i, set) in added[start..].iter().enumerate() {
            assert_eq!(set.name, FAMILIES[i].name);
            assert_eq!(set.brushes.len(), 10);
            assert!(set.brushes.iter().all(|b| b.id != 0 && ids.insert(b.id)));
        }
        assert_eq!(ids.len(), 100);
        {
            let st = first.shared.lock();
            for (i, preset) in PRESETS.iter().enumerate() {
                let set = &st.library[start + i / PRESETS_PER_FAMILY];
                let slot = i % PRESETS_PER_FAMILY;
                compare_restored(&preset.brush(), &set.brushes[slot]);
                assert!(set.slots[slot].origin.is_none());
            }
        }
        // Real user-visible brush selection and actual editable Studio owner.
        let chosen = added[start + 6].brushes[0].clone();
        assert!(first.select_brush_by_id(chosen.id));
        assert_eq!(first.current_brush().id, chosen.id);
        assert_eq!(first.studio_begin(), chosen.name);
        let before_edit = first.current_brush_setting("flow".into());
        first.set_studio_setting("flow".into(), 0.31);
        first.studio_end(true);
        assert!((first.current_brush_setting("flow".into()) - 0.31).abs() < 1e-5);
        assert!((before_edit - 0.31).abs() > 0.1);

        assert!(first.keep_brushes(path.clone()));
        let (disk, _) = first.files_in_use(&dir);
        // Force a real equivalent JSON parse across the native disk owner;
        // the normal session cache may otherwise reuse the just-saved library.
        let text = std::fs::read_to_string(&disk).unwrap();
        std::fs::write(&disk, format!("{text} ")).unwrap();
        let next = CanvasSession::new(64, 64);
        assert!(next.open_brushes(path));
        assert_eq!(next.current_brush().name, chosen.name);
        assert_eq!(next.brush_library().len(), added.len());
        assert!((next.current_brush_setting("flow".into()) - 0.31).abs() < 1e-5);
        let mut fingerprints = HashSet::new();
        {
            let st = next.shared.lock();
            for (i, p) in PRESETS.iter().enumerate() {
                // The manually edited entry alone retains user control.
                let mut expected = p.brush();
                if i == 60 {
                    expected.set_setting("flow", 0.31);
                }
                let restored = &st.library[start + i / 10].brushes[i % 10];
                compare_restored(&expected, restored);
                assert!(fingerprints.insert(signature(restored)), "restored duplicate {}", p.key());
                assert!(st.library[start + i / 10].slots[i % 10].origin.is_none());
            }
        }
        assert_eq!(fingerprints.len(), 100);
        let prior = next.brush_library();
        let still = next.current_brush();
        assert_eq!(next.add_oil_study_brushes(), Some(prior.len() as u32));
        let repeated = next.brush_library();
        assert_eq!(&repeated[..prior.len()], prior.as_slice());
        assert_eq!(next.current_brush(), still);
        assert_eq!(repeated[prior.len()].name, format!("{} (2)", FAMILIES[0].name));
        assert!(
            repeated[prior.len()..]
                .iter()
                .flat_map(|s| &s.brushes)
                .all(|b| !prior.iter().flat_map(|s| &s.brushes).any(|p| p.id == b.id))
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
