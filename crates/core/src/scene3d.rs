//! 3D painting in the session: a model open in place of a flat canvas. Each texture set (the part
//! of the model one material covers) is a document of its own; the current one is the session's
//! own document and canvas, so layers, undo and adjustments work on it as on any canvas, and the
//! others wait here. Strokes are drawn on the screen and carried onto the model every frame.
//!
//! Saved, a model's artwork folder also holds its file as opened (`model.obj` with `model.mtl`,
//! `model.usdz` or `model.usdc`), and the
//! waiting texture sets' layers in `sets/<part>/<id>.png`; `artwork.json` holds their documents.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use menrva_engine::document::{Document, LayerId, LayerKind, LayerPanelChoices};
use menrva_engine::geom::{IRect, Vec2};
use menrva_engine::input::Sample;
use menrva_engine::mesh::{MAX_TRIANGLES, Mesh, MeshError, PartImages, SurfaceHit, read_obj};
use menrva_engine::stroke::StrokeBuilder;
use menrva_engine::studio::MAX_GRAIN_SCALE;
use menrva_engine::usd::{read_usd, read_usdc, read_usdz};
use menrva_engine::view::View;
use menrva_gpu::{
    Canvas, Gpu, Light, MOST_LIGHTS, MeshView, Orbit, SharedStroke, ShownSelection, StrokeCarry, StrokeStyle,
    StrokeTool, wgpu,
};

use crate::project::{Opened, THUMBNAIL_SIDE, file_error, pixels_hash, read_png, write_atomically, write_png};
use crate::{CanvasSession, MobileError, PenSample, PointerKind, State, ToolKind};

#[cfg(test)]
mod light_tests;
pub(crate) mod package;

/// How far a one-finger drag turns the model: this many radians across the window's shorter
/// side, wherever the finger is and however fast it goes (measured: 0.0122 rad a point on a 744
/// point side).
const TURN_PER_SIDE: f32 = 9.08;
/// How far a drag across the Lighting Studio takes its camera round: radians across the shorter
/// side.
const STUDIO_TURN_PER_SIDE: f32 = 2.93;
/// The nearest and farthest the camera comes, in the framing's units (the model's largest side
/// counted as 4).
const NEAREST: f32 = 0.05;
const FARTHEST: f32 = 30.0;
/// The brightest the model's light can be taken.
const MOST_EXPOSURE: f32 = 5.0;
/// Where a light added in the Lighting Studio stands: just above and behind the model's middle
/// (framing units).
const NEW_LIGHT: [f32; 3] = [0.8, 2.6, -0.6];
/// How far a duplicated light stands from the one it copies (framing units).
const DUPLICATE_OFFSET: [f32; 3] = [1.0, 0.0, 0.0];
/// How far round a drag across the studio carries its camera (as the model is turned), and the
/// lowest and highest it looks from (radians up from level).
const STUDIO_LOWEST: f32 = 0.05;
const STUDIO_HIGHEST: f32 = 1.5;
/// Only for recognizing an outward drag at an already admitted pitch endpoint:
/// extracting pitch through asin amplifies the small f32 unit-turn roundoff.
const STUDIO_PITCH_ROUNDOFF: f32 = 1e-5;
/// A light is touched within this many pixels of its cube.
const LIGHT_SLACK: f32 = 24.0;
/// The hue bar's colours (sRGB), evenly spaced from its start to its end.
const HUE_STOPS: [[f32; 3]; 8] = [
    [1.0, 0.0, 0.0],
    [1.0, 110.0 / 255.0, 0.0],
    [1.0, 220.0 / 255.0, 0.0],
    [53.0 / 255.0, 1.0, 0.0],
    [0.0, 1.0, 236.0 / 255.0],
    [0.0, 52.0 / 255.0, 1.0],
    [170.0 / 255.0, 0.0, 1.0],
    [1.0, 0.0, 0.0],
];
/// The texture sets' side when none is asked for, and the most there can be.
const DEFAULT_TEXTURE_SIZE: u32 = 2048;
const MOST_TEXTURE_SIZE: u32 = 4096;

/// Layers' pixels by layer: as they are (premultiplied RGBA8), or still packed, a large model's
/// layers never all in memory at once.
pub(crate) type Pixels = Vec<(LayerId, Opened)>;

impl CanvasSession {
    /// Original source maps for the requested owners, and the optional OBJ tint admitted by
    /// the material and destination encoding. Raw file callers still receive the original bytes.
    fn texture_files(&self, wanted: impl Fn(usize, u32) -> bool) -> Vec<(ModelTextureFile, Option<[f32; 3]>)> {
        let mut st = self.shared.lock();
        let srgb = |d: &Document| d.profile == menrva_engine::profile::Profile::Srgb && d.icc.is_none();
        let active_srgb = srgb(&st.doc);
        let Some(scene) = st.scene.as_mut() else { return Vec::new() };
        let picked = std::mem::take(&mut scene.picked);
        let zip = (scene.source.extension == "usdz")
            .then(|| menrva_engine::zip::ZipReader::new(&scene.source.bytes))
            .flatten();
        let found = |path: &str| match &zip {
            Some(zip) => packed_file(zip, path),
            None => companion(&picked, path).map(|f| f.bytes.clone()),
        };
        let mut out = Vec::new();
        for (set, part) in scene.mesh.parts.iter().enumerate() {
            let Some(m) = scene.mesh.materials.iter().find(|m| m.name == part.material) else { continue };
            let set_srgb = if set == scene.current && scene.channel == 0 {
                active_srgb
            } else {
                scene.sets.get(set).and_then(Option::as_ref).is_some_and(|s| srgb(&s.doc))
            };
            let tint = if scene.source.extension == "obj" && set_srgb { m.obj_diffuse_tint } else { None };
            let maps = [
                (0, m.color_map.as_deref(), None),
                (1, m.roughness_map.as_deref(), m.roughness_component),
                (2, m.metallic_map.as_deref(), m.metallic_component),
                (3, m.normal_map.as_deref(), None),
                (4, m.occlusion_map.as_deref(), m.occlusion_component),
            ];
            for (channel, map, component) in maps {
                if !wanted(set, channel) {
                    continue;
                }
                let Some(bytes) = map.and_then(found) else { continue };
                out.push((
                    ModelTextureFile {
                        texture_set: u32::try_from(set).unwrap_or(0),
                        channel,
                        component: component.and_then(|c| i32::try_from(c).ok()).unwrap_or(-1),
                        bytes,
                    },
                    if channel == 0 { tint } else { None },
                ));
            }
        }
        out
    }

    /// [`CanvasSession::load_model_textures`] for the texture sets and channels `wanted` takes.
    fn load_textures(&self, wanted: impl Fn(usize, u32) -> bool) -> u32 {
        let Some(side) = self.model_info().map(|m| m.texture_size) else { return 0 };
        let mut loaded = 0;
        for (f, tint) in self.texture_files(wanted) {
            let Ok(decoded) = image::load_from_memory(&f.bytes) else { continue };
            let tint = tint.filter(|&t| {
                t != [1.0; 3]
                    && matches!(decoded.color(), image::ColorType::Rgb8 | image::ColorType::Rgba8)
                    && crate::tagged_png::model_colour_srgb_png(&f.bytes)
            });
            let picture = prepare_model_texture(decoded.to_rgba8(), side, f.channel, f.component, tint);
            if self.set_model_texture(f.texture_set, f.channel, picture.into_raw()) {
                loaded += 1;
            }
        }
        loaded
    }
}

/// Painted maps store premultiplied RGBA8. For a resized colour map with
/// transparency, associate (and apply any admitted OBJ tint to) the source
/// samples first: Triangle filtering must not spread an invisible texel's RGB.
/// A normal map is different: RGB encodes a vector, and the shader ignores
/// its alpha. Keep its decoded channels independent, including while resizing.
/// The existing encoded-space filtering and all other channel routes remain.
fn prepare_model_texture(
    mut picture: image::RgbaImage,
    side: u32,
    channel: u32,
    component: i32,
    tint: Option<[f32; 3]>,
) -> image::RgbaImage {
    let resize = picture.dimensions() != (side, side);
    let associated = resize && channel == 0 && picture.pixels().any(|px| px[3] != 255);
    if associated {
        associate_model_texture(&mut picture, component, tint);
    }
    if resize {
        picture = image::imageops::resize(&picture, side, side, image::imageops::FilterType::Triangle);
    }
    // Normal maps always arrive here without a component extraction or an
    // OBJ diffuse tint. Do not multiply their RGB vector by the decoded A.
    // In particular, a clear flat normal is still a flat normal to the shader.
    let normal_data = channel == 3 && component == -1 && tint.is_none();
    if !associated && !normal_data {
        associate_model_texture(&mut picture, component, tint);
    }
    picture
}

/// One component as grey, or colours associated with their alpha exactly once.
fn associate_model_texture(picture: &mut image::RgbaImage, component: i32, tint: Option<[f32; 3]>) {
    if let Some(tint) = tint {
        tint_obj_diffuse(picture, tint);
    } else {
        for px in picture.pixels_mut() {
            let [r, g, b, a] = px.0;
            px.0 = match usize::try_from(component).ok().and_then(|c| px.0.get(c).copied()) {
                Some(v) => [v, v, v, 255],
                None => {
                    let k = u16::from(a);
                    let mul = |c: u8| ((u16::from(c) * k + 127) / 255) as u8;
                    [mul(r), mul(g), mul(b), a]
                }
            };
        }
    }
}

/// Wavefront map_Kd multiplies Kd. The format does not declare an RGB transfer
/// curve; our admitted subset uses the ordinary sRGB sample convention for
/// both values, just as RGB material swatches do. Multiply in linear light
/// and encode before associating alpha in the canvas's premultiplied storage.
/// No extra image copy or per-pixel transfer-function calls; white axes use
/// exact integer legacy premultiplication, including the half-coverage cases.
fn tint_obj_diffuse(picture: &mut image::RgbaImage, tint: [f32; 3]) {
    use menrva_engine::profile::{decode, encode};
    let tables: [Option<[f32; 256]>; 3] = tint.map(|t| {
        (t != 1.0).then(|| {
            let factor = decode(t);
            std::array::from_fn(|i| match i {
                0 => 0.0,
                255 => t,
                _ => encode(decode(i as f32 / 255.0) * factor).clamp(0.0, 1.0),
            })
        })
    });
    for px in picture.pixels_mut() {
        let a = px.0[3];
        for (c, table) in px.0[..3].iter_mut().zip(&tables) {
            *c = match table {
                Some(table) => (table.get(usize::from(*c)).copied().unwrap_or(0.0) * f32::from(a))
                    .round()
                    .clamp(0.0, f32::from(a)) as u8,
                None => ((u16::from(*c) * u16::from(a) + 127) / 255) as u8,
            };
        }
    }
}

/// Why the environment compass has no current applied source to report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelEnvironmentCompassUnavailable {
    NoModel,
    AwaitingView,
    AwaitingEnvironment,
    EnvironmentNotApplied,
    InvalidLight,
}

/// A read-only study of six camera-facing virtual white matte planes under
/// the applied environment's diffuse light only. These are relative linear
/// RGB values, not calibrated illuminance or measurements of the model.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelEnvironmentCompass {
    pub environment_name: Option<String>,
    pub studio_axes: bool,
    /// The current exposure setting, separately from the unexposed samples.
    pub exposure: f32,
    /// Axis order: +X (right), -X (left), +Y (up), -Y (down), +Z (toward
    /// viewer), -Z (away).
    pub linear_rgb: [[f32; 3]; 6],
    pub relative_y: [f64; 6],
    /// Signed opposite-plane contrast; none for two zero-luminance planes.
    pub opposite_contrast: [Option<f64>; 3],
    /// Minimum/maximum among these six luminance samples, not global extrema.
    pub six_plane_fill_ratio: Option<f64>,
}

impl ModelEnvironmentCompass {
    fn from_axes(
        environment_name: Option<String>,
        studio_axes: bool,
        exposure: f32,
        linear_rgb: [[f32; 3]; 6],
    ) -> Option<Self> {
        if !exposure.is_finite() || exposure < 0.0 || linear_rgb.iter().flatten().any(|&c| !c.is_finite() || c < 0.0) {
            return None;
        }
        // Relative linear sRGB luminance. f64 also admits unusually bright
        // but finite linear-light samples without overflowing the ratios.
        let relative_y =
            linear_rgb.map(|[r, g, b]| 0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b));
        let [xp, xn, yp, yn, zp, zn] = relative_y;
        let opposite_contrast = [[xp, xn], [yp, yn], [zp, zn]].map(|[a, b]| (a + b > 0.0).then(|| (a - b) / (a + b)));
        let min = relative_y.iter().copied().fold(f64::INFINITY, f64::min);
        let max = relative_y.iter().copied().fold(0.0, f64::max);
        let six_plane_fill_ratio = (max > 0.0).then(|| min / max);
        Some(Self {
            environment_name,
            studio_axes,
            exposure,
            linear_rgb,
            relative_y,
            opposite_contrast,
            six_plane_fill_ratio,
        })
    }
}

impl CanvasSession {
    /// Rust-only read of the applied environment. Do not infer it from a
    /// selected name, force a prefilter or capture a frame on demand.
    pub fn model_environment_compass(&self) -> Result<ModelEnvironmentCompass, ModelEnvironmentCompassUnavailable> {
        use ModelEnvironmentCompassUnavailable as Error;
        let st = self.shared.lock();
        let scene = st.scene.as_ref().ok_or(Error::NoModel)?;
        if scene.environment.is_some() {
            return Err(Error::AwaitingEnvironment);
        }
        // A saved environment name is not yet the applied panorama when the
        // model reopens; the platform must load its actual source first.
        if scene.environment_name.is_some() && !scene.lit {
            return Err(Error::EnvironmentNotApplied);
        }
        let view = scene.view.as_ref().ok_or(Error::AwaitingView)?;
        let turn = if scene.studio_open {
            scene.studio_orbit().ok_or(Error::AwaitingView)?.rotation
        } else {
            scene.light_turn.unwrap_or([0.0, 0.0, 0.0, 1.0])
        };
        let rgb = view.environment_diffuse_axes(turn).ok_or(Error::InvalidLight)?;
        ModelEnvironmentCompass::from_axes(scene.environment_name.clone(), scene.studio_open, scene.exposure, rgb)
            .ok_or(Error::InvalidLight)
    }

    /// Bounded read-only UV diagnostic of the actual selected texture set.
    /// This is a Rust desktop report, not a new file format or channel owner.
    pub fn model_uv_diagnostic(
        &self,
    ) -> Option<Result<menrva_engine::mesh::uv_diagnostic::Report, menrva_engine::mesh::uv_diagnostic::Error>> {
        let st = self.shared.lock();
        let scene = st.scene.as_ref()?;
        Some(menrva_engine::mesh::uv_diagnostic::report(&scene.mesh, scene.current, scene.texture_size))
    }

    /// The selected light's authored settings and its actual screen geometry,
    /// from one model/camera snapshot. Desktop does not need two full light
    /// lists or a newly allocated vector of three projected values.
    pub fn desktop_model_light_on_screen(&self, index: u32) -> Option<(ModelLight, [f32; 3])> {
        let st = self.shared.lock();
        st.scene.as_ref()?.light_settings_at(index, st.window_size)
    }

    /// A desktop press owns the exact authored list revision hit under this
    /// same lock, not whichever light happens to occupy its row later.
    pub fn desktop_model_light_grab_at(&self, x: f32, y: f32) -> Option<DesktopModelLightOwner> {
        let st = self.shared.lock();
        let scene = st.scene.as_ref()?;
        scene.light_owner(scene.light_at(x, y, st.window_size)?)
    }

    pub fn desktop_model_light_owner_is_current(&self, owner: &DesktopModelLightOwner) -> bool {
        self.shared.lock().scene.as_ref().is_some_and(|scene| owner.matches(scene))
    }

    /// The settings menu must keep using the press's owner, even when another
    /// list mutation landed after the release but before the menu was drawn.
    pub fn desktop_model_light_settings(&self, owner: &DesktopModelLightOwner) -> Option<(ModelLight, [f32; 3])> {
        let st = self.shared.lock();
        let scene = st.scene.as_ref().filter(|scene| owner.matches(scene))?;
        scene.light_settings_at(owner.index, st.window_size)
    }

    /// Admit an edit and update its receipt as one lock-held operation. A
    /// successful edit by this holder must not retire its own remaining drag.
    /// False means the old index is no longer admitted, not a request to
    /// treat the press as camera movement instead.
    fn with_owned_point_light(&self, owner: &mut DesktopModelLightOwner, change: impl FnOnce(&mut State, u32)) -> bool {
        let mut st = self.shared.lock();
        if !st.scene.as_ref().is_some_and(|scene| owner.matches(scene)) {
            return false;
        }
        change(&mut st, owner.index);
        let Some(revision) = st.scene.as_ref().and_then(|scene| scene.light_list_revision) else { return false };
        owner.revision = revision;
        true
    }

    pub fn desktop_move_model_light(&self, owner: &mut DesktopModelLightOwner, dx: f32, dy: f32) -> bool {
        self.with_owned_point_light(owner, |st, index| self.move_point_light(st, index, dx, dy))
    }

    pub fn desktop_set_model_light(&self, owner: &mut DesktopModelLightOwner, light: ModelLight) -> bool {
        self.with_owned_point_light(owner, |st, index| self.set_point_light(st, index, light))
    }

    /// A structural action consumes the selected visit: never refresh the
    /// old receipt onto a row which might now mean a different light.
    /// None is stale; Some(false) is the existing light-cap refusal.
    pub fn desktop_duplicate_model_light(&self, owner: &DesktopModelLightOwner) -> Option<bool> {
        let mut st = self.shared.lock();
        if !st.scene.as_ref().is_some_and(|scene| owner.matches(scene)) {
            return None;
        }
        Some(self.duplicate_point_light(&mut st, owner.index))
    }

    pub fn desktop_delete_model_light(&self, owner: &DesktopModelLightOwner) -> bool {
        let mut st = self.shared.lock();
        if !st.scene.as_ref().is_some_and(|scene| owner.matches(scene)) {
            return false;
        }
        self.delete_point_light(&mut st, owner.index);
        true
    }

    /// The mobile holder crosses a binding boundary, but it is still admitted
    /// against one live Studio visit, model, and authored list under this lock.
    fn with_studio_light<R>(
        &self,
        grab: &StudioLightGrab,
        action: impl FnOnce(&mut State, &mut DesktopModelLightOwner) -> R,
    ) -> Option<R> {
        let mut owner = grab.owner.lock();
        let mut st = self.shared.lock();
        if !st.scene.as_ref().is_some_and(|scene| grab.matches(scene, &owner)) {
            return None;
        }
        Some(action(&mut st, &mut owner))
    }

    fn edit_studio_light(&self, grab: &StudioLightGrab, change: impl FnOnce(&mut State, u32)) -> bool {
        self.with_studio_light(grab, |st, owner| {
            change(st, owner.index);
            let Some(revision) = st.scene.as_ref().and_then(|scene| scene.light_list_revision) else { return false };
            owner.revision = revision;
            true
        })
        .unwrap_or(false)
    }

    fn set_point_light(&self, st: &mut State, index: u32, light: ModelLight) {
        let Some(slot) = st.scene.as_mut().and_then(|s| s.lights.get_mut(index as usize)) else { return };
        let light = light.sane();
        if *slot == light {
            return;
        }
        *slot = light;
        self.point_lights_changed(st);
    }

    fn duplicate_point_light(&self, st: &mut State, index: u32) -> bool {
        let Some(scene) = st.scene.as_mut() else { return false };
        let Some(light) = scene.lights.get(index as usize).copied() else { return false };
        if scene.lights.len() >= MOST_LIGHTS {
            return false;
        }
        let [dx, dy, dz] = DUPLICATE_OFFSET;
        // The offset is kept within the same admitted coordinates as a directly
        // set light, so duplicating at that limit cannot change on reopen.
        scene.lights.push(ModelLight { x: light.x + dx, y: light.y + dy, z: light.z + dz, ..light }.sane());
        self.point_lights_changed(st);
        true
    }

    fn delete_point_light(&self, st: &mut State, index: u32) {
        let Some(scene) = st.scene.as_mut() else { return };
        if index as usize >= scene.lights.len() {
            return;
        }
        scene.lights.remove(index as usize);
        self.point_lights_changed(st);
    }

    fn move_point_light(&self, st: &mut State, index: u32, dx: f32, dy: f32) {
        if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
            return;
        }
        let (w, h) = st.window_size;
        let Some(scene) = st.scene.as_mut() else { return };
        let Some(view) = scene.view.as_ref() else { return };
        let Some(orbit) = scene.studio_orbit() else { return };
        let Some(turn) = unit_turn(orbit.rotation) else { return };
        let Some(light) = scene.lights.get(index as usize).copied() else { return };
        // The same projection as before, applied to the authored light alone.
        // Do not construct a copy of all the converted lights merely to move one.
        let [x, y, z] = view.moved_place(&orbit, [light.x, light.y, light.z], dx, dy, w, h);
        if ![x, y, z].into_iter().all(f32::is_finite) {
            return;
        }
        let moved = ModelLight { x, y, z, ..light }.sane();
        if moved == light {
            return;
        }
        let Some(slot) = scene.lights.get_mut(index as usize) else { return };
        *slot = moved;
        // The model is lit from now on as seen here. The position and this
        // orientation are a single admitted edit, not two history receipts.
        scene.light_turn = Some(turn);
        scene.tell_view_light_turn();
        self.point_lights_changed(st);
    }

    /// A point-light list edit, already admitted by its caller. Lights are
    /// CPU-side view inputs, so a picture can use the new list without a window
    /// frame. As a saved model setting, it also retires the old save/loupe receipt.
    fn point_lights_changed(&self, st: &mut State) {
        let Some(scene) = st.scene.as_mut() else { return };
        // Reject even an ABA list change with equal visible values. A
        // theoretical exhausted counter fails closed instead of wrapping
        // an old desktop receipt back into admission.
        scene.light_list_revision = scene.light_list_revision.and_then(|n| n.checked_add(1));
        scene.tell_view_point_lights();
        st.revision += 1;
        self.shared.frame(st);
    }

    /// Moves the picture being placed as `change` says, if the result can
    /// still be represented by both its window box and its projection.
    fn change_picture(&self, change: impl FnOnce(&mut PicturePlace)) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if let Some(placing) = st.scene.as_mut().and_then(|s| s.placing.as_mut()) {
            let mut next = placing.place;
            change(&mut next);
            if !next.representable(placing.size) {
                // Keep the last admitted geometry and its carried picture;
                // do not partially apply the other components of this edit.
                return;
            }
            placing.place = next;
            self.shared.frame(st);
        }
    }

    /// `flags` of the model's look, one for each of `count`'s (false where none was set).
    fn look_flags(&self, flags: impl Fn(&MeshLook) -> &Vec<bool>, count: impl Fn(&Mesh) -> usize) -> Vec<bool> {
        let st = self.shared.lock();
        let Some(scene) = st.scene.as_ref() else { return Vec::new() };
        let set = flags(&scene.look);
        (0..count(&scene.mesh)).map(|i| set.get(i).copied().unwrap_or(false)).collect()
    }

    /// Changes the model's look as an undo step named `name` in the canvas painted on.
    fn change_look(&self, name: &str, change: impl FnOnce(&mut MeshLook, &Mesh)) {
        self.change_scene_look(name, |scene| change(&mut scene.look, &scene.mesh));
    }

    /// As change_look, also resolving the meant meshes under the same session lock.
    fn change_scene_look(&self, name: &str, change: impl FnOnce(&mut Scene)) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some(scene) = st.scene.as_mut() else { return };
        // a picture being placed holds the canvas's stroke open
        if scene.placing.is_some() {
            return;
        }
        let before = scene.look.clone();
        change(scene);
        if scene.look == before {
            return;
        }
        let after = scene.look.clone();
        let (part, channel) = (scene.current, scene.channel);
        if st.scene_shown() {
            st.scene_stroke_cancel();
        } else {
            st.finish_stroke();
        }
        st.settle();
        if let Some(c) = st.canvas.as_mut() {
            c.record_outside_change(name);
        }
        st.flush();
        let step = st.canvas.as_deref().and_then(Canvas::undo_step);
        if let (Some(step), Some(scene)) = (step, st.scene.as_mut()) {
            if scene.look_steps.len() >= MOST_CHOICE_STEPS {
                scene.look_steps.remove(0);
            }
            scene.look_steps.push(LookStep { part, channel, step, before, after });
        }
        st.revision += 1;
        self.shared.frame(st);
    }

    /// Clears only the requested kind of flag on the meshes strokes are meant for and their
    /// texture sets. Missing flags already mean false; a redundant action adds no history.
    fn change_meant_meshes(&self, name: &str, show: bool, unlock: bool) {
        self.change_scene_look(name, |scene| {
            let clear = |flags: &mut [bool], index: usize| {
                if let Some(flag) = flags.get_mut(index) {
                    *flag = false;
                }
            };
            for index in scene.meant_meshes() {
                let Some(part) = scene.set_of(index) else { continue };
                if show {
                    clear(&mut scene.look.hidden, index);
                    clear(&mut scene.look.sets_hidden, part);
                }
                if unlock {
                    clear(&mut scene.look.locked, index);
                    clear(&mut scene.look.sets_locked, part);
                }
            }
        });
    }
}

/// A texture set waiting while another is painted on: its document, its canvas once the model
/// has been drawn, and until then the pixels it was opened with.
pub(crate) struct TextureSet {
    doc: Document,
    canvas: Option<Box<Canvas>>,
    pending: Pixels,
    /// A layer to fill with one colour (premultiplied RGBA8) when its canvas is made, unless
    /// pixels wait for it: a new set's Base Layer, with what the model's material gives.
    fill: Option<(LayerId, [u8; 4])>,
    /// The files its layers were read from: one not changed since its canvas was made is still as
    /// its file is, and a save takes that.
    files: HashMap<LayerId, PathBuf>,
}

impl TextureSet {
    /// A set not drawn yet, with the pixels its layers wait with.
    fn opened(doc: Document, pending: Pixels) -> TextureSet {
        TextureSet { doc, canvas: None, pending, fill: None, files: HashMap::new() }
    }

    fn empty(side: u32) -> TextureSet {
        TextureSet::opened(empty_texture(side), Vec::new())
    }

    /// A new set with `structure`'s layers, its Base Layer (if it still has it) filled with
    /// `rgba` once it is drawn.
    fn filled(side: u32, structure: &Document, rgba: [u8; 4]) -> TextureSet {
        let mut set = TextureSet::empty(side);
        follow_layers(&mut set, structure, None);
        let base = base_layer();
        set.fill = set.doc.layer(base).is_some().then_some((base, rgba));
        set
    }

    /// The pixels waiting for its canvas, its fill made into pixels (taken: it is given once).
    fn take_pending(&mut self) -> Pixels {
        let mut out = std::mem::take(&mut self.pending);
        if let Some((id, rgba)) = self.fill.take()
            && self.doc.layer(id).is_some()
            && !out.iter().any(|(l, _)| *l == id)
        {
            out.insert(0, (id, Opened::Pixels(solid(self.doc.width(), rgba))));
        }
        out
    }

    /// The pixels waiting for its canvas with its fill, kept waiting.
    fn pending_with_fill(&self) -> Pixels {
        let mut out = self.pending.clone();
        if let Some((id, rgba)) = self.fill
            && self.doc.layer(id).is_some()
            && !out.iter().any(|(l, _)| *l == id)
        {
            out.insert(0, (id, Opened::Pixels(solid(self.doc.width(), rgba))));
        }
        out
    }
}

/// An actual rendered layer's identity, not a revision of the channel selected in the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ModelChannelThumbnailVersion {
    pub canvas: u64,
    pub pixels: u64,
}

/// A material tile's current owner. Pending is never a rendered picture receipt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModelChannelThumbnailSource {
    Missing,
    Pending(Option<ModelChannelThumbnailVersion>),
    Rendered(ModelChannelThumbnailVersion),
}

impl ModelChannelThumbnailVersion {
    fn of(canvas: &Canvas, id: LayerId) -> Self {
        Self { canvas: canvas.id(), pixels: canvas.layer_version(id) }
    }
}

/// One active model layer's source, before its thumbnail is requested by the mobile host.
/// Pending work cannot match a cached rendered picture, even with the same last version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ModelActiveLayerThumbnailSource {
    pub id: u64,
    pub version: ModelChannelThumbnailVersion,
    pub pending: bool,
}

/// The actual rendered owner of a read, rather than the version observed before it started.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ModelActiveLayerThumbnailRead {
    pub version: ModelChannelThumbnailVersion,
    pub image: crate::layers::ThumbnailImage,
}

/// Whether a stroke laying down `amount` (0..1) leaves a texel of `value` as it is: the same
/// value, and one a byte holds exactly (so the texel, the material's own value, is the same).
fn same_texel(amount: f32, value: f32) -> bool {
    let byte = value * 255.0;
    (amount - value).abs() < 1e-6 && (byte - byte.round()).abs() < 1e-3
}

/// The layer every texture set starts with: its Base Layer.
fn base_layer() -> LayerId {
    empty_texture(1).layers().first().map_or(LayerId(1), |l| l.id)
}

/// A `side` square of one colour (premultiplied RGBA8).
fn solid(side: u32, rgba: [u8; 4]) -> Vec<u8> {
    rgba.repeat((side as usize) * (side as usize))
}

/// A colour, roughness or metalness (0..1) as a Base Layer is filled with it: opaque.
fn opaque(rgb: [f32; 3]) -> [u8; 4] {
    let [r, g, b] = rgb.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    [r, g, b, 255]
}

/// A new texture set's document: `side` square, its one layer the Base Layer, nothing painted (the
/// part's base colour shows).
fn empty_texture(side: u32) -> Document {
    let mut doc = Document::new(side, side);
    doc.background_visible = false;
    if let Some(id) = doc.layers().first().map(|l| l.id) {
        doc.rename(id, "Base Layer");
    }
    doc
}

/// The model's files as they were opened, kept to be saved with the artwork: the model, its
/// kind (its file name's extension) and an OBJ's material file.
pub(crate) struct ModelSource {
    bytes: Vec<u8>,
    extension: String,
    mtl: Option<String>,
}

/// A feature of a model that painting on it may not go well with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModelWarning {
    /// Texels several surfaces share: paint on one shows on the others.
    OverlappingUvs,
    /// Texture coordinates outside the texture: paint shows on every repeat.
    RepeatingTextures,
}

/// How much of a texture set may be covered twice before it's worth a warning.
const OVERLAP_WARNED: f32 = 0.01;

/// What a newly opened model warns of.
fn warnings_of(mesh: &Mesh) -> Vec<ModelWarning> {
    let mut out = Vec::new();
    if (0..mesh.parts.len()).any(|i| mesh.uv_overlap(i, 256) > OVERLAP_WARNED) {
        out.push(ModelWarning::OverlappingUvs);
    }
    if mesh.repeats_textures() {
        out.push(ModelWarning::RepeatingTextures);
    }
    out
}

/// A file picked along with a model: an OBJ's material file, or an image its materials map.
#[derive(Clone, Debug, uniffi::Record)]
pub struct ModelFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// What a model takes from the files picked with it: an OBJ the material file it names (or the
/// only one), and the rest as the images its materials may map. A USDZ packs its own.
fn companions(model: &[u8], extension: &str, files: Vec<ModelFile>) -> (Option<String>, Vec<ModelFile>) {
    if extension == "usdz" {
        return (None, Vec::new());
    }
    if extension != "obj" {
        return (None, files);
    }
    let (libraries, images): (Vec<ModelFile>, Vec<ModelFile>) =
        files.into_iter().partition(|f| extension_of(&f.name) == "mtl");
    let named = String::from_utf8_lossy(model).lines().find_map(|line| {
        let rest = line.trim_start().strip_prefix("mtllib")?;
        rest.starts_with(char::is_whitespace).then(|| rest.trim().to_owned())
    });
    let only = if libraries.len() == 1 { libraries.first() } else { None };
    let chosen = named.and_then(|n| companion(&libraries, &n)).or(only);
    (chosen.map(|f| String::from_utf8_lossy(&f.bytes).into_owned()), images)
}

/// The file among `files` that `path` (as a model's file gives it, relative to the model) names:
/// the one at that path, else the one with its name, ignoring case either way.
fn companion<'a>(files: &'a [ModelFile], path: &str) -> Option<&'a ModelFile> {
    let wanted = tidy_path(path);
    files.iter().find(|f| tidy_path(&f.name) == wanted).or_else(|| files.iter().find(|f| same_file(&f.name, path)))
}

/// A relative path as compared: forward slashes, no `./` parts, lower case.
fn tidy_path(path: &str) -> String {
    let path = path.trim().replace('\\', "/").to_lowercase();
    path.split('/').filter(|p| !p.is_empty() && *p != ".").collect::<Vec<_>>().join("/")
}

/// Whether two paths name the same file: their last parts, ignoring case.
fn same_file(a: &str, b: &str) -> bool {
    let last = |p: &str| p.trim().rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
    last(a) == last(b)
}

/// A model zipped up with the files it needs, as a folder of them would be: an OBJ with its
/// material file and images, a USD with its images.
struct Zipped {
    /// The model's path in the zip.
    name: String,
    model: Vec<u8>,
    /// Every other file in the zip, named by its path from the model's folder.
    files: Vec<ModelFile>,
}

/// Whether a file's name is one of a model's kinds that open.
fn is_model_name(name: &str) -> bool {
    matches!(extension_of(name).as_str(), "obj" | "usdz" | "usdc" | "usda" | "usd")
}

/// The model in zip `bytes` (the first of those nearest its top), if it holds one and isn't a
/// package of another kind (an artwork or brushes). Folders, and the hidden files another system
/// adds when it zips (`__MACOSX/`, `._` files), are passed over.
fn zipped_model_name(zip: &menrva_engine::zip::ZipReader<'_>) -> Option<String> {
    model_name_among(zip.names())
}

/// The model a zip holding `names` holds (see [`zipped_model_name`]).
pub(crate) fn model_name_among<'n>(names: impl Iterator<Item = &'n str>) -> Option<String> {
    let files: Vec<&str> = names
        .filter(|n| {
            let last = n.rsplit('/').next().unwrap_or(n);
            !n.ends_with('/') && !n.starts_with("__MACOSX/") && !last.starts_with("._") && !last.is_empty()
        })
        .collect();
    let package = files.iter().any(|n| {
        let last = n.rsplit('/').next().unwrap_or(n);
        matches!(last, "Document.archive" | "artwork.json" | "Brush.archive" | "brushset.plist")
    });
    if package {
        return None;
    }
    let depth = |n: &str| n.matches('/').count();
    let models = files.iter().filter(|n| is_model_name(n));
    let nearest = models.clone().map(|n| depth(n)).min()?;
    models.into_iter().find(|n| depth(n) == nearest).map(|n| (*n).to_owned())
}

/// The model in a zip and the other files beside it (see [`zipped_model_name`]).
fn unzip_model(bytes: &[u8]) -> Option<Zipped> {
    let zip = menrva_engine::zip::ZipReader::new(bytes)?;
    let name = zipped_model_name(&zip)?;
    let model = zip.read(&name)?;
    let folder = name.rsplit_once('/').map_or("", |(f, _)| f);
    let mut files = Vec::new();
    for entry in zip.names() {
        let last = entry.rsplit('/').next().unwrap_or(entry);
        if entry == name || entry.ends_with('/') || entry.starts_with("__MACOSX/") || last.starts_with("._") {
            continue;
        }
        let Some(bytes) = zip.read(entry) else { continue };
        let relative =
            if folder.is_empty() { Some(entry) } else { entry.strip_prefix(folder).and_then(|r| r.strip_prefix('/')) };
        files.push(ModelFile { name: relative.unwrap_or(entry).to_owned(), bytes });
    }
    Some(Zipped { name, model, files })
}

fn is_model_artwork_member(name: &str) -> bool {
    !name.contains('/') && name.starts_with("model.") && is_model_name(name)
}

/// Whether a zip holding `names` is a model's artwork: its folder, as
/// [`CanvasSession::export_model_artwork`] writes it.
pub(crate) fn is_model_artwork<'n>(mut names: impl Iterator<Item = &'n str>) -> bool {
    let (mut artwork, mut model) = (false, false);
    names.any(|n| {
        artwork |= n == "artwork.json";
        model |= is_model_artwork_member(n);
        artwork && model
    })
}

/// Checked model-kind inspection for the desktop Gallery's explicit Share
/// owner. Never interpret a failed/partial inventory as an ordinary canvas.
/// Same literal member-name predicate as holds_model; not a model decode.
pub fn gallery_share_model_kind(dir: &Path) -> std::io::Result<bool> {
    let (mut artwork, mut model) = (false, false);
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name();
        let name = name.to_string_lossy();
        artwork |= name == "artwork.json";
        model |= is_model_artwork_member(&name);
    }
    if !artwork {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "missing saved artwork marker"));
    }
    Ok(model)
}

/// Every file under `dir` into `zip`, named by its path from `root`.
fn zip_folder(zip: &mut menrva_engine::zip::ZipWriter, root: &Path, dir: &Path) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            zip_folder(zip, root, &path)?;
        } else if let Ok(name) = path.strip_prefix(root) {
            let name: Vec<String> = name.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            zip.add(&name.join("/"), &fs::read(&path)?);
        }
    }
    Ok(())
}

/// The folder `dir` zipped into one file at `path`.
fn write_zipped(dir: &Path, path: &str) -> Result<(), MobileError> {
    let mut zip = menrva_engine::zip::ZipWriter::new();
    zip_folder(&mut zip, dir, dir).map_err(|e| file_error(crate::message!("saving"), e))?;
    let bytes = zip.finish();
    write_atomically(Path::new(path), |p| {
        crate::storage::write(p, &bytes).map_err(|e| file_error(crate::message!("saving"), e))
    })
}

/// Whether the artwork saved in `dir` is a model's: of the layered packages, only ours holds it.
#[uniffi::export]
pub fn holds_model(dir: String) -> bool {
    let names: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    is_model_artwork(names.iter().map(String::as_str))
}

/// The artwork saved in `dir`, if it is a model's, as one file at `path` that comes back whole (as
/// [`CanvasSession::export_model_artwork`] writes an open one): false, with nothing written, if it
/// is another.
#[uniffi::export]
pub fn share_model_artwork(dir: String, path: String) -> Result<bool, MobileError> {
    let model = holds_model(dir.clone());
    if model {
        write_zipped(Path::new(&dir), &path)?;
    }
    Ok(model)
}

/// Unpacks a model's artwork (see [`CanvasSession::export_model_artwork`]) from file `path` into
/// the empty folder `dir`. Unknown or replaced contents are retained on failure.
#[uniffi::export]
pub fn unpack_model_artwork(path: String, dir: String) -> bool {
    crate::gallery::unpack_common_model_artwork(Path::new(&path), Path::new(&dir))
}

// The Gallery's reserved import owns its first-save marker and cleanup.
// The reviewed reader never recursively erases a path, and never replaces
// an existing file. Its caller publishes the exact retained marker.
pub(crate) fn unpack_reviewed_model_artwork(path: &Path, root: &Path, current: impl Fn() -> bool) -> bool {
    let Ok(bytes) = fs::read(path) else { return false };
    let Some(zip) = menrva_engine::zip::ZipReader::new(&bytes) else { return false };
    if !is_model_artwork(zip.names()) || !current() {
        return false;
    }
    let inside = |name: &str| {
        let parts = || name.split('/');
        !name.contains('\\') && !name.contains(':') && parts().all(|p| !p.is_empty() && p != "." && p != "..")
    };
    if zip.names().any(|n| {
        matches!(
            n.split('/').next(),
            Some(crate::gallery::UNSAVED | crate::gallery::MAKING | crate::gallery::IMPORTING)
        )
    }) {
        return false;
    }
    let (document, rest): (Vec<_>, Vec<_>) =
        zip.names().filter(|n| !n.ends_with('/') && inside(n)).partition(|n| *n == "artwork.json");
    let mut seen = std::collections::HashSet::new();
    if document.len() != 1 || rest.iter().any(|name| !seen.insert(*name)) {
        return false;
    }
    rest.into_iter()
        .chain(document)
        .try_for_each(|name| {
            if !current() {
                return Err(());
            }
            let bytes = zip.read(name).ok_or(())?;
            let to = root.join(name);
            to.parent().map_or(Ok(()), fs::create_dir_all).map_err(|_| ())?;
            if !current() {
                return Err(());
            }
            crate::storage::write_new_export_bytes(&to, &bytes).map(|_| ()).map_err(|_| ())
        })
        .is_ok()
}

/// The model a zip of one holds (its path in the zip), as the gallery's Import opens it; none if
/// it holds none or is an artwork, a layered package or brushes.
#[uniffi::export]
pub fn zip_model_name(bytes: Vec<u8>) -> Option<String> {
    zipped_model_name(&menrva_engine::zip::ZipReader::new(&bytes)?)
}

/// Sets flag `index` of `flags`, `count` of them.
fn set_flag(flags: &mut Vec<bool>, count: usize, index: u32, value: bool) {
    flags.resize(count, false);
    if let Some(f) = flags.get_mut(index as usize) {
        *f = value;
    }
}

/// The places of the flags set.
fn places(flags: &[bool]) -> Vec<usize> {
    flags.iter().enumerate().filter(|(_, f)| **f).map(|(i, _)| i).collect()
}

/// The kinds of model file that open: OBJ (with its MTL), USDZ, and USD binary or text.
fn read_model(bytes: &[u8], extension: &str, mtl: Option<&str>) -> Result<Mesh, MeshError> {
    match extension {
        "obj" => read_obj(&String::from_utf8_lossy(bytes), mtl),
        "usdz" => read_usdz(bytes),
        "usdc" => read_usdc(bytes),
        "usda" | "usd" => read_usd(bytes),
        _ => Err(MeshError::Unreadable),
    }
}

/// A model file's kind from its name, lower case.
fn extension_of(name: &str) -> String {
    name.rsplit_once('.').map_or("", |(_, e)| e).to_ascii_lowercase()
}

/// The actual composite texture belongs to a particular Canvas, not its
/// active/waiting position. Its redraw count is meaningful only on that owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct ModelRenderedComposite {
    canvas: u64,
    redraws: u64,
}

impl ModelRenderedComposite {
    fn of(c: &Canvas) -> Self {
        Self { canvas: c.id(), redraws: c.composites() }
    }
}

/// Keep the renderer's existing active/waiting rebind rules independent
/// of whether the actual rendered material source changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ModelCompositeBinding {
    source: ModelRenderedComposite,
    session_own: bool,
}

impl ModelCompositeBinding {
    fn of(c: &Canvas, session_own: bool) -> Self {
        Self { source: ModelRenderedComposite::of(c), session_own }
    }
}

type ModelCompositeBindings = [Option<ModelCompositeBinding>; 3];

/// The changed Color chains submitted together behind one exact marker.
/// Neither the frame submission index nor an earlier preview is proof.
struct PendingAlbedoFrame {
    updates: Vec<AlbedoUpdate>,
    proof: menrva_gpu::PendingProduction,
}

#[derive(Clone, Copy)]
struct AlbedoUpdate {
    part: usize,
    binding: ModelCompositeBinding,
    retains_prefix: bool,
}

impl PendingAlbedoFrame {
    fn update(&self, part: usize) -> Option<AlbedoUpdate> {
        let i = self.updates.binary_search_by_key(&part, |u| u.part).ok()?;
        self.updates.get(i).copied()
    }

    fn binding(&self, part: usize) -> Option<ModelCompositeBinding> {
        self.update(part).map(|u| u.binding)
    }
}

fn same_albedo_owner(a: ModelCompositeBinding, b: ModelCompositeBinding) -> bool {
    a.source.canvas == b.source.canvas && a.session_own == b.session_own
}

/// If a later command replaces a pending one, cover every unproved change
/// since the last proved source. A pending different owner may have
/// overwritten the whole chain, even though its marker was not read.
fn can_reuse_albedo_prefix(
    proved: ModelCompositeBinding,
    target: ModelCompositeBinding,
    uncertain: bool,
    earlier: Option<AlbedoUpdate>,
) -> bool {
    same_albedo_owner(proved, target)
        && (!uncertain
            || earlier.is_some_and(|queued| {
                queued.retains_prefix
                    && same_albedo_owner(queued.binding, target)
                    && proved.source.redraws <= queued.binding.source.redraws
                    && queued.binding.source.redraws <= target.source.redraws
            }))
}

/// A native mesh row's exact authored Normal/AO and already rendered
/// Color/Roughness/Metallic receipt. Role-only changes are not image changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModelSubmeshThumbnailVersion {
    pub surface: u64,
    rendered: [Option<ModelRenderedComposite>; 3],
}

impl ModelSubmeshThumbnailVersion {
    fn of(surface: u64, bindings: &ModelCompositeBindings) -> Self {
        Self { surface, rendered: bindings.map(|b| b.map(|b| b.source)) }
    }
}

pub(crate) struct Scene {
    mesh: Mesh,
    source: Arc<ModelSource>,
    view: Option<MeshView>,
    /// How the model was last seen, until it is drawn again.
    orbit: Option<Orbit>,
    /// The texture sets by part; the current one's place is empty (it is the session's own).
    sets: Vec<Option<TextureSet>>,
    current: usize,
    /// Each texture set's side (pixels).
    texture_size: u32,
    /// The stroke as drawn on the screen: a canvas the window's size, and what it covers.
    screen: Option<(Document, Box<Canvas>)>,
    bounds: IRect,
    /// The redraws of the screen's canvas there had been when the stroke was last carried onto the
    /// model; none before its first time.
    carried_at: Option<u64>,
    /// The producer whose tentative reached tiles and screen checkpoint
    /// have not yet been proved. Neither is a consumption receipt.
    pending_color: Option<PendingColorCarry>,
    color_recovering: bool,
    #[cfg(test)]
    refuse_color_projection: bool,
    #[cfg(test)]
    former_unproved_material_final: bool,
    #[cfg(test)]
    refuse_final_material: Option<usize>,
    #[cfg(test)]
    former_unproved_color_carry: bool,
    /// Exact bindings most recently published to this view, by immutable part and
    /// Color/Roughness/Metallic. Desktop copies this immutable receipt without
    /// scanning or retaining any of the GPU textures themselves.
    composites_shown: Arc<Vec<ModelCompositeBindings>>,
    /// A Color chain may have been encoded but not proved. Keep its
    /// last confirmed source separate from this physical uncertainty.
    pending_albedo: Option<PendingAlbedoFrame>,
    albedo_uncertain: Vec<bool>,
    // At most two additional proof-driven frames during a sustained refusal.
    albedo_failures: u8,
    #[cfg(test)]
    refuse_albedo_frame: bool,
    #[cfg(test)]
    defer_albedo_poll: bool,
    #[cfg(test)]
    albedo_frame_work: (usize, usize, usize),
    /// Strokes reach every surface under them, not only the nearest.
    paint_through: bool,
    /// The current texture set is shown flat, as a canvas, in place of the model.
    flat: bool,
    /// An environment to light the model by, waiting for the next frame to be set up.
    environment: Option<menrva_engine::environment::Equirect>,
    /// One automatic retry of a failed selected panorama, not an idle spin.
    environment_retry: bool,
    #[cfg(test)]
    refuse_environment_prefilter: bool,
    #[cfg(test)]
    environment_prefilter_work: usize,
    /// The environment's name, kept with the model (none: the app's default).
    environment_name: Option<String>,
    /// How bright the light is taken (1 as it is; 0 to 5).
    exposure: f32,
    /// The environment shows behind the model (else the canvas's surround); and whether one has
    /// been set up yet.
    environment_shown: bool,
    lit: bool,
    /// The lights it is lit by, as the interface sets them.
    lights: Vec<ModelLight>,
    // Runtime-only authored-list revision; not a persisted light ID or
    // renderer upload receipt. Initial file/packed lights precede any grab.
    light_list_revision: Option<u64>,
    #[cfg(test)]
    former_point_light_frame_list: bool,
    /// Publications, authored entries converted, and former nonempty list replacements.
    #[cfg(test)]
    point_light_work: (usize, usize, usize),
    /// How the light is turned against the camera it stays with: the studio's camera as it was
    /// last turned (none: never). And what it was when the studio opened.
    light_turn: Option<[f32; 4]>,
    light_turn_kept: Option<[f32; 4]>,
    /// The Lighting Studio is showing, seen through its own camera (kept while the model is open).
    studio_open: bool,
    /// Runtime-only visit receipt. Closing and reopening unchanged lights
    /// must not revive a mobile touch or a late settings callback.
    studio_light_visit: Option<Arc<()>>,
    studio: Option<Orbit>,
    /// The texture shows flat only for a tool that works on it, back to the model when it ends.
    flat_for_tool: bool,
    /// A picture being placed on the model.
    placing: Option<PlacedPicture>,
    /// What a model opened from its file warns of, until it has been said.
    warnings: Vec<ModelWarning>,
    /// What fills and adjustments reach while meshes are picked: the meshes it was made for, and
    /// where they lie in the texture.
    reach: Option<(Vec<usize>, menrva_engine::selection::Mask)>,
    /// The selection as it was before an adjustment was kept to the meshes picked.
    held_selection: Option<Option<menrva_engine::selection::Mask>>,
    /// How the Reference window sees the model, from when it first has.
    reference_orbit: Option<Orbit>,
    /// The window as the eyedropper last saw it.
    seen: Option<SeenFrame>,
    /// What of the model is hidden, locked and picked.
    look: MeshLook,
    #[cfg(test)]
    former_mesh_flag_vectors: bool,
    /// Predicate visits, flags copied into temporary vectors, and nonempty vector owners.
    #[cfg(test)]
    mesh_flag_work: (usize, usize, usize),
    /// The hide, lock and pick changes, each an undo step in the canvas it was made on.
    look_steps: Vec<LookStep>,
    /// Each part's roughness and metalness documents, once made; the place of the channel painted
    /// is empty (it is the session's own).
    channels: Vec<[Option<TextureSet>; 2]>,
    /// The channel painted on the current part: 0 its colour, 1 roughness, 2 metalness. While it
    /// isn't the colour, the part's colour document waits in [`Scene::sets`].
    channel: usize,
    /// A channel's tile is chosen under the current layer (shown blue, painting going to that
    /// channel), not the layer's own row.
    tile_chosen: bool,
    /// The tiles chosen (and rows chosen again), each an undo step in the channels it was made
    /// between.
    tile_steps: Vec<TileStep>,

    /// The images picked with an OBJ, until its materials' maps have been taken from them.
    picked: Vec<ModelFile>,
    /// Each part's normal and occlusion maps from the model's file (RGBA8, the texture size
    /// square), shown as they are; and whether the view has them as they are now.
    surface_maps: Vec<[Option<Arc<Vec<u8>>>; 2]>,
    /// Effective raw Normal/AO replacements, independently by immutable model part.
    /// The opening model owner distinguishes the freshly imported/reopened baseline.
    surface_revisions: Arc<Vec<u64>>,
    surface_shown: bool,
    /// The exact immutable source of each map installed on the current view.
    /// A weak receipt cannot keep a replaced map's raw pixel bytes alive;
    /// it does keep allocation identity unambiguous until the next upload.
    surface_uploaded: Vec<[Option<Weak<Vec<u8>>>; 2]>,
    /// Actual map binding updates and nonempty map uploads.
    #[cfg(test)]
    surface_upload_work: (usize, usize),
    /// The stroke under way changes what's under it (a smudge, wet paint): the layer as the camera
    /// saw it as it began, on the screen's canvas, and as it was.
    laying: Option<wgpu::TextureView>,
    #[cfg(test)]
    refuse_seen_baseline: bool,
    #[cfg(test)]
    former_deferred_drawn_cancel: bool,
    #[cfg(test)]
    refuse_projected_grain: bool,
    #[cfg(test)]
    refuse_picture_projection: bool,
    #[cfg(test)]
    force_stale_picture_part: bool,
    /// A stroke is being carried onto the model each frame; `ending`: once more, then it ends.
    pub(crate) stroking: bool,
    ending: bool,
    /// What the stroke on the current part's colour lays down in its roughness and metalness as
    /// well (a stroke on the colour paints all three), while it goes on.
    material_paint: Option<[MaterialPaint; 2]>,
    #[cfg(test)]
    refuse_material_begin: Option<usize>,
    #[cfg(test)]
    refuse_material_fill: Option<usize>,
    /// A proved Color checkpoint whose linked previews still need to
    /// take turns in the one shared material target.
    material_preview: Option<MaterialPreview>,
    #[cfg(test)]
    former_unproved_material_preview: bool,
    #[cfg(test)]
    refuse_preview_material: Option<usize>,
    #[cfg(test)]
    defer_preview_material_poll: bool,
    /// The brush's roughness and metalness sources as textures, with their keys.
    material_sources: [Option<ModelMaterialSource>; 2],
    material_source_serial: u64,
    #[cfg(test)]
    refuse_material_source: Option<usize>,
    /// Strokes that painted the colour, roughness and metalness together, indexed by texture
    /// part. Each record names the exact canvas and step of its channels; it stays while any
    /// of those owners still keeps its step, independently of paint on other parts.
    joint_steps: HashMap<usize, Vec<JointStep>>,
    /// The brush's grain as a texture, with its key (its own image's, or its built-in one's with
    /// the top bit set), for a stroke's grain read along the model's axes.
    grain_source: Option<(u64, wgpu::TextureView)>,
    /// The stroke textures the texture sets' canvases draw their strokes in by turns, made when
    /// first wanted: the colours', and the roughness and metalness's (a stroke on a colour draws
    /// in one of each at once, one channel after the other).
    strokes: [Option<SharedStroke>; 2],
}

/// A whole batch is pinned to the exact already-proved Color receipt and
/// the original active material owners. Only one role's output can be
/// outstanding in the shared destination, including during a retry.
struct MaterialPreview {
    color: u64,
    checkpoint: u64,
    part: usize,
    layer: LayerId,
    owners: [Option<u64>; 2],
    dirty: IRect,
    next: usize,
    recovering: bool,
    pending: Option<(Arc<Vec<IRect>>, menrva_gpu::PendingProduction)>,
}

enum MaterialPreviewStatus {
    Done,
    Waiting(bool),
    NewLanding,
    LostOwner,
}

/// A preview does not allocate an additional stroke-sized texture or wait
/// on a production fence. A role's exact producer must be proved and its
/// composite submitted before another role writes the shared destination.
fn carry_material_preview(
    gpu: &Gpu,
    scene: &mut Scene,
    color: &Canvas,
    layer: LayerId,
    size: (u32, u32),
    dirty: Option<IRect>,
) -> MaterialPreviewStatus {
    use MaterialPreviewStatus as S;
    let Some(paint) = scene.material_paint else { return S::Done };
    if paint
        .iter()
        .zip(&scene.material_sources)
        .any(|(p, source)| linked_material_source(source.as_ref(), p.source).is_none())
    {
        return S::LostOwner;
    }
    let part = scene.current;
    let Some(checkpoint) = scene.carried_at else { return S::LostOwner };
    if scene.channel != 0 || !color.has_stroke() {
        return S::LostOwner;
    }
    // The pending role may have been encoded at the previous camera or
    // mesh visibility. It must not be combined with another role at a new
    // landing. Retire it without consumption and recover the full Color
    // checkpoint, including all previous preview dirt.
    scene.tell_view_what_shows();
    scene.tell_view_what_takes_paint();
    let Some(view) = scene.view.as_mut() else { return S::LostOwner };
    view.paint_through = scene.paint_through;
    view.within = color.selection_view().cloned();
    if !view.carried_matches_landing(part, size) {
        scene.material_preview = None;
        scene.carried_at = None;
        scene.color_recovering = true;
        view.invalidate_carried_stroke();
        return S::NewLanding;
    }
    let Some(channels) = scene.channels.get_mut(part) else { return S::LostOwner };
    let owners = channels.each_ref().map(|s| s.as_ref().and_then(|s| s.canvas.as_ref()).map(|c| c.id()));
    if owners != paint.map(|p| p.owner) || channels.iter().zip(owners).any(|(s, owner)| s.is_some() != owner.is_some())
    {
        return S::LostOwner;
    }
    if owners.iter().all(Option::is_none) {
        return S::Done;
    }
    let Some(shared) = scene.strokes[1].as_ref() else { return S::LostOwner };
    for set in channels.iter().flatten() {
        let Some(target) = set.canvas.as_ref() else { return S::LostOwner };
        if set.doc.current() != layer || !target.admits_final_drawn_target(layer, shared) {
            return S::LostOwner;
        }
    }
    let mut preview = match scene.material_preview.take() {
        Some(existing) => {
            if (existing.color, existing.checkpoint, existing.part, existing.layer, existing.owners)
                != (color.id(), checkpoint, part, layer, owners)
            {
                return S::LostOwner;
            }
            existing
        }
        None => {
            let Some(dirty) = dirty else { return S::Done };
            MaterialPreview {
                color: color.id(),
                checkpoint,
                part,
                layer,
                owners,
                dirty,
                next: 0,
                recovering: false,
                pending: None,
            }
        }
    };
    while preview.next < 2 {
        let k = preview.next;
        let Some(set) = channels.get_mut(k).and_then(Option::as_mut) else {
            preview.next += 1;
            continue;
        };
        let Some(target) = set.canvas.as_mut() else { return S::LostOwner };
        if let Some((parts, proof)) = preview.pending.take() {
            #[cfg(test)]
            if scene.defer_preview_material_poll {
                preview.pending = Some((parts, proof));
                scene.material_preview = Some(preview);
                return S::Waiting(true);
            }
            match proof.poll(gpu) {
                Ok(menrva_gpu::ProductionPoll::Proven) => {
                    target.stroke_drawn_in(&parts);
                    target.render(gpu, &mut set.doc, None);
                    // The consumer was submitted before the next producer
                    // can overwrite the shared target on this same queue.
                    preview.next += 1;
                    preview.recovering = false;
                    continue;
                }
                Ok(menrva_gpu::ProductionPoll::Pending(proof)) => {
                    preview.pending = Some((parts, proof));
                    scene.material_preview = Some(preview);
                    return S::Waiting(true);
                }
                Err(e) => {
                    log::warn!("projected material preview {k} was not proved: {e}");
                    let again = !preview.recovering;
                    preview.recovering = true;
                    scene.material_preview = Some(preview);
                    // Do not consume another role's old bytes, forget
                    // the obligation on an unchanged screen, or keep
                    // scheduling retries after a sustained refusal.
                    return S::Waiting(again);
                }
            }
        }
        let Some(&material) = paint.get(k) else { return S::LostOwner };
        let Some(source) =
            linked_material_source(scene.material_sources.get(k).and_then(Option::as_ref), material.source)
        else {
            return S::LostOwner;
        };
        let look = menrva_gpu::MaterialLook {
            amount: material.amount,
            source,
            tile: material.tile,
            follows_camera: material.follows_camera,
        };
        let whole = preview.recovering || target.spreads_changes(&set.doc);
        let parts = if whole {
            view.carried_parts_shared()
        } else {
            Arc::new(vec![preview.dirty.union(target.waiting_to_composite())])
        };
        let mut encoder =
            gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("3D material preview") }); // i18n: literal
        if !view.carry_material_checked(
            gpu,
            &mut encoder,
            part,
            k,
            color.stroke_view(),
            &look,
            shared.view(),
            &parts,
            whole,
        ) {
            let again = !preview.recovering;
            preview.recovering = true;
            scene.material_preview = Some(preview);
            return S::Waiting(again);
        }
        #[cfg(test)]
        if scene.refuse_preview_material == Some(k) {
            gpu.refuse_work(true);
        }
        let proof = gpu.submit_pending_proof(encoder);
        #[cfg(test)]
        if scene.refuse_preview_material == Some(k) {
            gpu.refuse_work(false);
        }
        match proof {
            Ok(proof) => {
                // Recovery redraws and clears the whole current role.
                // Include old preview dirt even if the new reach shrank.
                let shown = if preview.recovering {
                    Arc::new(vec![IRect::from_size(view.texture_size(), view.texture_size())])
                } else {
                    parts
                };
                preview.pending = Some((shown, proof));
            }
            Err(e) => {
                log::warn!("could not start projected material preview {k}: {e}");
                let again = !preview.recovering;
                preview.recovering = true;
                scene.material_preview = Some(preview);
                return S::Waiting(again);
            }
        }
        // Look immediately without a wait. If the driver already
        // completed it, this frame can consume and advance both roles.
    }
    S::Done
}

/// Prepare every admitted linked role while its own active layer and
/// common Color coverage are still current, before any channel history
/// is published. At most one additional full-size target is needed at
/// the lift; with two roles Roughness keeps its proved pixels there
/// while Metallic produces into the existing shared target. A single
/// role needs no extra texture. Neither output is resampled or copied.
fn prove_final_materials(gpu: &Gpu, scene: &mut Scene, color: &Canvas, layer: LayerId) -> Option<Option<SharedStroke>> {
    let Some(paint) = scene.material_paint else { return Some(None) };
    for (p, source) in paint.iter().zip(&scene.material_sources) {
        linked_material_source(source.as_ref(), p.source)?;
    }
    let part = scene.current;
    if scene.channel != 0 || !color.has_stroke() {
        return None;
    }
    let channels = scene.channels.get_mut(part)?;
    let owners = channels.each_ref().map(|s| s.as_ref().and_then(|s| s.canvas.as_ref()).map(|c| c.id()));
    if owners != paint.map(|p| p.owner) || channels.iter().zip(owners).any(|(s, owner)| s.is_some() != owner.is_some())
    {
        return None;
    }
    let count = owners.iter().flatten().count();
    if count == 0 {
        return Some(None);
    }
    let shared = scene.strokes[1].as_ref()?;
    let view = scene.view.as_mut()?;
    // All role owners, including a possible second one, are checked
    // before the first recording. An absent, never-made channel was
    // deliberately omitted at the start of the stroke.
    for set in channels.iter().flatten() {
        let target = set.canvas.as_ref()?;
        if set.doc.current() != layer || !target.admits_final_drawn_target(layer, shared) {
            return None;
        }
    }
    let parts = view.carried_parts_shared();
    if parts.is_empty() {
        // Empty reach yields the existing empty footprint and no step;
        // there is no material output to prove or retain.
        return Some(None);
    }
    let private = if count == 2 {
        let side = scene.texture_size;
        match gpu.checked(|| SharedStroke::new(gpu, side, side)) {
            Ok(stroke) => Some(stroke),
            Err(e) => {
                log::warn!("temporary final material target: {e}");
                return None;
            }
        }
    } else {
        None
    };
    for (k, (look, set)) in paint.iter().zip(channels.iter()).enumerate() {
        if set.is_none() {
            continue;
        }
        let source = linked_material_source(scene.material_sources.get(k).and_then(Option::as_ref), look.source)?;
        let look = menrva_gpu::MaterialLook {
            amount: look.amount,
            source,
            tile: look.tile,
            follows_camera: look.follows_camera,
        };
        let into = if k == 0 { private.as_ref().unwrap_or(shared) } else { shared };
        let mut encoder =
            gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("final 3D material") }); // i18n: literal
        if !view.carry_material_checked(
            gpu,
            &mut encoder,
            part,
            k,
            color.stroke_view(),
            &look,
            into.view(),
            &parts,
            true,
        ) {
            return None;
        }
        #[cfg(test)]
        if scene.refuse_final_material == Some(k) {
            gpu.refuse_work(true);
        }
        let proof = gpu.submit_proved(encoder);
        #[cfg(test)]
        if scene.refuse_final_material == Some(k) {
            gpu.refuse_work(false);
        }
        if let Err(e) = proof {
            log::warn!("final projected material {k} was not proved: {e}");
            return None;
        }
    }
    // Both actual submissions are now proved and the destinations are
    // independent. No history has advanced yet. Only the first role
    // needs a different binding, restored after its commit has rendered.
    if let Some(private) = private {
        let target = channels[0].as_mut()?.canvas.as_mut()?;
        if !target.adopt_final_drawn_target(gpu, layer, shared, &private) {
            return None;
        }
        Some(Some(shared.clone()))
    } else {
        Some(None)
    }
}

/// Key and unique publication of an actual proved immutable source. The
/// brush's established hash alone cannot authorize a different source
/// allocation (including a generated same-key stand-in).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MaterialSourceReceipt {
    key: u64,
    serial: u64,
}
enum MaterialImageOwner {
    Stock(u32),
    Custom(menrva_engine::brush::WeakPixels),
}
struct ModelMaterialSource {
    receipt: MaterialSourceReceipt,
    owner: MaterialImageOwner,
    view: wgpu::TextureView,
}
impl ModelMaterialSource {
    fn matches(&self, source: &menrva_engine::brush::MaterialSource, key: u64) -> bool {
        self.receipt.key == key
            && match (&self.owner, source.source.as_ref(), source.image) {
                (MaterialImageOwner::Custom(owner), Some(source), _) => {
                    owner.upgrade().is_some_and(|old| menrva_engine::brush::Pixels::same(&old, &source.pixels))
                }
                (MaterialImageOwner::Stock(old), None, Some(index)) => *old == index,
                _ => false,
            }
    }
}

/// Source-bearing roles cannot fall back to a plain or former texture.
/// The pinned receipt identifies the exact proved cache publication.
fn linked_material_source(
    slot: Option<&ModelMaterialSource>,
    expected: Option<MaterialSourceReceipt>,
) -> Option<Option<&wgpu::TextureView>> {
    match expected {
        None => Some(None),
        Some(receipt) => slot.filter(|s| s.receipt == receipt).map(|s| Some(&s.view)),
    }
}

/// What a stroke on a part's colour lays down in its roughness or metalness: the brush's amount
/// (0..1), one tile of its source every so many canvas pixels, and the source's key (none: the
/// amount all over).
#[derive(Clone, Copy, Debug, PartialEq)]
struct MaterialPaint {
    /// Only a deliberately omitted, never-made same-value role has no
    /// owner. A failed required role is not an omitted role.
    owner: Option<u64>,
    amount: f32,
    tile: f32,
    source: Option<MaterialSourceReceipt>,
    /// The source is read about the camera, as the brush's grain is, not fixed to the model.
    follows_camera: bool,
}

/// A material channel's actual history owner. Step counters are local to a canvas, so another
/// canvas with the same step number must not acquire this stroke's linked history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct JointChannelStep {
    canvas: u64,
    made: u64,
}
impl JointChannelStep {
    fn matches(self, canvas: &Canvas, made: u64) -> bool {
        self.canvas == canvas.id() && self.made == made
    }
    fn kept_by(self, canvas: &Canvas) -> bool {
        self.canvas == canvas.id() && canvas.keeps_step(self.made)
    }
}

/// A stroke that painted one part's colour, roughness and metalness: each actual owner and its
/// step (as [`Canvas::undo_step`] numbers them), if the stroke made one there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct JointStep {
    steps: [Option<JointChannelStep>; 3],
}

/// The existing limit on recorded tile and mesh-look choices. Linked painting records instead
/// follow the exact per-canvas undo/redo lifetimes.
const MOST_CHOICE_STEPS: usize = 512;

/// A tile chosen under part `part`'s current layer, or its row chosen again: the channel painted
/// and whether a tile was chosen, before and after, and the step it left in the canvas of each
/// channel it was made between (as [`Canvas::undo_step`] numbers them), for undo and redo to
/// follow.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TileStep {
    part: usize,
    from: (usize, bool),
    to: (usize, bool),
    steps: [Option<u64>; 3],
}

/// What of a model is hidden or locked, and which of its meshes strokes reach.
#[derive(Clone, Debug, Default, PartialEq)]
struct MeshLook {
    /// By submesh: hidden ones aren't drawn or painted, locked ones are drawn but take no paint.
    hidden: Vec<bool>,
    locked: Vec<bool>,
    /// By texture set, the same for all its meshes.
    sets_hidden: Vec<bool>,
    sets_locked: Vec<bool>,
    /// The meshes picked, in the texture set painted on: strokes reach only them. None picked:
    /// the whole set.
    active: Vec<usize>,
}

impl MeshLook {
    fn mesh_hidden(&self, index: usize, part: Option<usize>) -> bool {
        let set = part.and_then(|p| self.sets_hidden.get(p)).copied();
        self.hidden.get(index).copied().unwrap_or(false) || set.unwrap_or(false)
    }

    fn mesh_locked(&self, index: usize, part: Option<usize>) -> bool {
        let set = part.and_then(|p| self.sets_locked.get(p)).copied();
        self.locked.get(index).copied().unwrap_or(false) || set.unwrap_or(false)
    }

    fn mesh_painted(&self, index: usize, part: Option<usize>) -> bool {
        let meant = self.active.is_empty() || self.active.contains(&index);
        meant && !self.mesh_hidden(index, part) && !self.mesh_locked(index, part)
    }
}

/// A change to [`MeshLook`] kept in `part`'s `channel` canvas as `step`, with the look before and
/// after it, for undo and redo to follow.
#[derive(Clone, Debug, PartialEq)]
struct LookStep {
    part: usize,
    channel: usize,
    step: u64,
    before: MeshLook,
    after: MeshLook,
}

/// A placement owns a particular model, part, channel, actual native
/// canvas, newly added document-local row and exact open stroke lease.
#[derive(Clone)]
struct PictureOwner {
    source: Weak<ModelSource>,
    part: usize,
    channel: usize,
    canvas: u64,
    layer: LayerId,
    lease: Arc<()>,
}

impl PictureOwner {
    fn in_model(&self, scene: &Scene) -> bool {
        self.source.as_ptr() == Arc::as_ptr(&scene.source)
    }

    fn current(&self, st: &State) -> bool {
        let Some(scene) = st.scene.as_ref() else { return false };
        self.in_model(scene)
            && !scene.flat
            && (scene.current, scene.channel) == (self.part, self.channel)
            && st.doc.current() == self.layer
            && !st.doc.is_locked(self.layer)
            && st.doc.unseen(self.layer).is_none()
            && st.doc.layer(self.layer).is_some_and(|l| {
                l.kind == LayerKind::Paint && l.text.is_none() && l.filter.is_none() && l.plugin.is_none()
            })
            && st.doc.mask_of(self.layer).is_none()
            && st
                .canvas
                .as_ref()
                .is_some_and(|c| c.id() == self.canvas && c.owns_placed_picture(self.layer, &self.lease))
    }

    /// A mismatched placement may relinquish its own exact speculative
    /// stroke, but never delete another (even an identically numbered)
    /// row or clear another part's shared projection texture.
    fn retire_without_delete(&self, st: &mut State) {
        let Some(scene) = st.scene.as_mut() else { return };
        if !self.in_model(scene) {
            return;
        }
        if (scene.current, scene.channel) == (self.part, self.channel) {
            if let Some(canvas) = st.canvas.as_mut().filter(|c| c.id() == self.canvas)
                && canvas.cancel_placed_picture(self.layer, &self.lease)
                && let Some(gpu) = st.gpu.as_ref()
            {
                canvas.settle_drawn_cancel(gpu, &mut st.doc);
            }
            return;
        }
        let set = if self.channel == 0 {
            scene.sets.get_mut(self.part).and_then(Option::as_mut)
        } else {
            scene.channels.get_mut(self.part).and_then(|pair| pair.get_mut(self.channel - 1)).and_then(Option::as_mut)
        };
        if let Some(set) = set
            && let Some(canvas) = set.canvas.as_mut().filter(|c| c.id() == self.canvas)
            && canvas.abandon_parked_picture(self.layer, &self.lease)
            && !canvas.lays_over_frames()
            && let Some(gpu) = st.gpu.as_ref()
        {
            // No queued operations and no active stroke: remove its
            // speculative composite, without clearing a shared texture.
            canvas.render(gpu, &mut set.doc, None);
        }
    }
}

/// An exact tentative Color producer. The screen checkpoint is
/// advanced only when its own external commands are proved.
struct PendingColorCarry {
    owner: (u64, u64, usize, usize),
    at: u64,
    parts: Arc<Vec<IRect>>,
    proof: menrva_gpu::PendingProduction,
}

enum ColorCarryStatus {
    Ready { parts: Arc<Vec<IRect>>, again: bool },
    Waiting,
    Refused { retry: bool, terminal: bool },
}

/// A picture being placed on a model, shown as it lands, a stroke on its own new layer until it
/// is kept.
struct PlacedPicture {
    owner: PictureOwner,
    view: wgpu::TextureView,
    size: (u32, u32),
    place: PicturePlace,
    first: PicturePlace,
    /// The exact proved pose of the current projected pixels, not merely
    /// what a preview asked the GPU to carry.
    carried: Option<(PicturePlace, Orbit)>,
    pending: Option<((PicturePlace, Orbit), menrva_gpu::PendingProduction)>,
    /// At most one automatic retry of a failed receipt at an unchanged
    /// pose; a new gesture or explicit Keep can always try again.
    failed: Option<(PicturePlace, Orbit)>,
}

/// Where a picture lies on the window: its middle, how far it reaches from there along its own
/// sides (one negative: it is flipped), and its turn (radians, clockwise on the window).
#[derive(Clone, Copy, Debug, PartialEq)]
struct PicturePlace {
    middle: [f32; 2],
    half: [f32; 2],
    turn: f32,
}

impl PicturePlace {
    /// A `size` picture first placed on a `window`: in its middle, its long side this share of
    /// the window's shorter side.
    const FIRST_SHARE: f32 = 0.7;

    fn first(size: (u32, u32), window: (u32, u32)) -> PicturePlace {
        let long = size.0.max(size.1).max(1) as f32;
        let reach = window.0.min(window.1) as f32 * Self::FIRST_SHARE / 2.0;
        PicturePlace {
            middle: [window.0 as f32 / 2.0, window.1 as f32 / 2.0],
            half: [size.0 as f32 / long * reach, size.1 as f32 / long * reach],
            turn: 0.0,
        }
    }

    /// Tests the actual f32 box and inverse used by the interface and the
    /// projection shader, not just finite gesture inputs. A finite positive
    /// scale can leave nonzero extents whose reciprocals overflow; a huge
    /// finite extent can also give a zero inverse after doubling.
    fn representable(self, size: (u32, u32)) -> bool {
        if size.0 == 0
            || size.1 == 0
            || !self.turn.is_finite()
            || !self.middle.iter().all(|v| v.is_finite())
            || !self.half.iter().all(|v| v.is_finite() && *v != 0.0)
        {
            return false;
        }
        self.corners().iter().flatten().all(|v| v.is_finite())
            && self
                .to_picture(size)
                .iter()
                .all(|row| row.iter().all(|v| v.is_finite()) && (row[0] != 0.0 || row[1] != 0.0))
    }

    /// Its four corners on the window, clockwise from its top left.
    fn corners(&self) -> [[f32; 2]; 4] {
        let (s, c) = self.turn.sin_cos();
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(u, v)| {
            let (x, y) = (u * self.half[0], v * self.half[1]);
            [self.middle[0] + x * c - y * s, self.middle[1] + x * s + y * c]
        })
    }

    /// Where window point `p` lies across it: -1 to 1 along each of its sides.
    fn across(&self, p: [f32; 2]) -> [f32; 2] {
        let (s, c) = self.turn.sin_cos();
        let (x, y) = (p[0] - self.middle[0], p[1] - self.middle[1]);
        [(x * c + y * s) / self.half[0], (y * c - x * s) / self.half[1]]
    }

    fn holds(&self, p: [f32; 2]) -> bool {
        self.across(p).iter().all(|t| t.abs() <= 1.0)
    }

    /// A `size` picture's pixels from the window's, x then y (a·x + b·y + c).
    fn to_picture(self, size: (u32, u32)) -> [[f32; 3]; 2] {
        let (s, c) = self.turn.sin_cos();
        let row = |extent: u32, half: f32, a: f32, b: f32| {
            let k = extent as f32 / (2.0 * half);
            [a * k, b * k, extent as f32 / 2.0 - (a * self.middle[0] + b * self.middle[1]) * k]
        };
        [row(size.0, self.half[0], c, s), row(size.1, self.half[1], -s, c)]
    }
}

/// The window as last drawn for the eyedropper, and what it was drawn from.
struct SeenFrame {
    size: (u32, u32),
    orbit: Orbit,
    revision: u64,
    pixels: Vec<u8>,
}

/// The `side` square of RGBA8 `pixels` (a window `size`) centred on `at`: what lies off the window
/// clear.
fn window_round(pixels: &[u8], size: (u32, u32), at: (f32, f32), side: u32) -> Vec<u8> {
    let (w, h) = (size.0 as i64, size.1 as i64);
    let (x0, y0) = (at.0 as i64 - i64::from(side) / 2, at.1 as i64 - i64::from(side) / 2);
    let mut out = vec![0u8; side as usize * side as usize * 4];
    for (row, line) in out.chunks_exact_mut(side as usize * 4).enumerate() {
        let y = y0 + row as i64;
        if !(0..h).contains(&y) {
            continue;
        }
        for (col, px) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = x0 + col as i64;
            if !(0..w).contains(&x) {
                continue;
            }
            let at = ((y * w + x) * 4) as usize;
            if let Some(from) = pixels.get(at..at + 4) {
                px.copy_from_slice(from);
            }
        }
    }
    out
}

/// How long a model takes to go round in the gallery's Preview.
const MODEL_PREVIEW_FRAMES: u32 = 72;
const MODEL_PREVIEW_FPS: u32 = 18;

/// What undo and redo call a channel's content replaced.
const MAP_REPLACED: &str = crate::message!("replace material map content");

/// `image` (premultiplied RGBA8) stretched over a `side` square, read between its pixels. None if
/// it holds nothing.
fn stretched(image: &crate::layers::ThumbnailImage, side: u32) -> Option<Vec<u8>> {
    let (w, h) = (image.width as usize, image.height as usize);
    if w == 0 || h == 0 || image.rgba.len() != w * h * 4 {
        return None;
    }
    let at = |x: usize, y: usize, c: usize| f32::from(image.rgba.get((y * w + x) * 4 + c).copied().unwrap_or(0));
    let mut out = Vec::with_capacity(side as usize * side as usize * 4);
    for y in 0..side {
        let fy = ((y as f32 + 0.5) * h as f32 / side as f32 - 0.5).clamp(0.0, (h - 1) as f32);
        let (y0, ty) = (fy as usize, fy.fract());
        let y1 = (y0 + 1).min(h - 1);
        for x in 0..side {
            let fx = ((x as f32 + 0.5) * w as f32 / side as f32 - 0.5).clamp(0.0, (w - 1) as f32);
            let (x0, tx) = (fx as usize, fx.fract());
            let x1 = (x0 + 1).min(w - 1);
            for c in 0..4 {
                let top = at(x0, y0, c) * (1.0 - tx) + at(x1, y0, c) * tx;
                let low = at(x0, y1, c) * (1.0 - tx) + at(x1, y1, c) * tx;
                out.push((top * (1.0 - ty) + low * ty).round() as u8);
            }
        }
    }
    Some(out)
}

/// How far past the meshes picked fills and adjustments reach, texels: as far as strokes do.
const REACH_GROWN: usize = 2;

/// What undo and redo call a mesh or texture set hidden, shown, locked or unlocked, or meshes
/// picked.
const MESHES_SELECTED: &str = crate::message!("select meshes");

/// The discrete raw texel at file coordinates `uv`, for a fill/selection seed
/// or a colour read, not the filtered/lit viewport sample. Flip the vertical
/// coordinate before wrapping, as project.wgsl and mesh_selection.wgsl do:
/// integer v repeats at the first row, just as integer u does at the first column.
fn texel_of(uv: [f32; 2], side: u32) -> (u32, u32) {
    let wrap = |t: f32| t - t.floor();
    let along = |t: f32| ((t * side as f32) as u32).min(side.saturating_sub(1));
    (along(wrap(uv[0])), along(wrap(1.0 - uv[1])))
}

/// What undo and redo call a tile chosen, and the layer's row chosen again.
const TILE_CHOSEN: &str = crate::message!("select material layer");
const ROW_CHOSEN: &str = crate::message!("deselect material layer");

/// The step undone (true) or redone by work on `canvas`, from its next undo and redo steps
/// `before` it.
pub(crate) fn stepped(before: (Option<u64>, Option<u64>), canvas: &Canvas) -> Option<(u64, bool)> {
    match (before, (canvas.undo_step(), canvas.redo_step())) {
        ((Some(s), _), (u, Some(r))) if r == s && u != Some(s) => Some((s, true)),
        ((_, Some(s)), (Some(u), r)) if u == s && r != Some(s) => Some((s, false)),
        _ => None,
    }
}

impl Scene {
    /// `mesh` with a texture set `texture_size` square for each of its parts, set `current` the
    /// session's own; the others are `waiting` where given, else new.
    fn new(
        mesh: Mesh,
        source: ModelSource,
        texture_size: u32,
        current: usize,
        mut waiting: Vec<Option<TextureSet>>,
    ) -> Scene {
        let current = current.min(mesh.parts.len().saturating_sub(1));
        let surface_revisions = Arc::new(vec![0; mesh.parts.len()]);
        let mesh_parts = mesh.parts.len();
        let composites_shown = Arc::new(vec![[None; 3]; mesh_parts]);
        let sets = (0..mesh.parts.len())
            .map(|i| {
                (i != current).then(|| {
                    waiting.get_mut(i).and_then(Option::take).unwrap_or_else(|| TextureSet::empty(texture_size))
                })
            })
            .collect();
        Scene {
            mesh,
            source: Arc::new(source),
            view: None,
            orbit: None,
            sets,
            current,
            texture_size,
            screen: None,
            bounds: IRect::EMPTY,
            carried_at: None,
            pending_color: None,
            color_recovering: false,
            #[cfg(test)]
            refuse_color_projection: false,
            #[cfg(test)]
            former_unproved_material_final: false,
            #[cfg(test)]
            refuse_final_material: None,
            #[cfg(test)]
            former_unproved_color_carry: false,
            composites_shown,
            pending_albedo: None,
            albedo_uncertain: vec![false; mesh_parts],
            albedo_failures: 0,
            #[cfg(test)]
            refuse_albedo_frame: false,
            #[cfg(test)]
            defer_albedo_poll: false,
            #[cfg(test)]
            albedo_frame_work: (0, 0, 0),
            paint_through: false,
            flat: false,
            environment: None,
            environment_retry: false,
            #[cfg(test)]
            refuse_environment_prefilter: false,
            #[cfg(test)]
            environment_prefilter_work: 0,
            environment_name: None,
            exposure: 1.0,
            environment_shown: true,
            lit: false,
            lights: Light::DEFAULTS.iter().map(ModelLight::from_gpu).collect(),
            light_list_revision: Some(0),
            #[cfg(test)]
            former_point_light_frame_list: false,
            #[cfg(test)]
            point_light_work: (0, 0, 0),
            light_turn: None,
            light_turn_kept: None,
            studio_open: false,
            studio_light_visit: None,
            studio: None,
            flat_for_tool: false,
            placing: None,
            warnings: Vec::new(),
            reach: None,
            held_selection: None,
            reference_orbit: None,
            seen: None,
            look: MeshLook::default(),
            #[cfg(test)]
            former_mesh_flag_vectors: false,
            #[cfg(test)]
            mesh_flag_work: (0, 0, 0),
            look_steps: Vec::new(),
            channels: Vec::new(),
            channel: 0,
            tile_chosen: false,
            tile_steps: Vec::new(),
            picked: Vec::new(),
            surface_maps: Vec::new(),
            surface_revisions,
            surface_shown: false,
            surface_uploaded: Vec::new(),
            #[cfg(test)]
            surface_upload_work: (0, 0),
            laying: None,
            #[cfg(test)]
            refuse_seen_baseline: false,
            #[cfg(test)]
            former_deferred_drawn_cancel: false,
            #[cfg(test)]
            refuse_projected_grain: false,
            #[cfg(test)]
            refuse_picture_projection: false,
            #[cfg(test)]
            force_stale_picture_part: false,
            stroking: false,
            ending: false,
            material_paint: None,
            #[cfg(test)]
            refuse_material_begin: None,
            #[cfg(test)]
            refuse_material_fill: None,
            material_preview: None,
            #[cfg(test)]
            former_unproved_material_preview: false,
            #[cfg(test)]
            refuse_preview_material: None,
            #[cfg(test)]
            defer_preview_material_poll: false,
            material_sources: [None, None],
            material_source_serial: 0,
            #[cfg(test)]
            refuse_material_source: None,
            joint_steps: HashMap::new(),
            grain_source: None,
            strokes: [None, None],
        }
    }

    /// Publish only the exact changed chains whose own commands ran.
    /// On refusal these textures may be partly updated: force a full
    /// reconstruction of just those parts on a later scene frame.
    fn finish_albedo_frame(&mut self, updates: Vec<AlbedoUpdate>, result: Result<(), menrva_gpu::GpuError>) {
        let proved = result.is_ok();
        self.albedo_failures = if proved { 0 } else { self.albedo_failures.saturating_add(1) };
        if let Err(e) = result {
            log::warn!("model albedo levels were not proved: {e}");
        }
        for AlbedoUpdate { part, binding, .. } in updates {
            let Some(row) = Arc::make_mut(&mut self.composites_shown).get_mut(part) else { continue };
            let Some(uncertain) = self.albedo_uncertain.get_mut(part) else {
                row[0] = None;
                continue;
            };
            row[0] = proved.then_some(binding);
            *uncertain = !proved;
        }
    }

    /// An interactive frame can ask without waiting for the unfinished
    /// producer. An explicit picture already reads GPU pixels and may
    /// finish this exact receipt, but not substitute a later submission.
    fn resolve_albedo_frame(&mut self, gpu: &Gpu, wait: bool) {
        #[cfg(test)]
        if !wait && self.defer_albedo_poll {
            return;
        }
        let Some(PendingAlbedoFrame { updates, proof }) = self.pending_albedo.take() else { return };
        let result =
            if wait { proof.finish(gpu).map(|()| menrva_gpu::ProductionPoll::Proven) } else { proof.poll(gpu) };
        match result {
            Ok(menrva_gpu::ProductionPoll::Proven) => self.finish_albedo_frame(updates, Ok(())),
            Ok(menrva_gpu::ProductionPoll::Pending(proof)) => {
                self.pending_albedo = Some(PendingAlbedoFrame { updates, proof });
            }
            Err(e) => self.finish_albedo_frame(updates, Err(e)),
        }
    }

    fn albedo_part_proved(&self, part: usize) -> bool {
        self.albedo_uncertain.get(part) == Some(&false)
    }

    fn albedo_proved(&self) -> bool {
        self.albedo_uncertain.iter().all(|uncertain| !uncertain)
    }

    /// No extra marker or submission for an unchanged chain. The ordinary
    /// visible frame itself carries the proof behind its mip draws.
    fn submit_albedo_frame(
        &mut self,
        gpu: &Gpu,
        encoder: wgpu::CommandEncoder,
        updates: Vec<AlbedoUpdate>,
        wait: bool,
    ) {
        if updates.is_empty() {
            gpu.queue.submit([encoder.finish()]);
            return;
        }
        self.seen = None;
        #[cfg(test)]
        {
            self.albedo_frame_work.0 += 1;
            if self.refuse_albedo_frame {
                gpu.refuse_work(true);
            }
        }
        if wait {
            let result = gpu.submit_proved(encoder);
            self.finish_albedo_frame(updates, result);
        } else {
            match gpu.submit_pending_proof(encoder) {
                Ok(proof) => self.pending_albedo = Some(PendingAlbedoFrame { updates, proof }),
                Err(e) => self.finish_albedo_frame(updates, Err(e)),
            }
        }
        #[cfg(test)]
        if self.refuse_albedo_frame {
            gpu.refuse_work(false);
        }
    }

    /// Try the explicitly authored environment on its original frame.
    /// The current view and its previous lighting are untouched on
    /// refusal; keep the exact requested panorama to retry. Neither an
    /// authored name nor its CPU irradiance certifies the GPU cube.
    fn prepare_environment(&mut self, gpu: &Gpu) -> bool {
        let (Some(view), Some(panorama)) = (self.view.as_mut(), self.environment.as_ref()) else { return false };
        #[cfg(test)]
        {
            self.environment_prefilter_work += 1;
            if self.refuse_environment_prefilter {
                gpu.refuse_work(true);
            }
        }
        let result = view.set_environment_proved(gpu, panorama);
        #[cfg(test)]
        if self.refuse_environment_prefilter {
            gpu.refuse_work(false);
        }
        match result {
            Ok(()) => {
                self.environment = None;
                self.environment_retry = false;
                self.lit = true;
                self.seen = None;
                false
            }
            Err(e) => {
                log::warn!("selected model environment was not proved: {e}");
                let retry = !self.environment_retry;
                self.environment_retry = true;
                retry
            }
        }
    }

    /// The stroke texture the canvases of the texture sets' colours (`material` false), or of
    /// their roughness and metalness (true), draw in by turns.
    fn stroke(&mut self, gpu: &Gpu, material: bool) -> SharedStroke {
        let side = self.texture_size;
        let [colour, materials] = &mut self.strokes;
        let slot = if material { materials } else { colour };
        slot.get_or_insert_with(|| SharedStroke::new(gpu, side, side)).clone()
    }

    /// Names of the texture sets: their materials', else numbered.
    pub(crate) fn set_names(&self) -> Vec<String> {
        let parts = self.mesh.parts.iter().enumerate();
        parts
            .map(|(i, p)| if p.material.is_empty() { format!("Texture Set {}", i + 1) } else { p.material.clone() })
            .collect()
    }

    /// A picture of the model through `orbit`, `side` square, on the surround, with its environment
    /// behind it if one shows. None until it has been drawn.
    fn picture_through(&mut self, gpu: &Gpu, orbit: Orbit, side: u32) -> Option<crate::layers::ThumbnailImage> {
        let s = crate::SURROUND;
        let clear = [f64::from(s[0]), f64::from(s[1]), f64::from(s[2]), 1.0];
        self.resolve_albedo_frame(gpu, true);
        if !self.albedo_proved() || self.environment.is_some() {
            return None;
        }
        let environment = self.lit && self.environment_shown;
        let rgba = self.view.as_mut()?.picture_from(gpu, orbit, side, side, clear, environment);
        match rgba {
            Ok(rgba) => Some(crate::layers::ThumbnailImage { width: side, height: side, rgba }),
            Err(e) => {
                log::warn!("a picture of the model: {e}");
                None
            }
        }
    }

    /// Reads the waiting texture sets' layer files into memory, as they are (see
    /// [`CanvasSession::hold_opened_files`]).
    pub(crate) fn hold_opened_files(&mut self) {
        for set in self.sets.iter_mut().chain(self.channels.iter_mut().flatten()).flatten() {
            crate::project::hold_files(&mut set.pending);
            set.files.clear();
        }
    }

    /// How the model is seen now.
    fn orbit(&self) -> Option<Orbit> {
        self.view.as_ref().map(|v| v.orbit).or(self.orbit)
    }

    /// Submesh `index`'s texture set.
    fn set_of(&self, index: usize) -> Option<usize> {
        self.mesh.submeshes.get(index).map(|m| m.part)
    }

    /// Whether submesh `index` is hidden, itself or with its texture set.
    fn mesh_hidden(&self, index: usize) -> bool {
        self.look.mesh_hidden(index, self.set_of(index))
    }

    /// Whether submesh `index` is locked, itself or with its texture set.
    fn mesh_locked(&self, index: usize) -> bool {
        self.look.mesh_locked(index, self.set_of(index))
    }

    /// The meshes a stroke is meant for: those picked, else the texture set's.
    fn meant_meshes(&self) -> Vec<usize> {
        if !self.look.active.is_empty() {
            return self.look.active.clone();
        }
        (0..self.mesh.submeshes.len()).filter(|&i| self.set_of(i) == Some(self.current)).collect()
    }

    /// Whether submesh `index` takes strokes now.
    fn mesh_painted(&self, index: usize) -> bool {
        self.look.mesh_painted(index, self.set_of(index))
    }

    /// Draws `layer` of the current part as the camera sees it (a window `size`) onto the screen's
    /// canvas, and gives that picture back. None before the model has been drawn.
    fn see_layer(&mut self, gpu: &Gpu, layer: &wgpu::TextureView, size: (u32, u32)) -> Option<wgpu::TextureView> {
        self.tell_view_what_takes_paint();
        let part = self.current;
        let (doc, screen) = self.screen.as_mut()?;
        let view = self.view.as_mut()?;
        screen.render(gpu, doc, None);
        let seen = gpu.texture(&wgpu::TextureDescriptor {
            label: Some("layer as seen"),
            size: wgpu::Extent3d { width: size.0.max(1), height: size.1.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target = seen.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder =
            gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("layer as seen") });
        view.draw_seen(gpu, &mut encoder, part, layer, &target, size.0, size.1);
        // The screen's old scratch pixels must never be accepted as the
        // new stroke's baseline. Prove the producer and its copy together,
        // before returning the picture the projected laid stroke compares.
        #[cfg(test)]
        if self.refuse_seen_baseline {
            gpu.refuse_work(true);
        }
        let copied = screen.copy_rendered_to_layer(gpu, doc.current(), &seen, encoder);
        #[cfg(test)]
        if self.refuse_seen_baseline {
            gpu.refuse_work(false);
        }
        copied.then_some(target)
    }

    /// Gives the view the meshes that show.
    fn tell_view_what_shows(&mut self) {
        #[cfg(test)]
        if self.former_mesh_flag_vectors {
            let hidden: Vec<bool> = (0..self.mesh.submeshes.len()).map(|i| self.mesh_hidden(i)).collect();
            self.mesh_flag_work.0 += hidden.len();
            self.mesh_flag_work.1 += hidden.len();
            self.mesh_flag_work.2 += usize::from(hidden.capacity() > 0);
            if let Some(view) = self.view.as_mut() {
                for (i, hide) in hidden.into_iter().enumerate() {
                    view.set_hidden(i, hide);
                }
            }
            return;
        }
        // The look and immutable submesh runs are independent of the
        // retained GPU view. Publish the same ordered flags without a
        // temporary vector (and do no predicate work before a view exists).
        let Some(view) = self.view.as_mut() else { return };
        for (i, mesh) in self.mesh.submeshes.iter().enumerate() {
            view.set_hidden(i, self.look.mesh_hidden(i, Some(mesh.part)));
        }
        #[cfg(test)]
        {
            self.mesh_flag_work.0 += self.mesh.submeshes.len();
        }
    }

    /// Gives the retained view the currently authored normal and occlusion maps
    /// before a frame or an independent picture of it. An already-current view
    /// needs no map allocation or upload. A missing view must leave the work pending.
    fn tell_view_surface_maps(&mut self, gpu: &Gpu) {
        let side = self.texture_size;
        self.tell_view_surface_maps_with_health(gpu, || {
            !gpu.is_lost() && gpu.errors() == 0 && side <= gpu.max_texture_size()
        });
    }

    fn tell_view_surface_maps_with_health(&mut self, gpu: &Gpu, mut healthy: impl FnMut() -> bool) {
        if self.surface_shown {
            return;
        }
        let Some(view) = self.view.as_mut() else { return };
        let side = self.texture_size;
        // The existing GPU setter has no per-map success result. A known
        // device error/loss or unsupported dimension admits no upload or
        // receipt. Keep the work pending for the next healthy view.
        if !healthy() {
            self.surface_uploaded.clear();
            return;
        }
        let known_parts = self.surface_uploaded.len();
        self.surface_uploaded.resize_with(self.surface_maps.len(), || [None, None]);
        for (part, (maps, uploaded)) in self.surface_maps.iter().zip(&mut self.surface_uploaded).enumerate() {
            for ((map, last), kind) in
                maps.iter().zip(uploaded).zip([menrva_gpu::SurfaceMap::Normal, menrva_gpu::SurfaceMap::Occlusion])
            {
                let same = match (map, last.as_ref()) {
                    (None, None) => true,
                    (Some(map), Some(last)) => std::ptr::eq(Arc::as_ptr(map), last.as_ptr()),
                    _ => false,
                };
                // On a newly constructed view, keep the original first
                // binding of every slot, including absent maps. Later edits
                // must upload only the immutable source that actually changed.
                if part < known_parts && same {
                    continue;
                }
                view.set_surface_map(gpu, part, kind, map.as_deref().map(|m| (side, m.as_slice())));
                *last = map.as_ref().map(Arc::downgrade);
                #[cfg(test)]
                {
                    self.surface_upload_work.0 += 1;
                    self.surface_upload_work.1 += usize::from(map.is_some());
                }
            }
        }
        // A later known error invalidates every tentative weak receipt.
        // Crucially, it must not consume the pending flag, even when the
        // raw source remains unchanged before the next healthy attempt.
        self.surface_shown = healthy();
        if !self.surface_shown {
            self.surface_uploaded.clear();
        }
    }

    /// Gives the view the meshes strokes reach.
    fn tell_view_what_takes_paint(&mut self) {
        #[cfg(test)]
        if self.former_mesh_flag_vectors {
            let painted: Vec<bool> = (0..self.mesh.submeshes.len()).map(|i| self.mesh_painted(i)).collect();
            self.mesh_flag_work.0 += painted.len();
            self.mesh_flag_work.1 += painted.len();
            self.mesh_flag_work.2 += usize::from(painted.capacity() > 0);
            if let Some(view) = self.view.as_mut() {
                for (i, takes) in painted.into_iter().enumerate() {
                    view.set_painted(i, takes);
                }
            }
            return;
        }
        let Some(view) = self.view.as_mut() else { return };
        for (i, mesh) in self.mesh.submeshes.iter().enumerate() {
            view.set_painted(i, self.look.mesh_painted(i, Some(mesh.part)));
        }
        #[cfg(test)]
        {
            self.mesh_flag_work.0 += self.mesh.submeshes.len();
        }
    }

    /// Where fills and adjustments stay on the current texture set while some of its meshes are
    /// picked, or locked or hidden; none while they reach all of it.
    fn reach(&mut self) -> Option<menrva_engine::selection::Mask> {
        let all: Vec<usize> =
            (0..self.mesh.submeshes.len()).filter(|&i| self.set_of(i) == Some(self.current)).collect();
        let mut picked: Vec<usize> = all.iter().copied().filter(|&i| self.mesh_painted(i)).collect();
        picked.sort_unstable();
        if picked.is_empty() || picked.len() >= all.len() {
            return None;
        }
        if self.reach.as_ref().is_none_or(|(made, _)| *made != picked) {
            let side = self.texture_size;
            let data = self.mesh.submesh_coverage(&picked, side as usize, REACH_GROWN);
            self.reach = Some((picked, menrva_engine::selection::Mask { width: side, height: side, data }));
        }
        self.reach.as_ref().map(|(_, m)| m.clone())
    }

    /// Why strokes can't land: every mesh they're meant for is hidden, or hidden or locked.
    fn why_blocked(&self) -> Option<crate::layers::Blocked> {
        let meant = self.meant_meshes();
        if self.flat || meant.is_empty() {
            return None;
        }
        if meant.iter().all(|&i| self.mesh_hidden(i)) {
            return Some(crate::layers::Blocked::MeshHidden);
        }
        meant.iter().all(|&i| self.mesh_hidden(i) || self.mesh_locked(i)).then_some(crate::layers::Blocked::MeshLocked)
    }

    /// The surface under window point (`x`, `y`) of a `width` × `height` window, among what shows.
    fn surface_at(&self, x: f32, y: f32, (width, height): (u32, u32)) -> Option<SurfaceHit> {
        let (from, along) = self.orbit()?.sight(x, y, width, height);
        self.mesh.first_surface(from, along, |i| self.mesh_hidden(i))
    }
}

/// A retained normal-map source could not be analyzed as the selected map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelNormalMapStudyError {
    NoModel,
    NoMap,
    InvalidMap(menrva_engine::mesh::normal_diagnostic::Error),
    Changed,
}

/// A finite read-only report and the exact immutable map owner it describes.
/// The weak receipt does not hold a replaced map's potentially large bytes.
#[derive(Debug)]
pub struct ModelNormalMapStudy {
    pub texture_set: u32,
    pub report: menrva_engine::mesh::normal_diagnostic::Report,
    owner: Weak<Vec<u8>>,
}

impl CanvasSession {
    /// Analyze only the selected texture set's actual retained normal map.
    /// Clone the immutable byte owner under the session lock, then release
    /// that lock for the bounded scan. No render, readback, resampling,
    /// profile conversion or artwork change.
    pub fn model_normal_map_study(&self) -> Result<ModelNormalMapStudy, ModelNormalMapStudyError> {
        use ModelNormalMapStudyError as Error;
        let (texture_set, side, raw) = {
            let st = self.shared.lock();
            let scene = st.scene.as_ref().ok_or(Error::NoModel)?;
            let raw =
                scene.surface_maps.get(scene.current).and_then(|pair| pair[0].as_ref()).ok_or(Error::NoMap)?.clone();
            (scene.current as u32, scene.texture_size, raw)
        };
        let report = menrva_engine::mesh::normal_diagnostic::analyze(side, &raw).map_err(Error::InvalidMap)?;
        let result = ModelNormalMapStudy { texture_set, report, owner: Arc::downgrade(&raw) };
        if !self.model_normal_map_study_is_current(&result) {
            return Err(Error::Changed);
        }
        Ok(result)
    }

    /// A cheap identity check for a previously computed report. The full
    /// source digest belongs to that report; no rehash or scanning in paint.
    pub fn model_normal_map_study_is_current(&self, study: &ModelNormalMapStudy) -> bool {
        let st = self.shared.lock();
        let Some(scene) = st.scene.as_ref() else { return false };
        if scene.current as u32 != study.texture_set || scene.texture_size != study.report.side {
            return false;
        }
        scene
            .surface_maps
            .get(scene.current)
            .and_then(|pair| pair[0].as_ref())
            .is_some_and(|raw| study.owner.ptr_eq(&Arc::downgrade(raw)))
    }
}

/// The row camera of one desktop Layers panel opening. Its weak source receipt
/// cannot hold an old model's file bytes alive or be mistaken for a newly opened model.
pub struct ModelSubmeshThumbnailPose {
    owner: Weak<ModelSource>,
    orbit: Orbit,
    surface_revisions: Arc<Vec<u64>>,
    composites_shown: Arc<Vec<ModelCompositeBindings>>,
}

impl ModelSubmeshThumbnailPose {
    /// The current model-info snapshot's exact raw Normal/AO revision for a part,
    /// independently of the retained opening camera.
    pub fn surface_revision(&self, part: u32) -> Option<u64> {
        self.surface_revisions.get(part as usize).copied()
    }

    /// Exact raw and already rendered material ownership of one part, for
    /// this panel snapshot, independently of its retained opening camera.
    pub fn appearance_version(&self, part: u32) -> Option<ModelSubmeshThumbnailVersion> {
        Some(ModelSubmeshThumbnailVersion::of(self.surface_revision(part)?, self.composites_shown.get(part as usize)?))
    }
}

impl CanvasSession {
    /// Retain the first available actual camera for this opening, including a saved
    /// camera while its view is being made. Return the actual model info together
    /// with whether the retained owner changed.
    /// This does not draw, read pixels or freeze the model's paint and lights.
    pub fn desktop_model_info_with_submesh_pose(
        &self,
        kept: &mut Option<ModelSubmeshThumbnailPose>,
    ) -> (Option<ModelInfo>, bool) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if let (Some(gpu), Some(scene)) = (st.gpu.as_ref(), st.scene.as_mut()) {
            scene.resolve_albedo_frame(gpu, false);
        }
        let Some(scene) = st.scene.as_deref() else { return (None, kept.take().is_some()) };
        // The same model snapshot already needed for the panel supplies owner
        // and pose under one lock, not an additional per-frame session read.
        let model = Some(ModelInfo::of(scene));
        if let Some(pose) = kept.as_mut().filter(|pose| pose.owner.as_ptr() == Arc::as_ptr(&scene.source)) {
            // Keep the opening camera and current raw revisions. The immutable
            // per-part receipt is shared: no scan, copy or clone on unchanged frames.
            if !Arc::ptr_eq(&pose.surface_revisions, &scene.surface_revisions) {
                pose.surface_revisions = scene.surface_revisions.clone();
            }
            // During a pen/placement the existing rows keep their last exact
            // rendered snapshot. Subsequent scene frames can update their own
            // receipt without copying it every pen frame or reading thumbnails.
            if st.model_thumbnail_idle() && !Arc::ptr_eq(&pose.composites_shown, &scene.composites_shown) {
                pose.composites_shown = scene.composites_shown.clone();
            }
            return (model, false);
        }
        let replaced = kept.is_some();
        *kept = scene.orbit().map(|orbit| ModelSubmeshThumbnailPose {
            owner: Arc::downgrade(&scene.source),
            orbit,
            surface_revisions: scene.surface_revisions.clone(),
            composites_shown: scene.composites_shown.clone(),
        });
        (model, replaced || kept.is_some())
    }

    /// A desktop row from the retained pose and exact material source receipt.
    /// Refuse a changed or still-unpublished composite instead of calling stale
    /// or newer pixels the admitted version. Lighting remains live at capture.
    pub fn desktop_submesh_thumbnail(
        &self,
        index: u32,
        side: u32,
        pose: &ModelSubmeshThumbnailPose,
    ) -> Option<crate::layers::ThumbnailImage> {
        self.submesh_thumbnail_at_pose(index, side, Some(pose))
    }

    fn submesh_thumbnail_at_pose(
        &self,
        index: u32,
        side: u32,
        pose: Option<&ModelSubmeshThumbnailPose>,
    ) -> Option<crate::layers::ThumbnailImage> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let side = side.clamp(8, 1024);
        if st.scene.as_ref().is_some_and(|scene| scene.environment.is_some()) {
            return None;
        }
        if let (Some(gpu), Some(scene)) = (st.gpu.as_ref(), st.scene.as_mut())
            && let Some(part) = scene.set_of(index as usize)
            && !scene.albedo_part_proved(part)
        {
            scene.resolve_albedo_frame(gpu, true);
            if !scene.albedo_part_proved(part) {
                return None;
            }
        }
        if let Some(pose) = pose {
            let scene = st.scene.as_deref()?;
            if pose.owner.as_ptr() != Arc::as_ptr(&scene.source) || !st.model_thumbnail_idle() {
                return None;
            }
            if let Some(part) = scene.set_of(index as usize) {
                let actual = ModelSubmeshThumbnailVersion::of(
                    *scene.surface_revisions.get(part)?,
                    scene.composites_shown.get(part)?,
                );
                if pose.appearance_version(part as u32) != Some(actual) || !st.model_bound_composites_current(part) {
                    return None;
                }
            }
        }
        let (Some(gpu), Some(scene)) = (st.gpu.as_ref(), st.scene.as_mut()) else { return None };
        if pose.is_some() && (gpu.is_lost() || gpu.errors() != 0) {
            return None;
        }
        // An invalid index returns an empty picture, which needs no surface-map work.
        if let Some(part) = scene.set_of(index as usize) {
            scene.tell_view_surface_maps(gpu);
            // The existing upload path keeps a weak exact source receipt, but
            // clears it on a known GPU fault. Do not publish a current desktop
            // row for an unadmitted raw map.
            if pose.is_some()
                && let Some(maps) = scene.surface_maps.get(part)
            {
                let uploaded = scene.surface_uploaded.get(part);
                for (k, map) in maps.iter().enumerate() {
                    match (map, uploaded.and_then(|pair| pair.get(k)).and_then(Option::as_ref)) {
                        (None, None) => {}
                        (Some(raw), Some(receipt)) if Arc::as_ptr(raw) == receipt.as_ptr() => {}
                        _ => return None,
                    }
                }
            }
        }
        let view = scene.view.as_mut()?;
        let picture = match pose {
            Some(pose) => view.submesh_picture_from(gpu, index as usize, side, pose.orbit),
            None => view.submesh_picture(gpu, index as usize, side),
        };
        match picture {
            Ok(_) if pose.is_some() && (gpu.is_lost() || gpu.errors() != 0) => None,
            Ok(rgba) => Some(crate::layers::ThumbnailImage { width: side, height: side, rgba }),
            Err(e) => {
                log::warn!("submesh picture: {e}");
                None
            }
        }
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Opens a model to paint on: `file` the model file named `file_name` (OBJ, USDZ or USDC, by
    /// its extension), with the `files` picked along with it (an OBJ's material file and the
    /// images it maps). A zip (`.zip`) brings the model and those files in one: as a folder
    /// holding them, its model the one nearest its top. Each texture set is `texture_size` pixels
    /// square (0: the default).
    #[uniffi::constructor]
    pub fn open_model(
        file: Vec<u8>,
        file_name: String,
        files: Vec<ModelFile>,
        name: String,
        texture_size: u32,
    ) -> Result<Arc<CanvasSession>, MobileError> {
        let (file, file_name, files) = if extension_of(&file_name) == "zip" {
            let zipped = unzip_model(&file)
                .ok_or_else(|| file_error(crate::message!("opening the model"), crate::tr("no model in the zip")))?;
            let mut all = zipped.files;
            all.extend(files);
            (zipped.model, zipped.name, all)
        } else {
            (file, file_name, files)
        };
        let extension = extension_of(&file_name);
        let (mtl, picked) = companions(&file, &extension, files);
        let mesh = read_model(&file, &extension, mtl.as_deref())
            .map_err(|e| file_error(crate::message!("opening the model"), mesh_error_text(&e)))?;
        let side = if texture_size == 0 { DEFAULT_TEXTURE_SIZE } else { texture_size.clamp(64, MOST_TEXTURE_SIZE) };
        let warnings = warnings_of(&mesh);
        let mut scene = Scene::new(mesh, ModelSource { bytes: file, extension, mtl }, side, 0, Vec::new());
        scene.picked = picked;
        scene.warnings = warnings;
        // each texture set's Base Layer the material's colour, where the model brings no image
        let brings = scene.brings_colour();
        let colour =
            |part: usize| (!brings.get(part).copied().unwrap_or(false)).then(|| opaque(scene.mesh.surface(part).0));
        let own = colour(0).map(|rgba| vec![(base_layer(), solid(side, rgba))]).unwrap_or_default();
        for part in 1..scene.sets.len() {
            let fill = colour(part).map(|rgba| (base_layer(), rgba));
            if let Some(set) = scene.sets.get_mut(part).and_then(Option::as_mut) {
                set.fill = fill;
            }
        }
        let generated = name.trim().is_empty();
        let name = if generated { crate::tr(crate::DEFAULT_NAME).to_owned() } else { name };
        let session = CanvasSession::with_document_title(empty_texture(side), name, generated, own);
        session.shared.lock().scene = Some(Box::new(scene));
        Ok(session)
    }

    /// The model painted on, if this is one.
    pub fn model_info(&self) -> Option<ModelInfo> {
        self.shared.lock().scene.as_deref().map(ModelInfo::of)
    }

    /// Each texture set's layers, in order, whichever is painted on; none unless a model is open.
    pub fn texture_set_stats(&self) -> Vec<TextureSetStats> {
        let st = self.shared.lock();
        let Some(scene) = st.scene.as_ref() else { return Vec::new() };
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        let row = |(name, doc): (String, &Document)| TextureSetStats {
            name,
            used: count(doc.pixel_layer_ids().count()),
            maximum: count(doc.layer_cap()),
        };
        scene.set_names().into_iter().zip(st.colour_docs()).map(row).collect()
    }

    /// Reviews the actual shown layer of a texture set shared by multiple
    /// meshes. The receipt retains only the native session identity and
    /// exact document revision, part, channel and document-local layer ID.
    pub fn capture_shared_model_layer_delete(
        &self,
        part: u32,
        channel: u32,
        id: u64,
        shown_name: String,
    ) -> Option<Arc<SharedModelLayerDeleteReview>> {
        let st = self.shared.lock();
        let layer = LayerId(id);
        if st.doc.layer(layer)?.name != shown_name {
            return None;
        }
        let review = SharedModelLayerDeleteReview {
            owner: Arc::downgrade(&self.shared),
            part: part as usize,
            channel: channel as usize,
            revision: st.revision,
            layer,
            used: std::sync::atomic::AtomicBool::new(false),
        };
        review.current(&st).then(|| Arc::new(review))
    }

    /// Deletes only the exact admitted shared model layer. No stale or
    /// foreign receipt can settle another document's pending input before
    /// the existing layer mutation's native state admission.
    pub fn delete_shared_model_layer_reviewed(&self, review: Arc<SharedModelLayerDeleteReview>) -> bool {
        if review.owner.as_ptr() != Arc::as_ptr(&self.shared)
            || review.used.swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            return false;
        }
        let needed = |st: &State| review.current(st);
        self.change_noted_if_state(crate::message!("delete layer"), None, Some(&needed), |d| {
            *d = crate::layers::delete_row_trial(d, review.layer)?;
            Some(())
        })
        .is_some()
    }

    /// The texture set painted on (the layers show its layers).
    pub fn texture_set(&self) -> u32 {
        self.shared.lock().scene.as_ref().map_or(0, |s| u32::try_from(s.current).unwrap_or(0))
    }

    /// Paints on texture set `index` from now on.
    pub fn choose_texture_set(&self, index: u32) {
        let mut st = self.shared.lock();
        st.choose_texture_set(index as usize);
        self.shared.frame(&mut st);
    }

    /// Starts placing `image` (RGBA8, `straight` or premultiplied) on the shown model, on a new layer: it shows as it
    /// lands, taken from the camera, until [`CanvasSession::model_picture_end`]. False if it can't
    /// be (no model shown, no room for a layer, nothing to place).
    pub fn model_picture_begin(&self, image: crate::layers::ThumbnailImage, straight: bool) -> bool {
        let (w, h) = (image.width, image.height);
        if w == 0
            || h == 0
            || usize::try_from(u64::from(w) * u64::from(h)).ok().and_then(|n| n.checked_mul(4))
                != Some(image.rgba.len())
        {
            return false;
        }
        let image = if straight { crate::clipboard::premultiplied(image) } else { image };
        let needed = |st: &State| {
            st.scene_shown()
                && !st.placing_model_picture()
                && st.doc.has_room(1)
                && st.canvas.is_some()
                && st
                    .gpu
                    .as_ref()
                    .is_some_and(|gpu| !gpu.is_lost() && w <= gpu.max_texture_size() && h <= gpu.max_texture_size())
                && PicturePlace::first((w, h), st.window_size).representable((w, h))
        };
        if !needed(&self.shared.lock()) {
            return false;
        }
        self.keep_text_and_fill();
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if !needed(st) {
            return false;
        }
        st.finish_stroke();
        st.settle_but_beside();
        if let (Some(gpu), Some(canvas)) = (st.gpu.as_ref(), st.canvas.as_mut())
            && !canvas.settle_drawn_cancel(gpu, &mut st.doc)
        {
            return false;
        }
        if !needed(st) {
            return false;
        }
        let size = st.window_size;
        let (Some(gpu), Some(scene), Some(canvas)) = (st.gpu.as_ref(), st.scene.as_mut(), st.canvas.as_mut()) else {
            return false;
        };
        let texture = gpu.texture_with_data(
            &wgpu::TextureDescriptor {
                label: Some("picture placed on the model"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            &image.rgba,
        );
        // Trial the new row and install its exact lease and transition
        // while still holding this model/Canvas owner. The old quiet add
        // followed by another lock could select someone else's current row.
        let before = st.doc.clone();
        let had = before.layers().len();
        let mut after = before.clone();
        let layer = after.add_layer();
        let name = crate::message!("new layer");
        let Some(lease) = canvas.begin_placed_picture(
            layer,
            StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0),
            name,
            before,
            &after,
        ) else {
            return false;
        };
        st.doc = after;
        let owner = PictureOwner {
            source: Arc::downgrade(&scene.source),
            part: scene.current,
            channel: scene.channel,
            canvas: canvas.id(),
            layer,
            lease,
        };
        let first = PicturePlace::first((w, h), size);
        scene.placing = Some(PlacedPicture {
            owner,
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
            size: (w, h),
            place: first,
            first,
            carried: None,
            pending: None,
            failed: None,
        });
        crate::layers::note_layers(name, had, &st.doc);
        st.revision += 1;
        self.shared.frame(st);
        true
    }

    /// The corners of the picture being placed on the window (x, y pairs clockwise from its top
    /// left), while one is: for the box round it.
    pub fn model_picture_box(&self) -> Option<Vec<f32>> {
        let st = self.shared.lock();
        let placing = st.scene.as_ref()?.placing.as_ref()?;
        Some(placing.place.corners().into_iter().flatten().collect())
    }

    /// Moves the picture being placed by (`dx`, `dy`) window pixels, scales it by `scale` and turns
    /// it by `turn` radians about its middle.
    pub fn model_picture_move(&self, dx: f32, dy: f32, scale: f32, turn: f32) {
        self.change_picture(|p| {
            p.middle = [p.middle[0] + dx, p.middle[1] + dy];
            if scale.is_finite() && scale > 0.0 {
                p.half = p.half.map(|h| h * scale);
            }
            p.turn += turn;
        });
    }

    /// Flips the picture being placed across (`horizontal`) or up and down.
    pub fn model_picture_flip(&self, horizontal: bool) {
        self.change_picture(|p| {
            let side = usize::from(!horizontal);
            if let Some(h) = p.half.get_mut(side) {
                *h = -*h;
            }
        });
    }

    /// Puts the picture being placed back where it first lay.
    pub fn model_picture_reset(&self) {
        let first = self.shared.lock().scene.as_ref().and_then(|s| s.placing.as_ref()).map(|p| p.first);
        if let Some(first) = first {
            self.change_picture(|p| *p = first);
        }
    }

    /// Ends placing a picture: it stays on its layer (`keep`), or goes with the layer.
    pub fn model_picture_end(&self, keep: bool) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some(owner) = st.scene.as_ref().and_then(|s| s.placing.as_ref()).map(|p| p.owner.clone()) else {
            return;
        };
        if !owner.current(st) {
            if !keep {
                owner.retire_without_delete(st);
                if let Some(scene) = st.scene.as_mut() {
                    scene.placing = None;
                }
            }
            st.crop_edit.failure.get_or_insert_with(|| {
                crate::tr("The picture no longer owns its original layer. No other layer was changed.").to_owned()
            });
            self.shared.frame(st);
            return;
        }
        if keep {
            if !st.carry_picture(true) || !owner.current(st) {
                st.crop_edit.failure.get_or_insert_with(|| {
                    crate::tr("The picture could not be kept at its current position. Try again or cancel.").to_owned()
                });
                self.shared.frame(st);
                return;
            }
            let (Some(gpu), Some(canvas)) = (st.gpu.as_ref(), st.canvas.as_mut()) else { return };
            if !canvas.keep_placed_picture(owner.layer, &owner.lease) {
                return;
            }
            canvas.render(gpu, &mut st.doc, None);
        } else {
            // Exact original row and real deletion admission under the
            // same lock as canceling its speculative stroke. Never call
            // a public delete with a later current row after unlocking.
            let Some(after) = crate::layers::delete_row_trial(&st.doc, owner.layer) else {
                owner.retire_without_delete(st);
                if let Some(scene) = st.scene.as_mut() {
                    scene.placing = None;
                }
                st.crop_edit.failure.get_or_insert_with(|| {
                    crate::tr("The picture's original layer could not be removed. It was left intact.").to_owned()
                });
                self.shared.frame(st);
                return;
            };
            let before = st.doc.clone();
            let had = before.layers().len();
            let prior = before.current();
            let Some(canvas) = st.canvas.as_mut() else { return };
            if !canvas.cancel_placed_picture(owner.layer, &owner.lease) {
                return;
            }
            let name = crate::message!("delete layer");
            st.doc = after;
            canvas.name_next_step(name);
            canvas.record_document_transition(before, &st.doc);
            if let Some(gpu) = st.gpu.as_ref() {
                // Retire the exact current target before a new picture
                // or ordinary external stroke can be projected into it.
                canvas.render(gpu, &mut st.doc, None);
            }
            st.finish_oil_layer_structure(&[owner.layer], prior);
            crate::layers::note_layers(name, had, &st.doc);
        }
        if let Some(scene) = st.scene.as_mut() {
            scene.placing = None;
        }
        st.revision += 1;
        self.shared.frame(st);
    }

    /// The model as the Reference window shows it, `side` square: through a camera of its own, at
    /// first where the model is seen from, its textures as they are now (shown flat or not).
    pub fn reference_model_picture(&self, side: u32) -> Option<crate::layers::ThumbnailImage> {
        let side = side.clamp(8, 2048);
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.scene.as_ref()?;
        st.scene_frame(None, wgpu::TextureFormat::Rgba8Unorm, st.window_size, None);
        let (Some(gpu), Some(scene)) = (st.gpu.as_ref(), st.scene.as_mut()) else { return None };
        let orbit = scene.reference_orbit.or_else(|| scene.orbit())?;
        scene.reference_orbit = Some(orbit);
        scene.picture_through(gpu, orbit, side)
    }

    /// A finger dragged by (`dx`, `dy`) pixels across the Reference window, `side` pixels across,
    /// turns its model.
    pub fn reference_model_turn(&self, dx: f32, dy: f32, side: f32) {
        // f32::max would treat a NaN or negative width as one pixel, turning
        // the reference by a real angle despite the malformed geometry.
        if !(side.is_finite() && side > 0.0) {
            return;
        }
        let mut st = self.shared.lock();
        let Some(scene) = st.scene.as_mut() else { return };
        let Some(first) = scene.reference_orbit.or_else(|| scene.orbit()) else { return };
        let mut next = first;
        let length = (dx * dx + dy * dy).sqrt();
        next.turn(dx, dy, length / side.max(1.0) * TURN_PER_SIDE);
        // The Reference picture is square. Do not retain even a first
        // independent camera until an effective, projectable turn: otherwise
        // an invalid/no-op event also detaches it from the current main view.
        if next != first && usable_model_camera(&next, (1, 1)) {
            scene.reference_orbit = Some(next);
        }
    }

    /// How many frames a model turns through in the gallery's Preview, and at how many a second.
    pub fn model_preview_frames(&self) -> u32 {
        MODEL_PREVIEW_FRAMES
    }

    pub fn model_preview_fps(&self) -> u32 {
        MODEL_PREVIEW_FPS
    }

    /// Frame `index` of a model turning in the gallery's Preview, `side` square, opened without a
    /// window ([`CanvasSession::draw_without_window`]).
    pub fn model_preview_picture(&self, index: u32, side: u32) -> Option<crate::layers::ThumbnailImage> {
        let side = side.clamp(8, 2048);
        {
            let mut st = self.shared.lock();
            if index == 0 || st.scene.as_ref().is_none_or(|s| s.view.is_none()) {
                st.window_size = (side, side);
                st.scene_frame(None, wgpu::TextureFormat::Rgba8Unorm, (side, side), None);
            }
        }
        let seconds = MODEL_PREVIEW_FRAMES as f32 / MODEL_PREVIEW_FPS as f32;
        let turntable = Turntable { swing: false, seconds, zoom: 0.0, ease: 0.0, environment: false };
        self.model_turntable_picture(index, MODEL_PREVIEW_FRAMES, turntable, side, side, false)
    }

    /// Replaces layer `id`'s content in `channel` (0 its colour, 1 roughness, 2 metalness) with
    /// `image` (straight RGBA8) stretched over the texture, as an undo step; that channel is
    /// painted from now on. False if it can't be.
    pub fn replace_material_map(&self, id: u64, channel: u32, image: crate::layers::ThumbnailImage) -> bool {
        let layer = LayerId(id);
        {
            let st = self.shared.lock();
            if channel > 2 || st.scene.is_none() || st.doc.layer(layer).is_none_or(|l| st.doc.is_locked(l.id)) {
                return false;
            }
        }
        let side = self.shared.lock().doc.width();
        let Some(pixels) = stretched(&crate::clipboard::premultiplied(image), side) else { return false };
        self.choose_channel_tile(channel);
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.settle();
        let Some(canvas) = st.canvas.as_mut() else { return false };
        canvas.name_next_step(MAP_REPLACED);
        canvas.write_layer(layer, pixels);
        st.flush();
        st.revision += 1;
        self.shared.frame(st);
        true
    }

    /// Whether a selection drawn on a model reaches every surface under it.
    pub fn selection_x_ray(&self) -> bool {
        self.shared.lock().x_ray
    }

    /// Sets whether a selection drawn on a model reaches every surface under it (X-Ray).
    pub fn set_selection_x_ray(&self, on: bool) {
        self.shared.lock().x_ray = on;
    }

    /// Whether strokes paint through the model: every surface under them, not only the
    /// nearest.
    pub fn paint_through(&self) -> bool {
        self.shared.lock().scene.as_ref().is_some_and(|s| s.paint_through)
    }

    /// Lights the model by the environment `name` whose panorama is `hdr` (a Radiance `.hdr`)
    /// and shows it behind the model; false if it can't be read.
    pub fn set_model_environment(&self, name: String, hdr: Vec<u8>) -> bool {
        let Some(panorama) = menrva_engine::environment::read_hdr(&hdr) else { return false };
        let mut st = self.shared.lock();
        let Some(scene) = st.scene.as_mut() else { return false };
        let name_changed = scene.environment_name.as_deref() != Some(name.as_str());
        scene.environment = Some(panorama);
        scene.environment_retry = false;
        scene.environment_name = Some(name);
        // Only the environment name is serialized, not the loaded panorama.
        // Rehydrating the saved name must not manufacture an artwork edit.
        if name_changed {
            st.revision += 1;
        }
        self.shared.frame(&mut st);
        true
    }

    /// The name of the environment the model was last lit by, if one was set.
    pub fn model_environment(&self) -> Option<String> {
        self.shared.lock().scene.as_ref().and_then(|s| s.environment_name.clone())
    }

    /// How bright the model's light is taken: 1 as it is, 0 to [`MOST_EXPOSURE`].
    pub fn model_exposure(&self) -> f32 {
        self.shared.lock().scene.as_ref().map_or(1.0, |s| s.exposure)
    }

    pub fn set_model_exposure(&self, exposure: f32) {
        if !exposure.is_finite() {
            return;
        }
        let exposure = exposure.clamp(0.0, MOST_EXPOSURE);
        let mut st = self.shared.lock();
        let Some(scene) = st.scene.as_mut() else { return };
        if scene.exposure == exposure {
            return;
        }
        scene.exposure = exposure;
        // Exposure is just a CPU-side view parameter. A picture can be asked
        // for before the window draws again, so publish it to that view now.
        if let Some(view) = scene.view.as_mut() {
            view.set_exposure(exposure);
        }
        // Exposure is saved with the artwork. A saved receipt or a cached
        // loupe must no longer acknowledge the previous exposure.
        st.revision += 1;
        self.shared.frame(&mut st);
    }

    /// The lights the model is lit by.
    pub fn model_lights(&self) -> Vec<ModelLight> {
        self.shared.lock().scene.as_ref().map_or_else(Vec::new, |s| s.lights.clone())
    }

    /// Lights the model by `lights` (the first [`MOST_LIGHTS`]).
    pub fn set_model_lights(&self, lights: Vec<ModelLight>) {
        let mut st = self.shared.lock();
        let Some(scene) = st.scene.as_mut() else { return };
        let lights: Vec<_> = lights.into_iter().take(MOST_LIGHTS).map(ModelLight::sane).collect();
        if scene.lights == lights {
            return;
        }
        scene.lights = lights;
        self.point_lights_changed(&mut st);
    }

    /// Changes light `index` to `light` (its place, colour and intensity).
    pub fn set_model_light(&self, index: u32, light: ModelLight) {
        self.set_point_light(&mut self.shared.lock(), index, light);
    }

    /// Adds a white light above and behind the model; false when it has as many as it can take.
    pub fn add_model_light(&self) -> bool {
        let mut st = self.shared.lock();
        let Some(scene) = st.scene.as_mut() else { return false };
        if scene.lights.len() >= MOST_LIGHTS {
            return false;
        }
        let [x, y, z] = NEW_LIGHT;
        scene.lights.push(ModelLight { x, y, z, hue: 0.0, saturation: 0.0, intensity: DEFAULT_INTENSITY });
        self.point_lights_changed(&mut st);
        true
    }

    /// Adds a copy of light `index` beside it; false when there are as many as can be.
    pub fn duplicate_model_light(&self, index: u32) -> bool {
        self.duplicate_point_light(&mut self.shared.lock(), index)
    }

    pub fn delete_model_light(&self, index: u32) {
        self.delete_point_light(&mut self.shared.lock(), index);
    }

    /// The channel painted on: 0 colour, 1 roughness, 2 metalness.
    pub fn model_channel(&self) -> u32 {
        self.shared.lock().scene.as_ref().map_or(0, |s| u32::try_from(s.channel).unwrap_or(0))
    }

    /// Paints on `channel` of the current texture set from now on (0 colour, 1 roughness, 2
    /// metalness): its layers are the colour's layers, each with its own pixels.
    pub fn set_model_channel(&self, channel: u32) {
        let mut st = self.shared.lock();
        st.choose_channel(channel as usize);
        self.shared.frame(&mut st);
    }

    /// Whether a channel's tile is chosen under the current layer (Color, Roughness or Metallic,
    /// shown blue), not the layer's own row.
    pub fn channel_tile_chosen(&self) -> bool {
        self.shared.lock().scene.as_ref().is_some_and(|s| s.tile_chosen)
    }

    /// Chooses `channel`'s tile under the current layer (0 Color, 1 Roughness, 2 Metallic), its
    /// channel painted on from now on: an undo step, which chooses again what was before.
    pub fn choose_channel_tile(&self, channel: u32) {
        let mut st = self.shared.lock();
        st.choose_tile(Some(channel as usize));
        self.shared.frame(&mut st);
    }

    /// Chooses the current layer's own row again (its colour painted, no tile chosen), as an undo
    /// step.
    pub fn leave_channel_tiles(&self) {
        let mut st = self.shared.lock();
        st.choose_tile(None);
        self.shared.frame(&mut st);
    }

    /// A mobile tray's exact material owner. The host captures its texture-set visit and
    /// channel before dispatch; a different part with the same layer id cannot answer.
    /// Work beside the frames, then check the actual rendered version once more after
    /// both readbacks. This is for a background worker, not the UI thread.
    pub fn mobile_channel_layer_thumbnail(
        &self,
        part: u32,
        channel: u32,
        id: u64,
        max_side: u32,
    ) -> Option<crate::layers::ThumbnailImage> {
        self.read_mobile_channel_thumbnail(part, channel, id, max_side, false).map(|(_, image)| image)
    }

    /// The mobile Layers panel's source versions for one active model part/channel.
    /// Like the ordinary layer-version read, queued work is flushed once, beside the frames.
    /// The same numeric layer id/version in another Canvas does not match this receipt.
    pub fn mobile_active_model_layer_sources(
        &self,
        part: u32,
        channel: u32,
    ) -> Option<Vec<ModelActiveLayerThumbnailSource>> {
        let (mut st, laid) = self.shared.lock_beside_frames();
        if !laid || !st.model_thumbnail_idle() || !st.active_model_thumbnail(part, channel) {
            return None;
        }
        st.flush();
        if !st.model_thumbnail_idle() {
            return None;
        }
        let canvas = st.canvas.as_deref()?;
        let pending = canvas.layer_put_pending(None);
        // Walk the already admitted active document once. Resolving every displayed id
        // again through Document::layer would make this snapshot quadratic.
        Some(
            st.doc
                .layers()
                .iter()
                .filter(|layer| layer.kind != LayerKind::Group)
                .map(|layer| ModelActiveLayerThumbnailSource {
                    id: layer.id.0,
                    version: ModelChannelThumbnailVersion::of(canvas, layer.id),
                    pending: pending && canvas.layer_put_pending(Some(layer.id)),
                })
                .collect(),
        )
    }

    /// A picture of an ordinary layer row, only in its currently active model part/channel.
    /// Uses the same exact readback as a material tile, returning the actual rendered receipt.
    pub fn mobile_active_model_layer_thumbnail(
        &self,
        part: u32,
        channel: u32,
        id: u64,
        max_side: u32,
    ) -> Option<ModelActiveLayerThumbnailRead> {
        let (version, image) = self.read_mobile_channel_thumbnail(part, channel, id, max_side, true)?;
        Some(ModelActiveLayerThumbnailRead { version, image })
    }

    /// Layer `id`'s picture in `channel` of the current texture set (as layer thumbnails are),
    /// for the channel tiles; none until it is drawn.
    pub fn channel_layer_thumbnail(
        &self,
        channel: u32,
        id: u64,
        max_side: u32,
    ) -> Option<crate::layers::ThumbnailImage> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let channel = channel as usize;
        let current = st.scene.as_ref().map(|s| s.channel)?;
        if channel == current {
            drop(guard);
            return self.layer_thumbnail(id, max_side);
        }
        let gpu = st.gpu.as_ref()?;
        let scene = st.scene.as_mut()?;
        let stroke = scene.stroke(gpu, channel != 0);
        let set = scene.slot(scene.current, channel)?.as_mut()?;
        set_canvas(gpu, set, &stroke).ok()?;
        let TextureSet { canvas: Some(canvas), doc, .. } = set else { return None };
        let t = canvas.layer_thumbnail(gpu, doc, LayerId(id), max_side).ok()?;
        Some(crate::layers::ThumbnailImage { width: t.width, height: t.height, rgba: t.rgba })
    }

    /// The images the model brings for its texture sets (a USDZ's packed images, or those
    /// picked or zipped with an OBJ or USD that its materials map): to be decoded and given back
    /// with [`CanvasSession::set_model_texture`]. Its normal and occlusion maps come as channels
    /// 3 and 4. Picked images are given once. These are original file bytes, not prepared
    /// paint pixels: callers wanting the built-in import path should use load_model_textures.
    pub fn model_texture_files(&self) -> Vec<ModelTextureFile> {
        self.texture_files(|_, _| true).into_iter().map(|(file, _)| file).collect()
    }

    /// The images the model brings decoded and scaled to its texture sets. For an admitted OBJ
    /// RGB Kd and plain RGB(A)8 sRGB PNG map, the imported colour includes the diffuse factor
    /// once. Resized colour maps with transparency are filtered as associated RGBA8 rather
    /// than straight samples. Other source encodings retain their previous tint handling.
    /// Normal maps retain independent decoded RGB and alpha channels, not optical coverage.
    /// Roughness, metalness and occlusion come from the component they name, as grey.
    /// An unreadable image is left out.
    /// How many came in.
    pub fn load_model_textures(&self) -> u32 {
        self.load_textures(|_, _| true)
    }

    /// Puts `rgba` (the texture size square) into texture set `texture_set`'s
    /// Base Layer in `channel` (0 colour, 1 roughness, 2 metalness), as premultiplied
    /// RGBA8 with no undo step; or, as channel 3 or 4, installs its already prepared
    /// RGBA8 normal or occlusion data as supplied. A raster installation still
    /// counts as an artwork edit for saving. No source-material tint is
    /// applied here. False if it doesn't fit.
    pub fn set_model_texture(&self, texture_set: u32, channel: u32, rgba: Vec<u8>) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let (set, channel) = (texture_set as usize, channel as usize);
        let Some(scene) = st.scene.as_mut() else { return false };
        let side = scene.texture_size;
        if channel > 4 || set >= scene.mesh.parts.len() || rgba.len() != (side as usize) * (side as usize) * 4 {
            return false;
        }
        // the maps shown as they are
        if channel >= 3 {
            scene.surface_maps.resize(scene.mesh.parts.len(), [None, None]);
            let Some(slot) = scene.surface_maps.get_mut(set).and_then(|m| m.get_mut(channel - 3)) else {
                return false;
            };
            if slot.as_deref().is_some_and(|old| old.as_slice() == rgba.as_slice()) {
                // Keep the exact immutable owner and its saved file on a redundant assignment.
                return true;
            }
            let Some(next) = scene.surface_revisions.get(set).and_then(|revision| revision.checked_add(1)) else {
                return false;
            };
            // Copy on write only if a prior panel snapshot still owns these revisions.
            let Some(revision) = Arc::make_mut(&mut scene.surface_revisions).get_mut(set) else { return false };
            *revision = next;
            *slot = Some(Arc::new(rgba));
            scene.surface_shown = false;
            // The map is not an undo step, but replacing it is an artwork edit.
            // Autosave/leave must not mistake an old publication for these new pixels.
            st.revision += 1;
            self.shared.frame(st);
            return true;
        }
        // the colour's layers say which is the Base Layer
        let colour_is_session = set == scene.current && scene.channel == 0;
        let structure = if colour_is_session {
            st.doc.clone()
        } else {
            match scene.sets.get(set).and_then(Option::as_ref) {
                Some(s) => s.doc.clone(),
                None => return false,
            }
        };
        let Some(base) = structure.layers().first().map(|l| l.id) else { return false };
        if set == scene.current && channel == scene.channel {
            match st.canvas.as_mut() {
                Some(canvas) => canvas.put_layer(base, rgba),
                None => {
                    st.pending_pixels.retain(|(id, _)| *id != base);
                    st.pending_pixels.push((base, Opened::ModelPixels(Arc::new(rgba))));
                }
            }
        } else {
            let Some(slot) = scene.slot(set, channel) else { return false };
            let target = slot.get_or_insert_with(|| {
                let mut made = TextureSet::empty(side);
                follow_layers(&mut made, &structure, None);
                made
            });
            match target.canvas.as_mut() {
                Some(canvas) => canvas.put_layer(base, rgba),
                None => {
                    target.files.remove(&base);
                    target.pending.retain(|(id, _)| *id != base);
                    target.pending.push((base, Opened::ModelPixels(Arc::new(rgba))));
                }
            }
        }
        // Put has no undo step, and pending or waiting canvas pixels cannot
        // advance the active canvas's steps. Count the admitted raw install
        // here, before a saver can acknowledge the previous artwork revision.
        // The existing render/upload path still owns the actual layer bytes
        // and dirty-version receipt.
        st.revision += 1;
        self.shared.frame(st);
        true
    }

    /// Which of the model's submeshes are hidden, in order (themselves, not by their texture set).
    pub fn submeshes_hidden(&self) -> Vec<bool> {
        self.look_flags(|l| &l.hidden, |m| m.submeshes.len())
    }

    /// Hides submesh `index` (not drawn or painted), or shows it again: an undo step.
    pub fn set_submesh_hidden(&self, index: u32, hidden: bool) {
        let name = if hidden { "Hide Submesh" } else { "Show Submesh" };
        self.change_look(name, |look, mesh| set_flag(&mut look.hidden, mesh.submeshes.len(), index, hidden));
    }

    /// Which of the model's submeshes are locked (themselves, not by their texture set).
    pub fn submeshes_locked(&self) -> Vec<bool> {
        self.look_flags(|l| &l.locked, |m| m.submeshes.len())
    }

    /// Locks submesh `index` (drawn, but taking no paint), or unlocks it: an undo step.
    pub fn set_submesh_locked(&self, index: u32, locked: bool) {
        let name = if locked { "Lock mesh" } else { "Unlock mesh" };
        self.change_look(name, |look, mesh| set_flag(&mut look.locked, mesh.submeshes.len(), index, locked));
    }

    /// Which texture sets are hidden.
    pub fn texture_sets_hidden(&self) -> Vec<bool> {
        self.look_flags(|l| &l.sets_hidden, |m| m.parts.len())
    }

    /// Hides texture set `index` with all its meshes, or shows it again: an undo step.
    pub fn set_texture_set_hidden(&self, index: u32, hidden: bool) {
        let name = if hidden { "Hide Texture Set" } else { "Show Texture Set" };
        self.change_look(name, |look, mesh| set_flag(&mut look.sets_hidden, mesh.parts.len(), index, hidden));
    }

    /// Which texture sets are locked.
    pub fn texture_sets_locked(&self) -> Vec<bool> {
        self.look_flags(|l| &l.sets_locked, |m| m.parts.len())
    }

    /// Locks texture set `index` with all its meshes, or unlocks it: an undo step.
    pub fn set_texture_set_locked(&self, index: u32, locked: bool) {
        let name = if locked { "Lock Texture Set" } else { "Unlock Texture Set" };
        self.change_look(name, |look, mesh| set_flag(&mut look.sets_locked, mesh.parts.len(), index, locked));
    }

    /// The meshes picked, which alone take strokes (none: the whole texture set does).
    pub fn active_submeshes(&self) -> Vec<u32> {
        let st = self.shared.lock();
        st.scene.as_ref().map_or_else(Vec::new, |s| s.look.active.iter().map(|&i| i as u32).collect())
    }

    /// Picks mesh `index` alone, its texture set the one painted on.
    pub fn pick_submesh(&self, index: u32) {
        let index = index as usize;
        let set = {
            let st = self.shared.lock();
            let Some(scene) = st.scene.as_ref() else { return };
            let Some(set) = scene.set_of(index) else { return };
            if scene.look.active == [index] && scene.current == set {
                return;
            }
            set
        };
        self.choose_texture_set(set as u32);
        self.change_look(MESHES_SELECTED, |look, _| look.active = vec![index]);
    }

    /// Adds mesh `index` to those picked, or takes it away (the last one stays). False, with
    /// nothing changed, for a mesh of a texture set other than the one painted on: meshes picked
    /// together share a texture set.
    pub fn pick_more_submeshes(&self, index: u32) -> bool {
        let index = index as usize;
        {
            let st = self.shared.lock();
            let Some(scene) = st.scene.as_ref() else { return false };
            if scene.set_of(index) != Some(scene.current) {
                return false;
            }
        }
        self.change_look(MESHES_SELECTED, |look, _| {
            if !look.active.contains(&index) {
                look.active.push(index);
            } else if look.active.len() > 1 {
                look.active.retain(|&i| i != index);
            }
        });
        true
    }

    /// The mesh shown under window point (`x`, `y`), if there is one.
    pub fn submesh_at(&self, x: f32, y: f32) -> Option<u32> {
        let st = self.shared.lock();
        let hit = st.scene.as_ref()?.surface_at(x, y, st.window_size)?;
        hit.submesh.map(|i| i as u32)
    }

    /// Picks the mesh under window point (`x`, `y`), its texture set the one painted on, and says
    /// what is painted on now. None off the model.
    pub fn pick_submesh_at(&self, x: f32, y: f32) -> Option<String> {
        let index = self.submesh_at(x, y)?;
        self.pick_submesh(index);
        let st = self.shared.lock();
        let mesh = st.scene.as_ref()?.mesh.submeshes.get(index as usize)?.name.clone();
        let layer = st.doc.layer(st.doc.current())?.name.clone();
        Some(format!("{layer} on {mesh}"))
    }

    /// Shows the meshes strokes are meant for, and their texture set; their locks stay as they are.
    pub fn show_meant_meshes(&self) {
        self.change_meant_meshes(crate::message!("Show Submesh"), true, false);
    }

    /// Unlocks the meshes strokes are meant for, and their texture set; hidden meshes stay hidden.
    pub fn unlock_meant_meshes(&self) {
        self.change_meant_meshes(crate::message!("Unlock mesh"), false, true);
    }

    /// Explicitly shows and unlocks the meshes strokes are meant for, and their texture set.
    /// Kept for callers that want the combined operation, not for the separate dialog choices.
    pub fn free_meant_meshes(&self) {
        self.change_meant_meshes(crate::message!("Show Submesh"), true, true);
    }

    /// The name of the first of the meshes strokes are meant for, for a dialog about them.
    pub fn meant_mesh_name(&self) -> Option<String> {
        let st = self.shared.lock();
        let scene = st.scene.as_ref()?;
        let first = *scene.meant_meshes().first()?;
        Some(scene.mesh.submeshes.get(first)?.name.clone())
    }

    /// What a model newly opened from its file warns of, once.
    pub fn take_model_warnings(&self) -> Vec<ModelWarning> {
        let mut st = self.shared.lock();
        st.scene.as_mut().map_or_else(Vec::new, |s| std::mem::take(&mut s.warnings))
    }

    /// Submesh `index` on its own, seen as the model is now, filling a `side` square on nothing:
    /// its row's picture. None until the model has been drawn.
    pub fn submesh_thumbnail(&self, index: u32, side: u32) -> Option<crate::layers::ThumbnailImage> {
        self.submesh_thumbnail_at_pose(index, side, None)
    }

    /// Shows the Lighting Studio (the model on its floor among its lights) or the model again.
    pub fn set_lighting_studio(&self, open: bool) {
        let mut st = self.shared.lock();
        let Some(scene) = st.scene.as_mut() else { return };
        if open && !scene.studio_open {
            scene.light_turn_kept = scene.light_turn;
            scene.studio_light_visit = Some(Arc::new(()));
        } else if !open {
            scene.studio_light_visit = None;
        }
        scene.studio_open = open;
        self.shared.frame(&mut st);
    }

    /// The light turned as it was when the studio opened (for its Cancel).
    pub fn put_back_light_turn(&self) {
        let mut st = self.shared.lock();
        let Some(scene) = st.scene.as_mut() else { return };
        if scene.light_turn == scene.light_turn_kept {
            return;
        }
        scene.light_turn = scene.light_turn_kept;
        scene.studio = None;
        scene.tell_view_light_turn();
        st.revision += 1;
        self.shared.frame(&mut st);
    }

    /// A drag of (`dx`, `dy`) window pixels across the studio: its camera goes round the model
    /// (across) and up or down (along), the model upright. The light on the model turns with it.
    pub fn studio_turn(&self, dx: f32, dy: f32) {
        if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
            return;
        }
        let mut st = self.shared.lock();
        let side = st.window_size.0.min(st.window_size.1).max(1) as f32;
        let Some(scene) = st.scene.as_mut() else { return };
        let Some(mut orbit) = scene.studio_orbit() else { return };
        let (yaw, pitch) = yaw_pitch(&orbit);
        let next_yaw = yaw - dx / side * STUDIO_TURN_PER_SIDE;
        let next_pitch = pitch + dy / side * STUDIO_TURN_PER_SIDE;
        if !next_yaw.is_finite() || !next_pitch.is_finite() {
            return;
        }
        let next_pitch = next_pitch.clamp(STUDIO_LOWEST, STUDIO_HIGHEST);
        let outward_at_limit =
            (dy > 0.0 && next_pitch == STUDIO_HIGHEST && (pitch - STUDIO_HIGHEST).abs() <= STUDIO_PITCH_ROUNDOFF)
                || (dy < 0.0 && next_pitch == STUDIO_LOWEST && (pitch - STUDIO_LOWEST).abs() <= STUDIO_PITCH_ROUNDOFF);
        if next_yaw == yaw && (next_pitch == pitch || outward_at_limit) {
            return;
        }
        let Some(rotation) = unit_turn(Orbit::rotation_of(next_yaw, next_pitch)) else { return };
        if rotation == orbit.rotation {
            return;
        }
        orbit.rotation = rotation;
        scene.studio = Some(orbit);
        if scene.light_turn != Some(rotation) {
            scene.light_turn = Some(rotation);
            scene.tell_view_light_turn();
            st.revision += 1;
        }
        self.shared.frame(&mut st);
    }

    /// Two fingers pinching the studio by `scale`: its camera nearer or farther.
    pub fn studio_zoom(&self, scale: f32) {
        let mut st = self.shared.lock();
        let Some(scene) = st.scene.as_mut() else { return };
        let Some(first) = scene.studio_orbit() else { return };
        // A live view already computed this from the same scene mesh. Keep
        // the old source for a retained studio camera without a live view.
        let unit = scene.view.as_ref().map_or_else(|| Orbit::unit(&scene.mesh), MeshView::framing_unit);
        let orbit = scene.studio.get_or_insert(first);
        if scale.is_finite() && scale > 0.0 {
            orbit.distance = (orbit.distance / scale).clamp(NEAREST * unit * 20.0, FARTHEST * unit * 2.0);
        }
        self.shared.frame(&mut st);
    }

    /// The light whose cube is under window point (`x`, `y`) in the studio, the nearest if more.
    pub fn model_light_at(&self, x: f32, y: f32) -> Option<u32> {
        let st = self.shared.lock();
        st.scene.as_ref()?.light_at(x, y, st.window_size)
    }

    /// Press admission for a mobile Studio gesture. Hit test and receipt
    /// capture share the same native camera/model/list snapshot.
    pub fn studio_light_grab_at(&self, x: f32, y: f32) -> Option<Arc<StudioLightGrab>> {
        let st = self.shared.lock();
        let scene = st.scene.as_ref()?;
        scene.studio_light_grab(scene.light_at(x, y, st.window_size)?)
    }

    pub fn studio_light_grab_current(&self, grab: Arc<StudioLightGrab>) -> bool {
        self.with_studio_light(&grab, |_, _| ()).is_some()
    }

    /// Both settings and geometry belong to the exact accepted light.
    pub fn studio_light_grab_settings(&self, grab: Arc<StudioLightGrab>) -> Option<StudioLightSettings> {
        self.with_studio_light(&grab, |st, owner| {
            let (light, [x, y, reach]) = st.scene.as_ref()?.light_settings_at(owner.index, st.window_size)?;
            Some(StudioLightSettings { light, x, y, reach })
        })
        .flatten()
    }

    /// Only the holder's own successful edit advances its list receipt.
    /// False retires this grip, rather than transferring it to the camera.
    pub fn move_studio_light_grab(&self, grab: Arc<StudioLightGrab>, dx: f32, dy: f32) -> bool {
        self.edit_studio_light(&grab, |st, index| self.move_point_light(st, index, dx, dy))
    }

    pub fn change_studio_light_grab(&self, grab: Arc<StudioLightGrab>, light: ModelLight) -> bool {
        self.edit_studio_light(&grab, |st, index| self.set_point_light(st, index, light))
    }

    /// None is stale, Some(false) is the ordinary four-light limit.
    pub fn duplicate_studio_light_grab(&self, grab: Arc<StudioLightGrab>) -> Option<bool> {
        self.with_studio_light(&grab, |st, owner| self.duplicate_point_light(st, owner.index))
    }

    pub fn delete_studio_light_grab(&self, grab: Arc<StudioLightGrab>) -> bool {
        self.with_studio_light(&grab, |st, owner| self.delete_point_light(st, owner.index)).is_some()
    }

    /// Light `index` in the studio: its middle on the window and how far its cube reaches (pixels).
    pub fn model_light_on_screen(&self, index: u32) -> Option<Vec<f32>> {
        self.desktop_model_light_on_screen(index).map(|(_, at)| at.to_vec())
    }

    /// Drags light `index` by (`dx`, `dy`) window pixels across the studio, at its depth.
    pub fn move_model_light(&self, index: u32, dx: f32, dy: f32) {
        if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
            return;
        }
        self.move_point_light(&mut self.shared.lock(), index, dx, dy);
    }

    /// Whether the environment shows behind the model (else the canvas's surround).
    pub fn model_environment_shown(&self) -> bool {
        self.shared.lock().scene.as_ref().is_none_or(|s| s.environment_shown)
    }

    pub fn set_model_environment_shown(&self, shown: bool) {
        let mut st = self.shared.lock();
        let Some(scene) = st.scene.as_mut() else { return };
        if scene.environment_shown == shown {
            return;
        }
        scene.environment_shown = shown;
        st.revision += 1;
        self.shared.frame(&mut st);
    }

    pub fn set_paint_through(&self, on: bool) {
        let mut st = self.shared.lock();
        let Some(scene) = st.scene.as_mut() else { return };
        if scene.paint_through == on {
            return;
        }
        scene.paint_through = on;
        st.revision += 1;
        self.shared.frame(&mut st);
    }

    /// Whether the texture set painted on is shown flat (its 2D texture) in place of the model.
    pub fn model_flat(&self) -> bool {
        self.shared.lock().scene.as_ref().is_some_and(|s| s.flat)
    }

    /// Shows the texture set painted on flat, a canvas drawn and painted on as any other, or the
    /// model again.
    pub fn set_model_flat(&self, on: bool) {
        let mut st = self.shared.lock();
        let Some(flat) = st.scene.as_ref().map(|s| s.flat) else { return };
        if flat == on || st.placing_model_picture() {
            return;
        }
        // the stroke under way ends where it was drawn
        if flat {
            st.finish_stroke();
        } else {
            st.scene_stroke_cancel();
        }
        if let Some(scene) = st.scene.as_mut() {
            scene.flat = on;
        }
        if on {
            st.view = Some(st.fitted_view());
        }
        self.shared.frame(&mut st);
    }

    /// One finger dragged by (`dx`, `dy`) window pixels across a model: it turns.
    pub fn turn_model(&self, dx: f32, dy: f32) {
        let mut st = self.shared.lock();
        if st.scene_turn(dx, dy) {
            self.shared.frame(&mut st);
        }
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Writes the model as OBJ into a zip at `path`: the model, its material file, and each
    /// texture set's picture as a PNG (over the part's base colour, white), named after the
    /// artwork.
    pub fn export_model_obj(&self, path: String) -> Result<(), MobileError> {
        let files = self.model_files()?;
        let base = &files.base;
        let materials: Vec<(&str, &PartImages)> = files.names.iter().map(String::as_str).zip(&files.images).collect();
        let mut zip = menrva_engine::zip::ZipWriter::new();
        zip.add(
            &format!("{base}.obj"),
            menrva_engine::mesh::write_obj(&files.mesh, &format!("{base}.mtl"), &files.names).as_bytes(),
        );
        zip.add(&format!("{base}.mtl"), menrva_engine::mesh::write_mtl(&materials).as_bytes());
        for (file, png) in files.images.iter().flat_map(PartImages::files) {
            zip.add(file, png);
        }
        let bytes = zip.finish();
        write_atomically(Path::new(&path), |p| {
            crate::storage::write(p, &bytes).map_err(|e| file_error(crate::message!("exporting the model"), e))
        })
    }

    /// The artwork, saved to `dir` first, as one file at `path` that comes back whole in another
    /// copy of the app: its folder zipped, the model, every texture set's layers and how it was
    /// seen.
    pub fn export_model_artwork(&self, dir: String, path: String) -> Result<(), MobileError> {
        self.save(dir.clone())?;
        write_zipped(Path::new(&dir), &path)
    }

    /// Writes the model as a glTF binary at `path`, for a viewer that shows it in the room: as
    /// for [`CanvasSession::export_model_usdz`], each set's roughness and metalness in one image
    /// (green and blue).
    pub fn export_model_glb(&self, path: String) -> Result<(), MobileError> {
        let ModelPixels { mesh, names, pixels, maps, side, .. } = self.model_pixels()?;
        let png = |px: &[u8]| crate::project::rgba_png(side, side, px);
        let encoded: Vec<[Vec<u8>; 4]> = pixels
            .iter()
            .enumerate()
            .map(|(part, [colour, roughness, metallic])| {
                let mut both = roughness.clone();
                for (p, m) in both.as_chunks_mut::<4>().0.iter_mut().zip(metallic.as_chunks::<4>().0) {
                    *p = [255, p[1], m[2], 255];
                }
                let [normal, occlusion] = maps.get(part).cloned().unwrap_or_default();
                // Normal vectors are already raw data, not premultiplied paint.
                let normal =
                    normal.map_or_else(Vec::new, |px| crate::project::png_of(side, side, &px).unwrap_or_default());
                let map = |m: Option<Arc<Vec<u8>>>| m.map_or_else(Vec::new, |px| png(&px));
                [png(colour), png(&both), normal, map(occlusion)]
            })
            .collect();
        let parts: Vec<menrva_engine::gltf::GlbPart<'_>> = names
            .iter()
            .zip(&encoded)
            .map(|(name, [colour, both, normal, occlusion])| menrva_engine::gltf::GlbPart {
                name,
                color: colour,
                metallic_roughness: both,
                normal: (!normal.is_empty()).then_some(normal.as_slice()),
                occlusion: (!occlusion.is_empty()).then_some(occlusion.as_slice()),
            })
            .collect();
        let bytes = menrva_engine::gltf::write_glb(&mesh, &parts);
        write_atomically(Path::new(&path), |p| {
            crate::storage::write(p, &bytes).map_err(|e| file_error(crate::message!("exporting the model"), e))
        })
    }

    /// Writes the model as a USDZ package at `path`: the mesh with a preview-surface material
    /// for each texture set, reading its images (as for [`CanvasSession::export_model_obj`]).
    pub fn export_model_usdz(&self, path: String) -> Result<(), MobileError> {
        let files = self.model_files()?;
        let bytes = menrva_engine::usd::write_usdz(&files.mesh, &files.images);
        write_atomically(Path::new(&path), |p| {
            crate::storage::write(p, &bytes).map_err(|e| file_error(crate::message!("exporting the model"), e))
        })
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Each texture set's colour, roughness and metalness (and its normal and occlusion maps, if
    /// it has them) as PNGs in folder `dir` (made if missing; as for
    /// [`CanvasSession::export_model_obj`]); returns the files' paths.
    pub fn export_model_textures(&self, dir: String) -> Result<Vec<String>, MobileError> {
        let files = self.model_files()?;
        let dir = Path::new(&dir);
        fs::create_dir_all(dir).map_err(|e| file_error(crate::message!("making the folder"), e))?;
        let mut out = Vec::new();
        for (name, images) in files.names.iter().zip(&files.images) {
            let [colour, roughness, metallic] = images.maps.each_ref().map(|(_, png)| png);
            let named = [("Color", colour), ("Roughness", roughness), ("Metallic", metallic)]
                .into_iter()
                .chain(images.normal.iter().map(|(_, png)| ("Normal", png)))
                .chain(images.occlusion.iter().map(|(_, png)| ("AmbientOcclusion", png)));
            for (channel, png) in named {
                let path = dir.join(format!("{name}-{channel}.png"));
                write_atomically(&path, |p| {
                    crate::storage::write(p, png).map_err(|e| file_error(crate::message!("exporting the textures"), e))
                })?;
                out.push(path.to_string_lossy().into_owned());
            }
        }
        Ok(out)
    }

    /// The model as the window shows it, at the window's size, as a PNG at `path`: on the
    /// canvas's surround, or with `transparent`, on nothing.
    pub fn export_model_render(&self, path: String, transparent: bool) -> Result<(), MobileError> {
        let (w, h, rgba) = self.model_picture(transparent)?;
        let png = crate::project::rgba_png(w, h, &rgba);
        write_atomically(Path::new(&path), |p| {
            crate::storage::write(p, &png).map_err(|e| file_error(crate::message!("rendering the model"), e))
        })
    }

    /// The model as the window shows it, on the canvas's surround, as a JPEG at `path`.
    pub fn export_model_jpeg(&self, path: String) -> Result<(), MobileError> {
        let (w, h, rgba) = self.model_picture(false)?;
        let rgb = crate::project::onto_white(&crate::project::straight_alpha(&rgba))?;
        let bytes = menrva_engine::jpeg::encode(&rgb, w, h, crate::project::JPEG_QUALITY);
        write_atomically(Path::new(&path), |p| {
            crate::storage::write(p, &bytes).map_err(|e| file_error(crate::message!("rendering the model"), e))
        })
    }

    /// The model as the window shows it, on the canvas's surround, as a TIFF at `path`.
    pub fn export_model_tiff(&self, path: String) -> Result<(), MobileError> {
        let (w, h, rgba) = self.model_picture(false)?;
        let bytes = menrva_engine::formats::tiff(w, h, 72.0, &[], &rgba);
        write_atomically(Path::new(&path), |p| {
            crate::storage::write(p, &bytes).map_err(|e| file_error(crate::message!("rendering the model"), e))
        })
    }
}

impl CanvasSession {
    /// The model as the window shows it, at the window's size: its width, height and pixels
    /// (premultiplied RGBA8), on the canvas's surround or, `transparent`, on nothing.
    fn model_picture(&self, transparent: bool) -> Result<(u32, u32, Vec<u8>), MobileError> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        let (w, h) = st.window_size;
        let not_shown = || file_error(crate::message!("rendering the model"), crate::tr("the model is not shown yet"));
        let (Some(gpu), Some(scene)) = (st.gpu.as_ref(), st.scene.as_mut()) else { return Err(not_shown()) };
        scene.resolve_albedo_frame(gpu, true);
        if !scene.albedo_proved() || scene.environment.is_some() {
            return Err(not_shown());
        }
        scene.tell_view_surface_maps(gpu);
        let view = scene.view.as_mut().ok_or_else(not_shown)?;
        let s = crate::SURROUND;
        let clear = if transparent { [0.0; 4] } else { [f64::from(s[0]), f64::from(s[1]), f64::from(s[2]), 1.0] };
        let rgba = view.picture(gpu, w, h, clear).map_err(|e| file_error(crate::message!("rendering the model"), e))?;
        Ok((w, h, rgba))
    }
}

/// How far a turntable's swing goes each way (radians).
const SWING: f32 = std::f32::consts::PI / 6.0;
/// The turntable's camera: this far above level (radians) and back (framing units), the model
/// about four fifths of the picture's height; at its farthest it is this much further back for
/// each share of Zoom distance (the model then about 1.78 times smaller at 100 %).
const TURNTABLE_PITCH: f32 = 0.1;
const TURNTABLE_DISTANCE: f32 = 6.5;
const TURNTABLE_PULL: f32 = 0.65;

/// How a model's turntable goes: once round (or swinging each way and back) every `seconds`,
/// the camera pulled back by up to `zoom` (0 to 1) half way through, the turn eased in and out at
/// the loop by `ease` (0 to 1), the environment behind it or not.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct Turntable {
    pub swing: bool,
    pub seconds: f32,
    pub zoom: f32,
    pub ease: f32,
    pub environment: bool,
}

impl Turntable {
    /// The camera at `phase` (0 to 1) through the loop.
    fn orbit(&self, view: &MeshView, phase: f32) -> Orbit {
        let tau = std::f32::consts::TAU;
        let p = phase.rem_euclid(1.0);
        let ease = self.ease.clamp(0.0, 1.0);
        // slowed to a stop at the loop's ends by the ease
        let eased = p - ease * (tau * p).sin() / tau;
        let yaw = if self.swing { SWING * (tau * eased).sin() } else { tau * eased };
        let pull = (1.0 - (tau * p).cos()) / 2.0;
        let distance = TURNTABLE_DISTANCE * (1.0 + TURNTABLE_PULL * self.zoom.clamp(0.0, 1.0) * pull);
        view.upright_orbit(yaw, TURNTABLE_PITCH, distance)
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Frame `index` of `count` of the model's turntable as `turntable` sets it, at `width` ×
    /// `height`: RGBA8, or with `bgra` opaque blue, green, red, alpha (an ARGB integer each,
    /// little-endian, ready for a video frame). None if the model isn't shown yet.
    pub fn model_turntable_picture(
        &self,
        index: u32,
        count: u32,
        turntable: Turntable,
        width: u32,
        height: u32,
        bgra: bool,
    ) -> Option<crate::layers::ThumbnailImage> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let (w, h) = (width.max(1), height.max(1));
        let (Some(gpu), Some(scene)) = (st.gpu.as_ref(), st.scene.as_mut()) else { return None };
        scene.resolve_albedo_frame(gpu, true);
        if !scene.albedo_proved() || scene.environment.is_some() {
            return None;
        }
        scene.tell_view_surface_maps(gpu);
        let view = scene.view.as_mut()?;
        let orbit = turntable.orbit(view, index as f32 / count.max(1) as f32);
        let s = crate::SURROUND;
        let clear = [f64::from(s[0]), f64::from(s[1]), f64::from(s[2]), 1.0];
        match view.picture_from(gpu, orbit, w, h, clear, turntable.environment) {
            Ok(mut rgba) => {
                if bgra {
                    for p in rgba.as_chunks_mut::<4>().0 {
                        *p = [p[2], p[1], p[0], 255];
                    }
                }
                Some(crate::layers::ThumbnailImage { width: w, height: h, rgba })
            }
            Err(e) => {
                log::warn!("turntable picture: {e}");
                None
            }
        }
    }

    /// The model's turntable as a looping GIF at `path`: `fps` frames a second for its
    /// `turntable.seconds`, `width` × `height`.
    pub fn export_model_gif(
        &self,
        path: String,
        turntable: Turntable,
        width: u32,
        height: u32,
        fps: f32,
    ) -> Result<(), MobileError> {
        let count = turntable_frames(turntable, fps);
        let delay = (100.0 / fps.clamp(1.0, 100.0)).round() as u16;
        let mut gif: Option<menrva_engine::formats::GifWriter> = None;
        // the frames made take it to 0.95, the file written to 1
        self.exported(0.0);
        for i in 0..count {
            let t = self
                .model_turntable_picture(i, count, turntable, width, height, false)
                .ok_or_else(|| file_error(crate::message!("saving"), crate::tr("the model is not shown yet")))?;
            gif.get_or_insert_with(|| menrva_engine::formats::GifWriter::new(t.width, t.height)).frame(
                &t.rgba,
                delay.max(1),
                true,
            );
            self.exported(0.95 * (i + 1) as f32 / count as f32);
        }
        let bytes =
            gif.ok_or_else(|| file_error(crate::message!("saving"), crate::tr("there are no frames")))?.finish();
        write_atomically(Path::new(&path), |f| {
            crate::storage::write(f, &bytes).map_err(|e| file_error(crate::message!("saving"), e))
        })?;
        self.exported(1.0);
        Ok(())
    }

    /// The model's turntable as a looping animated PNG at `path` (as for GIF).
    pub fn export_model_apng(
        &self,
        path: String,
        turntable: Turntable,
        width: u32,
        height: u32,
        fps: f32,
    ) -> Result<(), MobileError> {
        let count = turntable_frames(turntable, fps);
        let delay = (1000.0 / fps.clamp(1.0, 1000.0)).round().clamp(1.0, 65535.0) as u16;
        let (w, h) = (width.max(1), height.max(1));
        self.exported(0.0);
        write_atomically(Path::new(&path), |f| {
            let out = fs::File::create(f).map_err(|e| file_error(crate::message!("saving"), e))?;
            let mut encoder = png::Encoder::new(std::io::BufWriter::new(out), w, h);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_compression(png::Compression::Fast);
            encoder.set_animated(count, 0).map_err(|e| file_error(crate::message!("saving"), e))?;
            encoder.set_frame_delay(delay, 1000).map_err(|e| file_error(crate::message!("saving"), e))?;
            let mut writer = encoder.write_header().map_err(|e| file_error(crate::message!("saving"), e))?;
            for i in 0..count {
                let t = self
                    .model_turntable_picture(i, count, turntable, w, h, false)
                    .ok_or_else(|| file_error(crate::message!("saving"), crate::tr("the model is not shown yet")))?;
                writer.write_image_data(&t.rgba).map_err(|e| file_error(crate::message!("saving"), e))?;
                self.exported(0.95 * (i + 1) as f32 / count as f32);
            }
            writer.finish().map_err(|e| file_error(crate::message!("saving"), e))
        })?;
        self.exported(1.0);
        Ok(())
    }
}

/// How many frames a turntable takes at `fps`: its seconds' worth, at least one.
fn turntable_frames(turntable: Turntable, fps: f32) -> u32 {
    (turntable.seconds.clamp(0.1, 60.0) * fps.clamp(1.0, 120.0)).round().max(1.0) as u32
}

/// What a model's exports are made of: the model, its texture sets' names (safe as file names,
/// different from each other), each set's images as PNGs (its colour, roughness and metalness
/// over the part's own, as the model shows them, and its normal and occlusion maps) named as
/// models name them, and the artwork's name.
struct ModelFiles {
    mesh: Mesh,
    names: Vec<String>,
    images: Vec<PartImages>,
    base: String,
}

/// The images as a model's exports name them (`<set>-<channel>.png`).
const MODEL_CHANNEL_FILES: [&str; 3] = ["color", "roughness", "metallic"];
const MODEL_NORMAL_FILE: &str = "normal";
const MODEL_OCCLUSION_FILE: &str = "ambient_occlusion";

impl CanvasSession {
    /// The model's texture sets' pixels as exports take them: each set's colour, roughness and
    /// metalness over the part's own (RGBA8, the texture size square), with its maps and the
    /// sets' names safe as file names.
    fn model_pixels(&self) -> Result<ModelPixels, MobileError> {
        let (mesh, set_names, pictures, maps, side, base) = {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            st.finish_stroke();
            st.settle();
            let pictures = st.channel_pictures()?;
            let Some(scene) = st.scene.as_ref() else {
                return Err(file_error(crate::message!("exporting the model"), crate::tr("no model")));
            };
            let maps = scene.surface_maps.clone();
            (scene.mesh.clone(), scene.set_names(), pictures, maps, scene.texture_size, file_stem(&st.name, "Model"))
        };
        let names = menrva_engine::mesh::distinct_part_names(
            set_names.iter().map(|name| file_stem(name, "Material")).collect(),
        );
        let pixels = pictures
            .into_iter()
            .enumerate()
            .map(|(part, [color, roughness, metallic])| {
                let (under, r, m) = mesh.surface(part);
                [
                    flattened(side, color, under, false),
                    flattened(side, roughness, [r; 3], true),
                    flattened(side, metallic, [m; 3], true),
                ]
            })
            .collect();
        Ok(ModelPixels { mesh, names, pixels, maps, side, base })
    }

    fn model_files(&self) -> Result<ModelFiles, MobileError> {
        let ModelPixels { mesh, names, pixels, maps, side, base } = self.model_pixels()?;
        let png = |px: &[u8]| crate::project::rgba_png(side, side, px);
        let images = pixels
            .iter()
            .zip(&names)
            .enumerate()
            .map(|(part, ([cp, rp, mp], n))| {
                let [c, r, m] = MODEL_CHANNEL_FILES.map(|k| format!("{n}-{k}.png"));
                let [normal, occlusion] = maps.get(part).cloned().unwrap_or_default();
                let map = |rgba: Option<Arc<Vec<u8>>>, k: &str| rgba.map(|px| (format!("{n}-{k}.png"), png(&px)));
                PartImages {
                    maps: [(c, png(cp)), (r, png(rp)), (m, png(mp))],
                    normal: normal.map(|px| {
                        (
                            format!("{n}-{MODEL_NORMAL_FILE}.png"),
                            crate::project::png_of(side, side, &px).unwrap_or_default(),
                        )
                    }),
                    occlusion: map(occlusion, MODEL_OCCLUSION_FILE),
                }
            })
            .collect();
        Ok(ModelFiles { mesh, names, images, base })
    }
}

/// What [`CanvasSession::model_pixels`] gives.
struct ModelPixels {
    mesh: Mesh,
    names: Vec<String>,
    pixels: Vec<[Vec<u8>; 3]>,
    maps: Vec<[Option<Arc<Vec<u8>>>; 2]>,
    side: u32,
    base: String,
}

/// A channel's picture (premultiplied RGBA8, `side` square; none if never painted) over what the
/// part shows under it (`under`, 0 to 1), opaque: as it is, or as the grey the model reads from
/// it.
fn flattened(side: u32, picture: Option<Vec<u8>>, under: [f32; 3], grey: bool) -> Vec<u8> {
    let under = under.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u16);
    let mut px = picture.unwrap_or_else(|| vec![0; (side as usize) * (side as usize) * 4]);
    let [ur, ug, ub] = under;
    for p in px.as_chunks_mut::<4>().0 {
        let [r, g, b, a] = *p;
        let clear = 255 - u16::from(a);
        let over = |c: u8, u: u16| (u16::from(c) + (u * clear + 127) / 255).min(255) as u8;
        let [r, g, b] = [over(r, ur), over(g, ug), over(b, ub)];
        *p = if grey {
            // the model's own weights for a painted grey
            let v = (0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)).round() as u8;
            [v, v, v, 255]
        } else {
            [r, g, b, 255]
        };
    }
    px
}

/// A file packed in a USDZ by the path its layer gives (relative to the package; `./` and folders
/// allowed for), else by its name alone.
fn packed_file(zip: &menrva_engine::zip::ZipReader<'_>, path: &str) -> Option<Vec<u8>> {
    zip.read(&packed_name(zip, path)?)
}

/// The entry [`packed_file`] reads for `path`, if there is one.
fn packed_name(zip: &menrva_engine::zip::ZipReader<'_>, path: &str) -> Option<String> {
    let path = path.trim_start_matches("./");
    if zip.names().any(|n| n == path) {
        return Some(path.to_owned());
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    zip.names().find(|n| n.rsplit('/').next() == Some(name)).map(str::to_owned)
}

/// A name made safe as part of a file name: letters, digits, `-` and `_` kept, the rest `_`.
fn file_stem(name: &str, otherwise: &str) -> String {
    let kept: String =
        name.trim().chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if kept.is_empty() { otherwise.to_owned() } else { kept }
}

impl State {
    /// Each texture set's colour, roughness and metalness as painted (premultiplied RGBA8, the
    /// texture size square), drawn now: none for a channel never painted.
    fn channel_pictures(&mut self) -> Result<Vec<[Option<Vec<u8>>; 3]>, MobileError> {
        let failed = |e: String| file_error(crate::message!("reading the model's textures"), e);
        let gpu = self.gpu.as_ref().ok_or_else(|| failed("the model is not shown yet".to_owned()))?;
        let Some(scene) = self.scene.as_mut() else { return Ok(Vec::new()) };
        let (current, painted) = (scene.current, scene.channel);
        let mut out = Vec::new();
        for part in 0..scene.mesh.parts.len() {
            let mut pictures: [Option<Vec<u8>>; 3] = [None, None, None];
            for (channel, picture) in pictures.iter_mut().enumerate() {
                // the channel painted on is the session's; the others wait in the scene
                *picture = if part == current && channel == painted {
                    let canvas = self.canvas.as_mut().ok_or_else(|| failed("the model is not shown yet".to_owned()))?;
                    canvas.render_finished(gpu, &mut self.doc);
                    Some(canvas.read_composite(gpu).map_err(|e| failed(e.to_string()))?)
                } else {
                    let stroke = scene.stroke(gpu, channel != 0);
                    // The active document owns the current part's shared layer settings;
                    // when leaving a part, choose_texture_set first returns to Color,
                    // making that parked document the other part's authority.
                    let (set, shared) = if channel == 0 {
                        (scene.sets.get_mut(part).and_then(Option::as_mut), (part == current).then_some(&self.doc))
                    } else {
                        let shared = if part == current {
                            Some(&self.doc)
                        } else {
                            scene.sets.get(part).and_then(Option::as_ref).map(|set| &set.doc)
                        };
                        (
                            scene
                                .channels
                                .get_mut(part)
                                .and_then(|pair| pair.get_mut(channel - 1))
                                .and_then(Option::as_mut),
                            shared,
                        )
                    };
                    match set {
                        Some(set) => Some(waiting_picture(gpu, set, &stroke, shared).map_err(failed)?),
                        None => None,
                    }
                };
            }
            out.push(pictures);
        }
        Ok(out)
    }
}

impl State {
    /// A composite texture's owner can have rendered in place before the next
    /// scene frame (for example a parked material tile read). Do not certify
    /// that newly written texture, nor an older copied Color mip chain, as the
    /// previous published version. This is only three cheap queries on an
    /// admitted row read; no rendering or additional all-part frame scan.
    fn model_bound_composites_current(&self, part: usize) -> bool {
        let Some(scene) = self.scene.as_deref() else { return false };
        let Some(bindings) = scene.composites_shown.get(part) else { return false };
        if !scene.albedo_part_proved(part) {
            return false;
        }
        bindings.iter().enumerate().all(|(channel, binding)| {
            let canvas = if part == scene.current && channel == scene.channel {
                self.canvas.as_deref()
            } else if channel == 0 {
                scene.sets.get(part).and_then(Option::as_ref).and_then(|set| set.canvas.as_deref())
            } else {
                scene
                    .channels
                    .get(part)
                    .and_then(|pair| pair.get(channel - 1))
                    .and_then(Option::as_ref)
                    .and_then(|set| set.canvas.as_deref())
            };
            canvas.map(ModelRenderedComposite::of) == binding.map(|b| b.source)
        })
    }

    fn active_model_thumbnail(&self, part: u32, channel: u32) -> bool {
        self.scene.as_ref().is_some_and(|scene| scene.current == part as usize && scene.channel == channel as usize)
    }

    fn model_thumbnail_idle(&self) -> bool {
        self.thumbnail_state_idle()
            && self.scene.as_ref().is_some_and(|scene| !scene.stroking && !scene.ending && scene.placing.is_none())
    }

    fn model_channel_thumbnail_source(&self, part: usize, channel: usize, id: LayerId) -> ModelChannelThumbnailSource {
        use ModelChannelThumbnailSource as Source;
        let Some(scene) = self.scene.as_ref().filter(|scene| scene.current == part) else { return Source::Missing };
        if channel > 2 || self.doc.layer(id).is_none_or(|l| l.kind == LayerKind::Group) {
            return Source::Missing;
        }
        let (doc, canvas) = if channel == scene.channel {
            (&self.doc, self.canvas.as_deref())
        } else {
            let set = if channel == 0 {
                scene.sets.get(part).and_then(Option::as_ref)
            } else {
                scene.channels.get(part).and_then(|pair| pair.get(channel - 1)).and_then(Option::as_ref)
            };
            let Some(set) = set else { return Source::Missing };
            (&set.doc, set.canvas.as_deref())
        };
        if doc.layer(id).is_none_or(|l| l.kind == LayerKind::Group) {
            return Source::Missing;
        }
        let Some(canvas) = canvas else { return Source::Pending(None) };
        let version = ModelChannelThumbnailVersion::of(canvas, id);
        if canvas.layer_put_pending(Some(id)) || canvas.relaying() || canvas.catching_up() || canvas.lays_over_frames()
        {
            Source::Pending(Some(version))
        } else {
            Source::Rendered(version)
        }
    }

    /// Take no new channel slot if absent. Only an admitted read may make a waiting canvas.
    fn model_channel_thumbnail_canvas(
        &mut self,
        part: usize,
        channel: usize,
        id: LayerId,
        make: bool,
    ) -> Option<(&Gpu, &mut Canvas, &mut Document)> {
        let gpu = self.gpu.as_ref()?;
        let scene = self.scene.as_mut().filter(|scene| scene.current == part)?;
        if channel > 2 || self.doc.layer(id).is_none_or(|l| l.kind == LayerKind::Group) {
            return None;
        }
        if channel == scene.channel {
            return Some((gpu, self.canvas.as_deref_mut()?, &mut self.doc));
        }
        let stroke = make.then(|| scene.stroke(gpu, channel != 0));
        let set = if channel == 0 {
            scene.sets.get_mut(part)?.as_mut()?
        } else {
            scene.channels.get_mut(part)?.get_mut(channel - 1)?.as_mut()?
        };
        if set.doc.layer(id).is_none_or(|l| l.kind == LayerKind::Group) {
            return None;
        }
        if let Some(stroke) = stroke {
            set_canvas(gpu, set, &stroke).ok()?;
        }
        Some((gpu, set.canvas.as_deref_mut()?, &mut set.doc))
    }
}

impl CanvasSession {
    /// The desktop material tray's three exact owners. This is a cheap, non-blocking
    /// snapshot, not a render or a readback. A queued upload is Pending until rendered.
    pub fn desktop_channel_thumbnail_sources(&self, part: u32, id: u64) -> Option<[ModelChannelThumbnailSource; 3]> {
        if self.laying_stroke() {
            return None;
        }
        let st = self.shared.try_lock()?;
        if !st.model_thumbnail_idle() || st.scene.as_ref()?.current != part as usize {
            return None;
        }
        Some(std::array::from_fn(|channel| st.model_channel_thumbnail_source(part as usize, channel, LayerId(id))))
    }

    /// Read one admitted material tile, returning the exact Canvas/layer version of its
    /// bytes. Like the ordinary layer thumbnail, both GPU read waits leave the state
    /// unlocked; a changed owner/version between its coarse and fine copy is refused.
    pub fn desktop_channel_layer_thumbnail(
        &self,
        part: u32,
        channel: u32,
        id: u64,
        max_side: u32,
        source: ModelChannelThumbnailSource,
    ) -> Option<(ModelChannelThumbnailVersion, crate::layers::ThumbnailImage)> {
        self.read_channel_layer_thumbnail(part, channel, id, max_side, Some(source), false)
    }

    /// The same actual read owner for desktop and mobile. Mobile workers may wait for the
    /// state lock as before; the desktop viewport remains non-blocking at every admission.
    fn read_channel_layer_thumbnail(
        &self,
        part: u32,
        channel: u32,
        id: u64,
        max_side: u32,
        source: Option<ModelChannelThumbnailSource>,
        blocking: bool,
    ) -> Option<(ModelChannelThumbnailVersion, crate::layers::ThumbnailImage)> {
        use ModelChannelThumbnailSource as Source;
        let lock = || if blocking { Some(self.shared.lock()) } else { self.shared.try_lock() };
        let admitted = |actual| actual != Source::Missing && source.is_none_or(|expected| actual == expected);
        if source == Some(Source::Missing) || self.laying_stroke() {
            return None;
        }
        let (part, channel, id) = (part as usize, channel as usize, LayerId(id));
        let queue = {
            let st = lock()?;
            if !st.model_thumbnail_idle() || !admitted(st.model_channel_thumbnail_source(part, channel, id)) {
                return None;
            }
            st.gpu.as_ref()?.queue.clone()
        };
        queue.catch_up();
        if self.laying_stroke() {
            return None;
        }
        let (version, first) = {
            let mut st = lock()?;
            if !st.model_thumbnail_idle() || !admitted(st.model_channel_thumbnail_source(part, channel, id)) {
                return None;
            }
            let (gpu, canvas, doc) = st.model_channel_thumbnail_canvas(part, channel, id, true)?;
            let first = canvas.start_layer_thumbnail(gpu, doc, id, max_side).ok()?;
            if canvas.layer_put_pending(Some(id))
                || canvas.relaying()
                || canvas.catching_up()
                || canvas.lays_over_frames()
            {
                return None;
            }
            (ModelChannelThumbnailVersion::of(canvas, id), first)
        };
        let thumbnail = match first {
            menrva_gpu::LayerThumbnailStep::Ready(thumbnail) => thumbnail,
            menrva_gpu::LayerThumbnailStep::Coarse { pending, mask } => {
                let coarse = pending.pixels().ok()?;
                if self.laying_stroke() {
                    return None;
                }
                let fine = {
                    let mut st = lock()?;
                    if !st.model_thumbnail_idle()
                        || st.model_channel_thumbnail_source(part, channel, id) != Source::Rendered(version)
                    {
                        return None;
                    }
                    let (gpu, canvas, _) = st.model_channel_thumbnail_canvas(part, channel, id, false)?;
                    canvas.start_layer_thumbnail_fine(gpu, id, &coarse, mask, max_side).ok()?
                };
                fine.pixels().ok()?
            }
        };
        Some((
            version,
            crate::layers::ThumbnailImage { width: thumbnail.width, height: thumbnail.height, rgba: thumbnail.rgba },
        ))
    }

    /// The mobile tray and active layer rows share the same admitted GPU read. Active
    /// rows additionally require the requested channel to be the document on the canvas.
    fn read_mobile_channel_thumbnail(
        &self,
        part: u32,
        channel: u32,
        id: u64,
        max_side: u32,
        active: bool,
    ) -> Option<(ModelChannelThumbnailVersion, crate::layers::ThumbnailImage)> {
        if channel > 2 || self.laying_stroke() {
            return None;
        }
        {
            let (st, laid) = self.shared.lock_beside_frames();
            if !laid
                || !st.model_thumbnail_idle()
                || (active && !st.active_model_thumbnail(part, channel))
                || st.model_channel_thumbnail_source(part as usize, channel as usize, LayerId(id))
                    == ModelChannelThumbnailSource::Missing
            {
                return None;
            }
        }
        // A frame may finish a pending upload before admission. Use the rendered receipt
        // actually read, and then check it again, rather than the earlier pending snapshot.
        let (version, image) = self.read_channel_layer_thumbnail(part, channel, id, max_side, None, true)?;
        self.material_thumbnail_current(part, channel, id, version, active).then_some((version, image))
    }

    /// A mobile worker's decoded bytes must still describe that exact rendered owner.
    /// A queued overwrite is Pending, even where it retains the last rendered version.
    fn material_thumbnail_current(
        &self,
        part: u32,
        channel: u32,
        id: u64,
        version: ModelChannelThumbnailVersion,
        active: bool,
    ) -> bool {
        if self.laying_stroke() {
            return false;
        }
        let st = self.shared.lock();
        st.model_thumbnail_idle()
            && (!active || st.active_model_thumbnail(part, channel))
            && st.model_channel_thumbnail_source(part as usize, channel as usize, LayerId(id))
                == ModelChannelThumbnailSource::Rendered(version)
    }
}

/// A waiting texture set's picture, drawn now (its canvas made first, drawing in `stroke`, if
/// the model hasn't been drawn since it was opened). An exact matching topology can use the
/// shared visual layer settings without switching to it, altering its document or taking steps.
fn waiting_picture(
    gpu: &Gpu,
    set: &mut TextureSet,
    stroke: &SharedStroke,
    shared: Option<&Document>,
) -> Result<Vec<u8>, String> {
    set_canvas(gpu, set, stroke)?;
    let TextureSet { canvas: Some(canvas), doc, .. } = set else { return Err("no canvas".to_owned()) };
    canvas.render_finished(gpu, doc);
    let Some(mut picture) = shared.and_then(|shared| doc.with_matching_layer_composite_settings(shared)) else {
        return canvas.read_composite(gpu).map_err(|e| e.to_string());
    };
    // As with a private-layer or background-free read, the temporary composite
    // must not replace the actual waiting channel's picture, even on read failure.
    canvas.invalidate();
    canvas.render_finished(gpu, &mut picture);
    let read = canvas.read_composite(gpu).map_err(|e| e.to_string());
    canvas.invalidate();
    canvas.render_finished(gpu, doc);
    read
}

/// Update only the actual shared compositing settings of a waiting channel's
/// matching layer owners. Unlike an export's temporary read, the viewport binds
/// the waiting canvas's own composite texture and must keep these settings adopted.
/// No layer topology, raw bytes, document steps or other panel/profile state changes.
fn follow_waiting_picture(gpu: &Gpu, set: &mut TextureSet, shared: &Document) {
    let TextureSet { canvas: Some(canvas), doc, .. } = set else { return };
    let Some(picture) = doc.with_matching_layer_composite_settings(shared) else { return };
    *doc = picture;
    canvas.invalidate();
    canvas.render_finished(gpu, doc);
}

/// Makes `set`'s canvas if it has none (with the pixels it waits with): one that takes the
/// strokes carried onto the model, drawing them in `stroke`, and goes without brush images.
fn set_canvas(gpu: &Gpu, set: &mut TextureSet, stroke: &SharedStroke) -> Result<(), String> {
    if set.canvas.is_none() {
        let mut c = Box::new(Canvas::for_drawn_strokes(gpu, &set.doc, stroke).map_err(|e| e.to_string())?);
        let (w, h) = (set.doc.width(), set.doc.height());
        // unpacked one at a time
        let mut installed = Vec::new();
        for (id, layer) in set.take_pending() {
            let model_pixels = matches!(&layer, Opened::ModelPixels(_));
            let sent = layer
                .pixels(w, h)
                .map_err(|e| e.to_string())
                .and_then(|pixels| c.upload_layer(gpu, id, &pixels).map_err(|e| e.to_string()));
            if let Err(e) = sent {
                log::error!("opening a texture set's layer: {e}");
            } else if model_pixels {
                installed.push(id);
            }
        }
        // what changes from here on isn't as the files have it (one that couldn't be read is left as
        // its file is until it is painted on)
        c.take_changed();
        c.mark_changed(installed);
        set.canvas = Some(c);
    }
    Ok(())
}

/// A texture set's canvas left waiting while another is painted: its work done, it keeps no
/// pictures to composite around and lets go of its brush images.
fn to_waiting(gpu: &Gpu, set: &mut TextureSet) {
    if let Some(canvas) = set.canvas.as_mut() {
        canvas.render(gpu, &mut set.doc, None);
        canvas.set_resident_budget(0);
        canvas.let_go_of_brush_images(gpu);
    }
}

/// A texture set's canvas becoming the session's: paged as the session's canvases are, its brush
/// images made now so the first stroke doesn't wait for them.
fn to_session(gpu: &Gpu, canvas: &mut Canvas) {
    let (w, h) = canvas.size();
    canvas.set_resident_budget(crate::layers::canvas_budget(w, h));
    canvas.prepare_brush_images(gpu);
}

/// Why a model can't be painted on, in words.
fn mesh_error_text(e: &MeshError) -> String {
    match e {
        MeshError::NoFaces => "it has no faces".to_owned(),
        MeshError::PointCloud => "it is a point cloud, with no faces to paint".to_owned(),
        MeshError::NoTextureCoordinates => "it has no texture coordinates".to_owned(),
        MeshError::TooLarge => format!("it has more than {MAX_TRIANGLES} triangles"),
        MeshError::Malformed(line) => format!("line {line} can't be read"),
        MeshError::Unreadable => "it isn't a model file that can be read".to_owned(),
    }
}

/// A model kept in `artwork.json`: its texture sets but the current one (the artwork's own
/// document), and how it was last seen.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct SavedModel {
    texture_size: u32,
    current: usize,
    /// The other texture sets' documents, by part (none in the current one's place).
    sets: Vec<Option<Document>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    orbit: Option<SavedOrbit>,
    /// The model file's kind: it is `model.<this>`.
    #[serde(default = "obj")]
    extension: String,
    #[serde(default)]
    paint_through: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    environment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exposure: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    environment_shown: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lights: Option<Vec<ModelLight>>,
    /// How the light is turned against the camera it stays with (i, j, k, real).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    light_turn: Option<[f32; 4]>,
    /// The submeshes hidden, by place.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hidden: Vec<usize>,
    /// The submeshes locked, the texture sets hidden and locked, the meshes picked, by place.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    locked: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sets_hidden: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sets_locked: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    active: Vec<usize>,
    /// Each part's roughness and metalness documents, by part, if made.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    channels: Vec<[Option<Document>; 2]>,
}

fn obj() -> String {
    "obj".to_owned()
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
struct SavedOrbit {
    target: [f32; 3],
    /// Older saves: the turn about the upright axis and the tilt (radians).
    #[serde(default)]
    yaw: f32,
    #[serde(default)]
    pitch: f32,
    /// The camera's turn (a quaternion: i, j, k, real).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rotation: Option<[f32; 4]>,
    distance: f32,
    fov_y: f32,
}

/// What a save of a model writes besides the artwork's own, read under the lock.
pub(crate) struct ModelSnapshot {
    pub(crate) saved: SavedModel,
    source: Arc<ModelSource>,
    /// The waiting texture sets' layers, by part, and the parts' channels' (part, channel 1 or 2).
    layers: Vec<(usize, Pixels)>,
    channel_layers: Vec<(usize, usize, Pixels)>,
    /// The parts' normal and occlusion maps (part, its file's name, RGBA8).
    maps: Vec<(usize, &'static str, Arc<Vec<u8>>)>,
    /// The model as last shown (premultiplied RGBA8, its size), for the gallery.
    pub(crate) picture: Option<(u32, u32, Vec<u8>)>,
}

/// What the last saves of a model wrote: a hash of each waiting texture set's layers, by part,
/// channel (0 its colour) and layer.
pub(crate) type SavedSets = HashMap<(usize, usize, LayerId), u64>;

/// Exact immutable map allocations represented by the files read or successfully written in
/// this save destination. A weak identity holds no pixel buffer alive, cannot be reused while
/// the receipt exists, and needs no full-map comparison or hash on another ordinary save.
pub(crate) type SavedSurfaceMaps = HashMap<(usize, &'static str), Weak<Vec<u8>>>;

impl Scene {
    /// Only for the model just opened from its saved artwork folder: each of these
    /// immutable maps was decoded from its exact destination file, not newly imported.
    pub(crate) fn opened_surface_map_receipts(&self) -> SavedSurfaceMaps {
        self.surface_maps
            .iter()
            .enumerate()
            .flat_map(|(part, maps)| {
                maps.iter()
                    .zip(MAP_FILES)
                    .filter_map(move |(map, name)| map.as_ref().map(|map| ((part, name), Arc::downgrade(map))))
            })
            .collect()
    }
}

/// A waiting texture set's layers' pixels: read from its canvas, those changed since they were
/// opened (the others are their files), or as opened if not drawn yet.
fn set_pixels(set: &mut TextureSet, gpu: Option<&menrva_gpu::Gpu>) -> Result<Pixels, MobileError> {
    match (set.canvas.as_mut(), gpu) {
        (Some(canvas), Some(gpu)) => {
            canvas.render(gpu, &mut set.doc, None);
            let mut pixels = Vec::new();
            // the layers with pixels (a group has none of its own)
            for id in set.doc.pixel_layer_ids() {
                if !canvas.changed().contains(&id)
                    && let Some(path) = set.files.get(&id).filter(|p| p.exists())
                {
                    pixels.push((id, Opened::File(path.clone())));
                    continue;
                }
                let rgba = canvas.read_layer(gpu, id).map_err(|e| file_error(crate::message!("reading a layer"), e))?;
                pixels.push((id, Opened::Pixels(rgba)));
            }
            Ok(pixels)
        }
        _ => Ok(set.pending_with_fill()),
    }
}

impl State {
    /// The model's part of a save, if this is a model.
    pub(crate) fn model_snapshot(&mut self) -> Result<Option<ModelSnapshot>, MobileError> {
        let (Some(scene), gpu) = (self.scene.as_mut(), self.gpu.as_ref()) else { return Ok(None) };
        let mut docs = Vec::new();
        let mut layers = Vec::new();
        for (i, set) in scene.sets.iter_mut().enumerate() {
            let Some(set) = set else {
                docs.push(None);
                continue;
            };
            let pixels = set_pixels(set, gpu)?;
            docs.push(Some(set.doc.clone()));
            layers.push((i, pixels));
        }
        // the channels (saved with the colour painted on, so none is the session's own)
        let mut channels = Vec::new();
        let mut channel_layers = Vec::new();
        for (part, pair) in scene.channels.iter_mut().enumerate() {
            let mut docs_of = [None, None];
            for (k, set) in pair.iter_mut().enumerate() {
                let Some(set) = set else { continue };
                channel_layers.push((part, k + 1, set_pixels(set, gpu)?));
                if let Some(d) = docs_of.get_mut(k) {
                    *d = Some(set.doc.clone());
                }
            }
            channels.push(docs_of);
        }
        let orbit = scene.orbit().map(|o| SavedOrbit {
            target: o.target,
            yaw: 0.0,
            pitch: 0.0,
            rotation: Some(o.rotation),
            distance: o.distance,
            fov_y: o.fov,
        });
        // The model at its last camera, square as the gallery shows a texture set, on the
        // surround. Its visibility and raw surface maps may have changed since the last
        // window frame. Capture the same look and map owners as saved below, without
        // requiring another window frame, recompositing paint, or changing the document.
        let side = THUMBNAIL_SIDE;
        let s = crate::SURROUND;
        let clear = [f64::from(s[0]), f64::from(s[1]), f64::from(s[2]), 1.0];
        if let Some(gpu) = gpu
            && scene.view.is_some()
        {
            scene.tell_view_what_shows();
            scene.tell_view_surface_maps(gpu);
            scene.resolve_albedo_frame(gpu, true);
        }
        let ready = scene.albedo_proved() && scene.environment.is_none();
        let picture = match (scene.view.as_mut().filter(|_| ready), gpu) {
            (Some(view), Some(gpu)) => view.picture(gpu, side, side, clear).ok().map(|px| (side, side, px)),
            _ => None,
        };
        Ok(Some(ModelSnapshot {
            saved: SavedModel {
                texture_size: scene.texture_size,
                current: scene.current,
                sets: docs,
                orbit,
                extension: scene.source.extension.clone(),
                paint_through: scene.paint_through,
                environment: scene.environment_name.clone(),
                exposure: (scene.exposure != 1.0).then_some(scene.exposure),
                environment_shown: (!scene.environment_shown).then_some(false),
                lights: Some(scene.lights.clone()),
                light_turn: scene.light_turn,
                hidden: places(&scene.look.hidden),
                locked: places(&scene.look.locked),
                sets_hidden: places(&scene.look.sets_hidden),
                sets_locked: places(&scene.look.sets_locked),
                active: scene.look.active.clone(),
                channels,
            },
            source: scene.source.clone(),
            layers,
            channel_layers,
            maps: scene
                .surface_maps
                .iter()
                .enumerate()
                .flat_map(|(part, maps)| {
                    maps.iter().zip(MAP_FILES).filter_map(move |(m, name)| m.as_ref().map(|m| (part, name, m.clone())))
                })
                .collect(),
            picture,
        }))
    }
}

/// Writes a model's files into its artwork folder `dir`: the model (once), and the waiting texture
/// sets' layers and surface maps that changed since the last save there.
pub(crate) fn write_model(
    saved: &mut SavedSets,
    saved_maps: &mut SavedSurfaceMaps,
    dir: &Path,
    model: &ModelSnapshot,
) -> Result<(), MobileError> {
    let file = dir.join(format!("model.{}", model.source.extension));
    if !file.exists() {
        write_atomically(&file, |p| {
            crate::storage::write(p, &model.source.bytes)
                .map_err(|e| file_error(crate::message!("saving the model"), e))
        })?;
    }
    let mtl = dir.join("model.mtl");
    if let Some(text) = model.source.mtl.as_ref()
        && !mtl.exists()
    {
        write_atomically(&mtl, |p| {
            crate::storage::write(p, text).map_err(|e| file_error(crate::message!("saving the model"), e))
        })?;
    }
    let side = model.saved.texture_size;
    // A supplied map may replace an earlier one. The exact immutable owner read
    // or written here can keep its original encoded bytes, not merely any file
    // that happens to occupy the same part's map path.
    for (part, name, rgba) in &model.maps {
        let owner = (*part, *name);
        let path = dir.join("maps").join(format!("{part}-{name}.png"));
        if saved_maps.get(&owner).is_some_and(|old| old.as_ptr() == Arc::as_ptr(rgba)) && path.is_file() {
            continue;
        }
        fs::create_dir_all(dir.join("maps")).map_err(|e| file_error(crate::message!("making the folder"), e))?;
        write_atomically(&path, |p| write_png(p, side, side, rgba, &[]))?;
        // Write_model places these files independently before the document. The
        // receipt reflects this actual successful rename even if a later write fails.
        saved_maps.insert(owner, Arc::downgrade(rgba));
    }
    let colour = model.layers.iter().map(|(part, pixels)| (*part, 0, pixels));
    let channels = model.channel_layers.iter().map(|(part, k, pixels)| (*part, *k, pixels));
    for (part, channel, pixels) in colour.chain(channels) {
        let mut folder = dir.join("sets").join(part.to_string());
        if channel > 0 {
            folder = folder.join(format!("c{channel}"));
        }
        fs::create_dir_all(&folder).map_err(|e| file_error(crate::message!("making the folder"), e))?;
        for (id, layer) in pixels {
            let path = folder.join(format!("{}.png", id.0));
            let rgba: &[u8] = match layer {
                Opened::Pixels(rgba) => rgba,
                Opened::ModelPixels(rgba) => rgba,
                // not drawn since it was opened: its file as it is, written if it isn't there
                packed => {
                    write_packed(packed, &path, side)?;
                    saved.remove(&(part, channel, *id));
                    continue;
                }
            };
            let hash = pixels_hash(rgba);
            if saved.get(&(part, channel, *id)) == Some(&hash) && path.exists() {
                continue;
            }
            write_atomically(&path, |p| write_png(p, side, side, rgba, &[]))?;
            saved.insert((part, channel, *id), hash);
        }
        // layer files the set no longer has
        if let Ok(entries) = fs::read_dir(&folder) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !pixels.iter().any(|(id, _)| path == folder.join(format!("{}.png", id.0))) {
                    let _ = fs::remove_file(path);
                }
            }
        }
    }
    saved.retain(|(part, channel, id), _| {
        let has = |px: &Pixels| px.iter().any(|(i, _)| i == id);
        if *channel == 0 {
            model.layers.iter().any(|(p, px)| p == part && has(px))
        } else {
            model.channel_layers.iter().any(|(p, k, px)| p == part && k == channel && has(px))
        }
    });
    Ok(())
}

/// Writes a layer still packed as the texture set's layer file `to`, `side` square: its file as it
/// is, or made whole where it isn't that size (a layer's file may leave out what is clear, and
/// earlier versions read a texture set's whole only).
fn write_packed(layer: &Opened, to: &Path, side: u32) -> Result<(), MobileError> {
    let bytes = match layer {
        Opened::File(from) if from == to => return Ok(()),
        Opened::File(from) => fs::read(from).map_err(|e| file_error(crate::message!("reading a layer"), e))?,
        Opened::Png(bytes) => bytes.clone(),
        Opened::Pixels(rgba) => return write_atomically(to, |p| write_png(p, side, side, rgba, &[])),
        Opened::ModelPixels(rgba) => return write_atomically(to, |p| write_png(p, side, side, rgba, &[])),
    };
    if crate::project::png_size(&bytes) == Some((side, side)) {
        if fs::read(to).ok().as_ref() == Some(&bytes) {
            return Ok(());
        }
        return write_atomically(to, |p| {
            crate::storage::write(p, &bytes).map_err(|e| file_error(crate::message!("writing a layer"), e))
        });
    }
    match crate::project::layer_png(&bytes, side, side) {
        Ok(rgba) => write_atomically(to, |p| write_png(p, side, side, &rgba, &[])),
        // a damaged file stays what it is, not a clear layer in its place
        Err(e) => {
            log::error!("{}: {e}", to.display());
            write_atomically(to, |p| {
                crate::storage::write(p, &bytes).map_err(|e| file_error(crate::message!("writing a layer"), e))
            })
        }
    }
}

/// The names of a part's normal and occlusion maps' files in the artwork's `maps` folder
/// (`<part>-<name>.png`).
const MAP_FILES: [&str; 2] = ["normal", "occlusion"];

/// The texture set of document `doc` saved in `folder` (each layer `<id>.png`; one with no file is
/// empty), its files read as they are, to be unpacked one at a time as they go to the GPU.
fn read_set(folder: &Path, doc: Document) -> TextureSet {
    let file = |id: LayerId| folder.join(format!("{}.png", id.0));
    let files: HashMap<LayerId, PathBuf> =
        doc.layers().iter().map(|l| (l.id, file(l.id))).filter(|(_, path)| path.exists()).collect();
    let layers = doc.layers().iter().filter_map(|l| Some((l.id, Opened::File(files.get(&l.id)?.clone()))));
    let mut pending: Pixels = layers.collect();
    // held now: the folder may move before the model is drawn
    crate::project::hold_files(&mut pending);
    TextureSet { files, ..TextureSet::opened(doc, pending) }
}

/// The model saved in the artwork folder `dir`, as `saved` describes it.
pub(crate) fn open_saved_model(dir: &Path, saved: &SavedModel) -> Result<Scene, MobileError> {
    let extension = extension_of(&format!("model.{}", saved.extension));
    let bytes = fs::read(dir.join(format!("model.{extension}")))
        .map_err(|e| file_error(crate::message!("opening the model"), e))?;
    let mtl = fs::read_to_string(dir.join("model.mtl")).ok();
    let mesh = read_model(&bytes, &extension, mtl.as_deref())
        .map_err(|e| file_error(crate::message!("opening the model"), mesh_error_text(&e)))?;
    let side = saved.texture_size.clamp(64, MOST_TEXTURE_SIZE);
    let waiting = saved
        .sets
        .iter()
        .enumerate()
        .map(|(part, doc)| {
            let doc = doc.as_ref()?.clone().repaired();
            if (doc.width(), doc.height()) != (side, side) {
                return None;
            }
            Some(read_set(&dir.join("sets").join(part.to_string()), doc))
        })
        .collect();
    let channels = saved
        .channels
        .iter()
        .enumerate()
        .map(|(part, pair)| {
            let mut out: [Option<TextureSet>; 2] = [None, None];
            for (k, doc) in pair.iter().enumerate() {
                let Some(doc) =
                    doc.as_ref().map(|d| d.clone().repaired()).filter(|d| (d.width(), d.height()) == (side, side))
                else {
                    continue;
                };
                let folder = dir.join("sets").join(part.to_string()).join(format!("c{}", k + 1));
                if let Some(slot) = out.get_mut(k) {
                    *slot = Some(read_set(&folder, doc));
                }
            }
            out
        })
        .collect();
    let mut scene = Scene::new(mesh, ModelSource { bytes, extension, mtl }, side, saved.current, waiting);
    scene.paint_through = saved.paint_through;
    scene.environment_name = saved.environment.clone();
    scene.exposure = saved.exposure.filter(|e| e.is_finite()).map_or(1.0, |e| e.clamp(0.0, MOST_EXPOSURE));
    scene.environment_shown = saved.environment_shown.unwrap_or(true);
    if let Some(lights) = &saved.lights {
        scene.lights = lights.iter().take(MOST_LIGHTS).map(|l| l.sane()).collect();
    }
    scene.light_turn = saved.light_turn.and_then(unit_turn);
    let (meshes, sets) = (scene.mesh.submeshes.len(), scene.mesh.parts.len());
    let flags = |places: &[usize], count: usize| (0..count).map(|i| places.contains(&i)).collect();
    let in_set = |i: &usize| scene.set_of(*i) == Some(saved.current.min(sets.saturating_sub(1)));
    scene.look = MeshLook {
        hidden: flags(&saved.hidden, meshes),
        locked: flags(&saved.locked, meshes),
        sets_hidden: flags(&saved.sets_hidden, sets),
        sets_locked: flags(&saved.sets_locked, sets),
        active: saved.active.iter().copied().filter(in_set).collect(),
    };
    scene.channels = channels;
    scene.surface_maps = (0..scene.mesh.parts.len())
        .map(|part| {
            MAP_FILES.map(|name| {
                let path = dir.join("maps").join(format!("{part}-{name}.png"));
                path.exists().then(|| read_png(&path, side, side).ok()).flatten().map(Arc::new)
            })
        })
        .collect();
    scene.orbit = saved.orbit.map(|o| Orbit {
        target: o.target,
        rotation: o.rotation.unwrap_or_else(|| Orbit::rotation_of(o.yaw, o.pitch)),
        distance: o.distance,
        fov: o.fov_y,
    });
    Ok(scene)
}

impl Scene {
    /// What part `part`'s `channel` (1 roughness, 2 metalness) starts as, where the model's
    /// material brings no image for it: the material's value, else the plain one.
    fn channel_value(&self, part: usize, channel: usize) -> f32 {
        let (_, roughness, metallic) = self.mesh.surface(part);
        if channel == 1 { roughness } else { metallic }
    }

    /// Whether the model brings an image for each part's colour: a USDZ's packed one, or one
    /// picked or zipped with it, that its material maps.
    fn brings_colour(&self) -> Vec<bool> {
        let zip =
            (self.source.extension == "usdz").then(|| menrva_engine::zip::ZipReader::new(&self.source.bytes)).flatten();
        let found = |path: &str| match &zip {
            Some(zip) => packed_name(zip, path).is_some(),
            None => companion(&self.picked, path).is_some(),
        };
        let material = |p: &menrva_engine::mesh::Part| self.mesh.materials.iter().find(|m| m.name == p.material);
        self.mesh.parts.iter().map(|p| material(p).and_then(|m| m.color_map.as_deref()).is_some_and(found)).collect()
    }

    /// Retire a linked record only when none of its actual canvas owners can undo or redo
    /// the step any more. A part's history never competes with another part's drawing.
    /// This part-local pass is bounded by the retained history of its three canvases
    /// (one original step belongs to at most one record), not by total model stroke count.
    fn prune_joint_steps(&mut self, part: usize, active: Option<&Canvas>) {
        let Some(joints) = self.joint_steps.get_mut(&part) else { return };
        let (current, channel) = (self.current, self.channel);
        let sets = &self.sets;
        let channels = &self.channels;
        let owner = |k: usize| {
            if (part, k) == (current, channel) {
                active
            } else if k == 0 {
                sets.get(part).and_then(Option::as_ref).and_then(|set| set.canvas.as_deref())
            } else {
                channels
                    .get(part)
                    .and_then(|pair| pair.get(k - 1))
                    .and_then(Option::as_ref)
                    .and_then(|set| set.canvas.as_deref())
            }
        };
        joints.retain(|joint| {
            joint
                .steps
                .iter()
                .enumerate()
                .any(|(k, step)| step.is_some_and(|step| owner(k).is_some_and(|canvas| step.kept_by(canvas))))
        });
        if joints.is_empty() {
            self.joint_steps.remove(&part);
        }
    }

    /// A dormant texture canvas still owns its own native history.
    /// Saved-selection deletion receipts must not be evicted leaving
    /// undoable placeholders in a different retained texture.
    pub(crate) fn saved_selection_canvas(&self, id: u64) -> Option<&Canvas> {
        self.sets
            .iter()
            .chain(self.channels.iter().flatten())
            .filter_map(Option::as_ref)
            .filter_map(|set| set.canvas.as_deref())
            .find(|canvas| canvas.id() == id)
    }

    pub(crate) fn saved_selection_canvas_mut(&mut self, id: u64) -> Option<&mut Canvas> {
        self.sets
            .iter_mut()
            .chain(self.channels.iter_mut().flatten())
            .filter_map(Option::as_mut)
            .filter_map(|set| set.canvas.as_deref_mut())
            .find(|canvas| canvas.id() == id)
    }

    /// Where part `part`'s `channel` document waits (0 colour, 1 roughness, 2 metalness).
    fn slot(&mut self, part: usize, channel: usize) -> Option<&mut Option<TextureSet>> {
        if channel == 0 {
            return self.sets.get_mut(part);
        }
        let count = self.mesh.parts.len();
        if self.channels.len() < count {
            self.channels.resize_with(count, || [None, None]);
        }
        self.channels.get_mut(part).and_then(|c| c.get_mut(channel - 1))
    }
}

/// `set`'s document made to have `structure`'s layers (their ids, order and settings, with its
/// own pixels): layers new to it start empty, and its document steps go if the topology changed.
/// Same-topology compositing changes invalidate the picture without retiring its history.
fn follow_layers(set: &mut TextureSet, structure: &Document, choices: Option<&LayerPanelChoices>) {
    let ids = |d: &Document| d.layers().iter().map(|l| (l.id, l.kind, l.parent)).collect::<Vec<_>>();
    let changed = ids(&set.doc) != ids(structure);
    let had: Vec<LayerId> = set.doc.layers().iter().map(|l| l.id).collect();
    let side = set.doc.width();
    let mut doc = Document::from_layers(side, side, structure.layers().to_vec(), structure.current());
    // The receiver owns its sample encoding, just as it owns its pixels.
    // Following another channel's layer topology is neither a profile
    // assignment nor a conversion. In particular, a scalar tile must not
    // inherit Color's ICC, or silently reset Color's own profile on return.
    doc.assign_profile(set.doc.profile, set.doc.icc.clone());
    doc.background_visible = false;
    // no id handed out in any channel handed out again: a layer new here is clear, or holds what
    // this channel's own steps left on it (undone away and back on the other channel)
    doc.keep_ids_from(structure);
    doc.keep_ids_from(&set.doc);
    if let Some(choices) = choices {
        doc.restore_layer_panel_choices(choices);
    }
    // The waiting canvas can have no caches around its current layer. Its existing
    // composite is then reused unless explicitly dirtied, even though the new
    // document has different layer settings. Compare the final solo owner too.
    let picture_changed = changed
        || set.doc.solo != doc.solo
        || set.doc.background_visible != doc.background_visible
        || set.doc.layers().iter().zip(doc.layers()).any(|(a, b)| {
            a.visible != b.visible
                || a.opacity != b.opacity
                || a.blend != b.blend
                || a.clipped != b.clipped
                || a.filter != b.filter
        });
    set.doc = doc;
    if changed {
        set.pending.retain(|(id, _)| had.contains(id) && structure.layer(*id).is_some());
    }
    if let Some(canvas) = set.canvas.as_mut() {
        if changed {
            // its strokes' steps stay, to be undone with the colour's
            canvas.forget_document_steps();
        }
        if picture_changed {
            canvas.invalidate();
        }
    }
}

impl State {
    /// Paints on `channel` of the current part from now on: its document and canvas become the
    /// session's, with the layers of the document painted on until now.
    pub(crate) fn choose_channel(&mut self, channel: usize) {
        self.choose_channel_with_panel_choices(channel, None);
    }

    /// The same actual channel switch, optionally carrying the layer panel's exact saved owners
    /// for a temporary save snapshot. Ordinary interactive channel changes retain their existing
    /// Paint fallback/selection rules.
    fn choose_channel_with_panel_choices(&mut self, channel: usize, choices: Option<&LayerPanelChoices>) {
        if channel > 2
            || self.scene.as_ref().is_none_or(|s| s.channel == channel)
            || (choices.is_none() && self.placing_model_picture())
        {
            return;
        }
        if self.scene_shown() {
            self.scene_stroke_cancel();
        } else {
            self.finish_stroke();
        }
        self.settle();
        let side = self.doc.width();
        let Some(scene) = self.scene.as_mut() else { return };
        let (part, from) = (scene.current, scene.channel);
        let mut old = TextureSet {
            canvas: self.canvas.take(),
            ..TextureSet::opened(
                std::mem::replace(&mut self.doc, Document::new(1, 1)),
                std::mem::take(&mut self.pending_pixels),
            )
        };
        if let Some(gpu) = self.gpu.as_ref() {
            to_waiting(gpu, &mut old);
        }
        let structure = old.doc.clone();
        if let Some(slot) = scene.slot(part, from) {
            *slot = Some(old);
        }
        let value = scene.channel_value(part, channel);
        let mut new = scene
            .slot(part, channel)
            .and_then(Option::take)
            .unwrap_or_else(|| TextureSet::filled(side, &structure, opaque([value; 3])));
        follow_layers(&mut new, &structure, choices);
        self.pending_pixels = new.take_pending();
        self.doc = new.doc;
        self.canvas = new.canvas;
        if let (Some(gpu), Some(canvas)) = (self.gpu.as_ref(), self.canvas.as_mut()) {
            to_session(gpu, canvas);
        }
        scene.channel = channel;
        self.ensure_canvas();
    }

    /// Chooses a tile (`Some` channel) under the current layer, or the layer's own row, as an
    /// undo step: one left in the canvas of the channel painted until now and one in the
    /// chosen channel's (one step when the channel stays the same).
    pub(crate) fn choose_tile(&mut self, tile: Option<usize>) {
        let Some(scene) = self.scene.as_ref() else { return };
        if scene.placing.is_some() {
            return;
        }
        let to = match tile {
            Some(c) if c <= 2 => (c, true),
            Some(_) => return,
            None => (0, false),
        };
        let (from, part) = ((scene.channel, scene.tile_chosen), scene.current);
        if from == to {
            return;
        }
        let name = if to.1 { TILE_CHOSEN } else { ROW_CHOSEN };
        let mut steps = [None; 3];
        if from.0 == to.0 {
            if self.scene_shown() {
                self.scene_stroke_cancel();
            } else {
                self.finish_stroke();
            }
            self.settle();
        } else {
            self.choose_channel(to.0);
            // the step in the channel left, waiting now
            let set = self.scene.as_mut().and_then(|s| s.slot(part, from.0)).and_then(Option::as_mut);
            if let (Some(gpu), Some(set)) = (self.gpu.as_ref(), set)
                && let Some(c) = set.canvas.as_mut()
            {
                c.record_outside_change(name);
                c.render(gpu, &mut set.doc, None);
                if let Some(s) = steps.get_mut(from.0) {
                    *s = c.undo_step();
                }
            }
        }
        if let Some(c) = self.canvas.as_mut() {
            c.record_outside_change(name);
            self.flush();
            if let Some(s) = steps.get_mut(to.0) {
                *s = self.canvas.as_deref().and_then(Canvas::undo_step);
            }
        }
        let Some(scene) = self.scene.as_mut() else { return };
        scene.tile_chosen = to.1;
        if steps.iter().any(Option::is_some) {
            if scene.tile_steps.len() >= MOST_CHOICE_STEPS {
                scene.tile_steps.remove(0);
            }
            scene.tile_steps.push(TileStep { part, from, to, steps });
        }
        self.revision += 1;
    }

    /// After an undo or redo (`before`: the session canvas's next undo and redo steps before
    /// it), a tile's choice undone or redone chooses again what was chosen before or after it:
    /// its channel painted, and its step in that channel's canvas taken with it.
    pub(crate) fn follow_tile_step(&mut self, before: (Option<u64>, Option<u64>)) {
        let Some((step, undone)) = self.canvas.as_ref().and_then(|c| stepped(before, c)) else { return };
        let Some(scene) = self.scene.as_ref() else { return };
        let (part, channel) = (scene.current, scene.channel);
        let found = scene.tile_steps.iter().rev().find(|t| t.part == part && t.steps.get(channel) == Some(&Some(step)));
        let Some(&TileStep { from, to, steps, .. }) = found else { return };
        let chosen = if undone { from } else { to };
        let follow = |c: &mut Canvas, want: Option<u64>| {
            let next = if undone { c.undo_step() } else { c.redo_step() };
            if want.is_some() && next == want {
                if undone {
                    c.undo();
                } else {
                    c.redo();
                }
            }
        };
        // the other channel it was made between: chosen again, or its step taken where it waits
        if let Some(other) = [from.0, to.0].into_iter().find(|&c| c != channel) {
            let want = steps.get(other).copied().flatten();
            if chosen.0 == other {
                self.choose_channel(other);
                if let Some(c) = self.canvas.as_mut() {
                    follow(c, want);
                    self.flush();
                }
            } else {
                let set = self.scene.as_mut().and_then(|s| s.slot(part, other)).and_then(Option::as_mut);
                if let (Some(gpu), Some(set)) = (self.gpu.as_ref(), set)
                    && let Some(c) = set.canvas.as_mut()
                {
                    follow(c, want);
                    c.render(gpu, &mut set.doc, None);
                }
            }
        }
        if let Some(scene) = self.scene.as_mut() {
            scene.tile_chosen = chosen.1;
        }
    }

    /// After an undo or redo (`before`: the session canvas's next undo and redo steps before it),
    /// a hide, lock or pick undone or redone puts the model's look back.
    pub(crate) fn follow_look_step(&mut self, before: (Option<u64>, Option<u64>)) {
        let Some((step, undone)) = self.canvas.as_ref().and_then(|c| stepped(before, c)) else { return };
        let Some(scene) = self.scene.as_mut() else { return };
        let (part, channel) = (scene.current, scene.channel);
        let found = scene.look_steps.iter().rev().find(|t| t.part == part && t.channel == channel && t.step == step);
        if let Some(found) = found {
            scene.look = if undone { found.before.clone() } else { found.after.clone() };
        }
    }

    /// The eyedropper on a shown model: the window as it shows round (`x`, `y`), and the colour
    /// painted there, in the channel being painted, on whichever texture set is under the point.
    pub(crate) fn scene_pick(&mut self, x: f32, y: f32, side: u32) -> Option<crate::pick::Pick> {
        let size = self.window_size;
        let s = crate::SURROUND;
        let clear = [f64::from(s[0]), f64::from(s[1]), f64::from(s[2]), 1.0];
        let revision = self.revision;
        let gpu = self.gpu.as_ref()?;
        let scene = self.scene.as_mut()?;
        if scene.environment.is_some() {
            return None;
        }
        let orbit = scene.orbit()?;
        let hit = scene.surface_at(x, y, size);
        // the window drawn once for all the moves of one pick
        let stale = scene.seen.as_ref().is_none_or(|f| f.size != size || f.orbit != orbit || f.revision != revision);
        if stale {
            scene.view.as_ref()?;
            scene.resolve_albedo_frame(gpu, true);
            if !scene.albedo_proved() || scene.environment.is_some() {
                return None;
            }
            // The CPU hit above already uses the current look. A visibility edit, undo
            // or surface-map replacement may have requested a frame that has not drawn
            // yet. Synchronize these owners before certifying the picture at this revision,
            // not on cache hits.
            scene.tell_view_what_shows();
            scene.tell_view_surface_maps(gpu);
            let view = scene.view.as_mut()?;
            let pixels = view.picture(gpu, size.0, size.1, clear).ok()?;
            scene.seen = Some(SeenFrame { size, orbit, revision, pixels });
        }
        let pixels = scene.seen.as_ref().map(|f| window_round(&f.pixels, size, (x, y), side))?;
        let channel = scene.channel;
        let current = scene.current;
        let rgb = hit.and_then(|hit| {
            let (tx, ty) = texel_of(hit.uv, scene.texture_size);
            let canvas = if hit.part == current {
                self.canvas.as_mut()
            } else {
                scene.slot(hit.part, channel)?.as_mut().and_then(|s| s.canvas.as_mut())
            }?;
            let [r, g, b, _] = canvas.read_composite_pixel(gpu, tx, ty)?;
            Some(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b))
        });
        Some(crate::pick::Pick { rgb, side, pixels, from_layer: false })
    }

    /// A tool that works on the texture, not through the camera (a transform, Liquify, Clone), is
    /// opening: a shown model gives way to its texture, flat, until the tool ends.
    pub(crate) fn scene_flat_for_tool(&mut self) {
        if !self.scene_shown() {
            return;
        }
        self.scene_stroke_cancel();
        if let Some(scene) = self.scene.as_mut() {
            scene.flat = true;
            scene.flat_for_tool = true;
        }
        self.view = Some(self.fitted_view());
    }

    /// The tool that had the texture shown flat has ended: the model shows again.
    pub(crate) fn scene_back_from_tool(&mut self) {
        if let Some(scene) = self.scene.as_mut().filter(|s| s.flat_for_tool) {
            self.painted_cursor.forget();
            scene.flat = false;
            scene.flat_for_tool = false;
        }
    }

    pub(crate) fn placing_model_picture(&self) -> bool {
        self.scene.as_ref().is_some_and(|scene| scene.placing.is_some())
    }

    /// Whether a picture is being placed on the model, and whether window point `at` is on it.
    pub(crate) fn scene_picture_under(&self, at: (f32, f32)) -> Option<bool> {
        let placing = self.scene.as_ref()?.placing.as_ref()?;
        Some(placing.place.holds([at.0, at.1]))
    }

    /// Carries the picture at its current pose. Preview does not block;
    /// an explicit Keep may wait. True only for proved current pixels.
    fn carry_picture(&mut self, keep: bool) -> bool {
        if !self.scene.as_ref().and_then(|s| s.placing.as_ref()).is_some_and(|p| p.owner.current(self)) {
            return false;
        }
        let size = self.window_size;
        let (Some(gpu), Some(scene), Some(canvas)) = (self.gpu.as_ref(), self.scene.as_mut(), self.canvas.as_mut())
        else {
            return false;
        };
        scene.tell_view_what_takes_paint();
        let (part, through) = (scene.current, scene.paint_through);
        let (Some(placing), Some(view)) = (scene.placing.as_mut(), scene.view.as_mut()) else { return false };
        let now = (placing.place, view.orbit);
        if placing.carried == Some(now) && placing.pending.is_none() {
            return true;
        }
        if let Some((pose, pending)) = placing.pending.take()
            && pose == now
        {
            let result =
                if keep { pending.finish(gpu).map(|()| menrva_gpu::ProductionPoll::Proven) } else { pending.poll(gpu) };
            match result {
                Ok(menrva_gpu::ProductionPoll::Proven) => {
                    placing.carried = Some(now);
                    placing.failed = None;
                    return true;
                }
                Ok(menrva_gpu::ProductionPoll::Pending(pending)) => {
                    placing.pending = Some((pose, pending));
                    self.needs_frame = true;
                    return false;
                }
                Err(e) => {
                    log::warn!("projected picture was not proved: {e}");
                    let retry = keep || placing.failed != Some(now);
                    placing.failed = Some(now);
                    if !retry {
                        return false;
                    }
                }
            }
        }
        // A different pose retires the old receipt, including in-flight
        // generations. The actual producer submissions remain ordered,
        // and no late callback can certify the next pose.
        placing.carried = None;
        if placing.failed != Some(now) {
            placing.failed = None;
        }
        if !placing.place.representable(placing.size) {
            return false;
        }
        view.paint_through = through;
        view.within = canvas.selection_view().cloned();
        let mut encoder =
            gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("picture on the model") });
        if !view.encode_picture_checked(
            gpu,
            &mut encoder,
            part,
            &placing.view,
            placing.place.to_picture(placing.size),
            size.0,
            size.1,
            canvas.stroke_target(),
        ) {
            return false;
        }
        #[cfg(test)]
        if scene.refuse_picture_projection {
            gpu.refuse_work(true);
        }
        let result = if keep {
            gpu.submit_proved(encoder).map(|()| menrva_gpu::ProductionPoll::Proven)
        } else {
            gpu.submit_pending_proof(encoder).map(menrva_gpu::ProductionPoll::Pending)
        };
        #[cfg(test)]
        if scene.refuse_picture_projection {
            gpu.refuse_work(false);
        }
        match result {
            Ok(menrva_gpu::ProductionPoll::Proven) => {
                placing.carried = Some(now);
                placing.failed = None;
                canvas.stroke_drawn(IRect::from_size(view.texture_size(), view.texture_size()));
                true
            }
            Ok(menrva_gpu::ProductionPoll::Pending(pending)) => {
                // The GPU can show this speculative preview in order,
                // but it cannot be kept as an artwork change until its
                // independent exact receipt has been proved.
                placing.pending = Some((now, pending));
                canvas.stroke_drawn(IRect::from_size(view.texture_size(), view.texture_size()));
                self.needs_frame = true;
                false
            }
            Err(e) => {
                placing.failed = Some(now);
                log::warn!("could not start or prove picture projection: {e}");
                false
            }
        }
    }

    /// The documents holding the artwork's layers, each once: the canvas's, or on a model its
    /// texture sets' colours in order, whichever is painted on.
    pub(crate) fn colour_docs(&self) -> Vec<&Document> {
        let Some(scene) = self.scene.as_ref() else { return vec![&self.doc] };
        let own = (scene.channel == 0).then_some(scene.current);
        let waiting = scene.sets.iter().map(|set| set.as_ref().map(|s| &s.doc));
        waiting.enumerate().filter_map(|(i, doc)| if Some(i) == own { Some(&self.doc) } else { doc }).collect()
    }

    /// The selection as fills take it: on a model, kept to the meshes picked.
    pub(crate) fn reach_selection(&mut self) -> Option<menrva_engine::selection::Mask> {
        let selection = self.selection.clone();
        let Some(reach) = self.scene.as_deref_mut().and_then(Scene::reach) else { return selection };
        let Some(mut within) = selection else { return Some(reach) };
        for (c, r) in within.data.iter_mut().zip(&reach.data) {
            *c = ((u16::from(*c) * u16::from(*r) + 127) / 255) as u8;
        }
        Some(within)
    }

    /// An adjustment opens: on a model with meshes picked, it keeps to them, as it does to a
    /// selection, until [`State::scene_selection_back`].
    pub(crate) fn scene_selection_for_adjustment(&mut self) {
        if self.scene.as_deref_mut().and_then(Scene::reach).is_none() {
            return;
        }
        let narrowed = self.reach_selection();
        let held = self.selection.clone();
        if let Some(scene) = self.scene.as_mut() {
            scene.held_selection = Some(held);
        }
        if let (Some(canvas), Some(gpu), Some(mask)) = (self.canvas.as_mut(), self.gpu.as_ref(), narrowed.as_ref()) {
            canvas.set_selection(gpu, Some(&mask.data));
        }
    }

    /// The adjustment has ended: the selection is what it was.
    pub(crate) fn scene_selection_back(&mut self) {
        let Some(held) = self.scene.as_mut().and_then(|s| s.held_selection.take()) else { return };
        self.flush();
        self.selection = held;
        self.feather_base = None;
        if let (Some(canvas), Some(gpu)) = (self.canvas.as_mut(), self.gpu.as_ref()) {
            canvas.set_selection(gpu, self.selection.as_ref().map(|m| m.data.as_slice()));
        }
    }

    /// How the selection shows on the model from now on, if there is one.
    pub(crate) fn scene_selection_look(&mut self, look: Option<menrva_gpu::SelectionLook>) {
        let mask = self.canvas.as_deref().and_then(Canvas::selection_view).cloned();
        let Some(scene) = self.scene.as_mut() else { return };
        let part = scene.current;
        let Some(view) = scene.view.as_mut() else { return };
        view.selection = mask.zip(look).map(|(mask, look)| ShownSelection { mask, part, look });
    }

    /// The window polygon `window` carried onto the texture set painted on, as a selection: its
    /// surfaces under it nearest the camera, or with X-Ray all of them.
    pub(crate) fn scene_mask(&mut self, window: &[Vec2]) -> Option<menrva_engine::selection::Mask> {
        let size = self.window_size;
        let shape = menrva_engine::selection::Mask::polygon(size.0, size.1, window);
        let x_ray = self.x_ray;
        let gpu = self.gpu.as_ref()?;
        let scene = self.scene.as_mut()?;
        scene.tell_view_what_takes_paint();
        let (part, side) = (scene.current, scene.texture_size);
        let view = scene.view.as_mut()?;
        let through = std::mem::replace(&mut view.paint_through, x_ray);
        let data = view.project_coverage(gpu, part, &shape.data, size.0, size.1);
        view.paint_through = through;
        match data {
            Ok(data) => Some(menrva_engine::selection::Mask { width: side, height: side, data }),
            Err(e) => {
                log::error!("a selection on the model: {e}");
                None
            }
        }
    }

    /// Why a stroke on the model can't land, if it can't.
    pub(crate) fn scene_blocked(&self) -> Option<crate::layers::Blocked> {
        self.scene.as_deref().filter(|_| self.scene_shown()).and_then(Scene::why_blocked)
    }

    /// The texel of the texture set painted on under window point (`x`, `y`), on a shown model:
    /// none off the model, or on another texture set's surface.
    pub(crate) fn scene_texel(&self, x: f32, y: f32) -> Option<(u32, u32)> {
        let scene = self.scene.as_ref()?;
        let hit = scene.surface_at(x, y, self.window_size)?;
        (hit.part == scene.current).then(|| texel_of(hit.uv, scene.texture_size))
    }

    /// Runs `f` with the colour of the current part as the session's document (as saves need),
    /// the channel painted on and its valid layer-panel owners put back after. Both temporary
    /// switches carry the original choices: the snapshot can return an error or no snapshot,
    /// and neither is an interactive channel change.
    pub(crate) fn with_colour<T>(&mut self, f: impl FnOnce(&mut State) -> T) -> T {
        let channel = self.scene.as_ref().map_or(0, |s| s.channel);
        if channel == 0 {
            return f(self);
        }
        let choices = self.doc.layer_panel_choices();
        self.choose_channel_with_panel_choices(0, Some(&choices));
        let out = f(self);
        self.choose_channel_with_panel_choices(channel, Some(&choices));
        out
    }

    /// A failed save must restore dirty IDs to the canvas that provided its snapshot,
    /// never another channel or texture part that happens to have equal layer IDs.
    /// The canvas may have moved from the session to a waiting model slot during publication.
    pub(crate) fn restore_save_changed(&mut self, owner: u64, changed: Vec<LayerId>) {
        if changed.is_empty() {
            return;
        }
        if let Some(canvas) = self.canvas.as_mut().filter(|c| c.id() == owner) {
            canvas.mark_changed(changed);
            return;
        }
        if let Some(scene) = self.scene.as_mut()
            && let Some(canvas) = scene
                .sets
                .iter_mut()
                .chain(scene.channels.iter_mut().flatten())
                .flatten()
                .filter_map(|set| set.canvas.as_mut())
                .find(|canvas| canvas.id() == owner)
        {
            canvas.mark_changed(changed);
        }
        // A retired canvas is not a certificate for a replacement's pixels.
    }

    /// Exact currently admitted base-color texture, independent of the camera.
    /// A study cannot switch channels, select another set, or settle a live stroke.
    pub(crate) fn scientific_albedo_set(&self) -> Result<u32, crate::ScientificSnapshotError> {
        use crate::ScientificSnapshotError as E;
        let scene = self.scene.as_ref().ok_or(E::Unavailable)?;
        if scene.channel != 0 {
            return Err(E::ModelColorOnly);
        }
        if scene.stroking
            || scene.placing.is_some()
            || scene.flat_for_tool
            || self.stroke.is_some()
            || !self.held_pen.is_empty()
            || self.adjusting
            || self.transform.is_some()
            || self.shape.is_some()
            || self.filling.is_some()
        {
            return Err(E::Changed);
        }
        u32::try_from(scene.current).map_err(|_| E::Unavailable)
    }

    /// Whether a model is shown (and strokes and gestures go to it), not a flat canvas: a model
    /// open and not showing its 2D texture.
    pub(crate) fn scene_shown(&self) -> bool {
        self.scene.as_ref().is_some_and(|s| !s.flat)
    }

    /// Makes texture set `index` the current one: the session's document and canvas.
    pub(crate) fn choose_texture_set(&mut self, index: usize) {
        #[cfg(test)]
        let forced = self.scene.as_ref().is_some_and(|s| s.force_stale_picture_part);
        #[cfg(not(test))]
        let forced = false;
        if self.scene.as_ref().is_none_or(|s| index == s.current || index >= s.sets.len())
            || (!forced && self.placing_model_picture())
        {
            return;
        }
        let edits = self.edits();
        self.choose_channel(0);
        self.scene_stroke_cancel();
        self.settle();
        let Some(scene) = self.scene.as_mut() else { return };
        // opened on its colour, no tile chosen
        scene.tile_chosen = false;
        let Some(mut set) = scene.sets.get_mut(index).and_then(Option::take) else { return };
        let mut pending = std::mem::replace(&mut self.pending_pixels, set.take_pending());
        // the next save writes each set's layers where the other's files are: none is left to be
        // read from there after
        crate::project::hold_files(&mut pending);
        crate::project::hold_files(&mut self.pending_pixels);
        let mut old = TextureSet {
            canvas: std::mem::replace(&mut self.canvas, set.canvas),
            ..TextureSet::opened(std::mem::replace(&mut self.doc, set.doc), pending)
        };
        if let Some(gpu) = self.gpu.as_ref() {
            to_waiting(gpu, &mut old);
            if let Some(canvas) = self.canvas.as_mut() {
                to_session(gpu, canvas);
            }
        }
        if let Some(slot) = scene.sets.get_mut(scene.current) {
            *slot = Some(old);
        }
        scene.current = index;
        // meshes picked together share a texture set
        scene.look.active.clear();
        self.ensure_canvas();
        // the artwork's own layer files hold the set painted on until now, its layers under the same
        // ids: the next save reads all of this one's, those not painted on since they were last
        // saved too, or they would be opened again as the other set's
        if let Some(canvas) = self.canvas.as_mut() {
            canvas.mark_changed(self.doc.pixel_layer_ids());
        }
        // and there is something to save, whatever steps this set's own canvas has counted (neither
        // count ever goes down: what was noted by one of the other set isn't taken for this one's)
        self.revision += edits.saturating_sub(self.edits()) + 1;
    }

    /// A stroke begins on the model: built in window pixels, drawn on the screen's canvas and
    /// carried onto the current texture set's layer.
    pub(crate) fn scene_stroke_begin(&mut self, pointer: PointerKind, samples: &[PenSample]) {
        if self.scene.as_ref().is_some_and(|s| s.stroking && s.ending) {
            self.carry_stroke();
            if self.scene.as_ref().is_some_and(|s| s.stroking && s.ending) {
                return;
            }
        }
        let current = self.doc.current();
        if self.doc.unseen(current).is_some()
            || self
                .doc
                .layer(current)
                .is_none_or(|l| self.doc.is_locked(l.id) || l.kind == LayerKind::Group || l.text.is_some())
        {
            return;
        }
        let tool = if pointer == PointerKind::StylusEraser { ToolKind::Erase } else { self.tool };
        if self.scene.as_ref().is_some_and(|s| s.why_blocked().is_some() || s.placing.is_some()) {
            return;
        }
        // the brush shows as big as on the texture fitted to the window
        let size = self.window_size;
        let zoom = View::fit((self.doc.width(), self.doc.height()), size).zoom();
        let (brush, mut style, diameter) = self.stroke_brush_scaled(tool, current, zoom);
        let diameter = diameter * zoom;
        let stroke_number = self.strokes.wrapping_add(1);
        let seed = stroke_number.wrapping_mul(0x9e37_79b9);
        let builder =
            StrokeBuilder::with_seed(brush.clone(), diameter, pointer.into(), seed).with_input(self.input.clone());
        // (its samples in window pixels)
        let mut builder = self.pressing.applied(builder.scaled(zoom).seen_at(1.0), self.display_scale);
        // a brush engine's, drawn by it (on the screen's canvas, where it gets its tips)
        let engine = self.hooks.clone().filter(|_| brush.engine.is_some()).map(|hooks| {
            let starting = crate::plugin_brushes::Starting {
                colour: self.color,
                secondary: self.secondary,
                diameter,
                start_diameter: brush.diameter(crate::starting_sliders_of(&brush, tool).size),
                opacity: self.sliders(tool).opacity.clamp(0.0, 1.0),
                tool: match tool.stroke_tool() {
                    StrokeTool::Erase => 1,
                    StrokeTool::Smudge => 2,
                    _ => 0,
                },
                pointer: match pointer {
                    PointerKind::Finger => 0,
                    PointerKind::Mouse => 2,
                    _ => 1,
                },
                seed,
                under_at: None,
                turn: 0.0,
                // (its canvas is the window's own pixels)
                seen_at: Some(1.0 / self.display_scale),
            };
            (hooks, starting)
        });
        let (Some(gpu), Some(scene)) = (self.gpu.as_ref(), self.scene.as_mut()) else { return };
        // A previous stroke's queued cancellation must not run after
        // the next external projection. Usually it was already retired
        // at cancel time; also check this part's actual parked owners
        // before any new Color or shared material target can be written.
        #[cfg(test)]
        let former = scene.former_deferred_drawn_cancel;
        #[cfg(not(test))]
        let former = false;
        if !former {
            let mut ready = self.canvas.as_mut().is_none_or(|c| c.settle_drawn_cancel(gpu, &mut self.doc));
            let colour = scene.sets.get_mut(scene.current).and_then(Option::as_mut);
            let materials = scene.channels.get_mut(scene.current).into_iter().flatten().filter_map(Option::as_mut);
            for set in colour.into_iter().chain(materials) {
                if let Some(canvas) = set.canvas.as_mut() {
                    ready &= canvas.settle_drawn_cancel(gpu, &mut set.doc);
                }
            }
            if !ready
                || self.doc.current() != current
                || self.doc.unseen(current).is_some()
                || self
                    .doc
                    .layer(current)
                    .is_none_or(|l| self.doc.is_locked(l.id) || l.kind == LayerKind::Group || l.text.is_some())
            {
                return;
            }
        }
        // the screen's canvas, the window's size
        let stale = scene.screen.as_ref().is_none_or(|(d, _)| (d.width(), d.height()) != size);
        if stale {
            let doc = Document::new(size.0.max(1), size.1.max(1));
            match Canvas::new(gpu, &doc) {
                Ok(c) => scene.screen = Some((doc, Box::new(c))),
                Err(e) => return log::error!("3D stroke canvas: {e}"),
            }
        }
        // a grain fixed to the canvas is read along the model's three axes (moving grain stays in
        // the stamps drawn on the screen), and shows in the colour's coverage alone
        let laid = style.in_place();
        // A laid stroke works on the screen with its own brush images;
        // the projected fixed grain is never bound to its Laid target.
        let grain = if laid {
            None
        } else {
            match stroke_grain(gpu, scene, &brush, style.grain_scale) {
                Ok(grain) => grain,
                // A requested, admitted projection which could not be
                // proved is not a plain brush or the last brush's grain.
                Err(e) => return log::warn!("projected grain was not proved: {e}"),
            }
        };
        let mut canvas_style = style;
        if grain.is_some() {
            canvas_style.grain = Some(0);
            canvas_style.grain_mode = menrva_engine::brush::GrainMode::Texturized;
        } else if canvas_style.grain_mode == menrva_engine::brush::GrainMode::Texturized {
            canvas_style.grain = None;
        }
        // a stroke changing what's under it works on the layer as the camera sees it, there
        scene.laying = None;
        if laid {
            let Some(canvas) = self.canvas.as_mut() else { return };
            canvas.render(gpu, &mut self.doc, None);
            let Some(layer) = canvas.layer_view(current) else { return };
            let Some(seen) = scene.see_layer(gpu, layer, size) else { return };
            scene.laying = Some(seen);
            canvas_style = StrokeStyle::new(StrokeTool::Laid, [0.0; 3], 1.0);
        }
        if self.canvas.as_ref().is_none_or(|c| !c.admits_drawn_stroke_begin(current, None)) {
            return;
        }
        if !laid && !prepare_material_strokes(gpu, scene, &self.doc, &brush, canvas_style, current) {
            self.crop_edit.failure.get_or_insert_with(|| {
                crate::tr("The model stroke could not start because its material channels are unavailable.").to_owned()
            });
            return;
        }
        let Some((screen_doc, screen)) = scene.screen.as_mut() else { return };
        // the screen's canvas holds its own copies of the brush's shape and grain
        screen.use_sources(gpu, &mut style, &brush);
        if let Some((hooks, starting)) = engine
            && let Some(o) = crate::plugin_brushes::engine_stroke(
                &hooks,
                &brush,
                style.tool,
                starting,
                (false, false),
                screen,
                gpu,
                false,
            )
        {
            style = o.style;
            builder = builder.with_engine(Box::new(o.first));
        }
        let stamps = builder.add(&window_samples(samples));
        screen.begin_stroke(screen_doc.current(), style);
        screen.add_stamps(&stamps);
        scene.bounds = bounds_of(&stamps);
        scene.material_preview = None;
        scene.carried_at = None;
        scene.pending_color = None;
        scene.color_recovering = false;
        if let Some(view) = scene.view.as_mut() {
            view.invalidate_carried_stroke();
        }
        scene.stroking = true;
        scene.ending = false;
        if let Some(canvas) = self.canvas.as_mut() {
            canvas.begin_drawn_stroke(current, canvas_style);
            if let Some(grain) = grain.as_ref().filter(|_| !laid) {
                canvas.set_stroke_grain(&gpu.device, grain);
            }
        }
        // An unavailable laid baseline has returned before this point.
        // Preserve the same seed on success, but count only a begun stroke.
        self.strokes = stroke_number;
        self.info.strokes = self.info.strokes.saturating_add(1);
        self.stroke = Some(Box::new(builder));
        self.painted_cursor.note(self);
    }

    pub(crate) fn scene_stroke_add(&mut self, samples: &[PenSample], last: bool) {
        if last {
            self.painted_cursor.forget();
        }
        let Some(builder) = self.stroke.as_mut() else { return };
        let stamps = builder.add(&window_samples(samples));
        let drawn = builder.stamp_count();
        let all = if last { self.stroke.take().map(|mut b| b.finish()) } else { None };
        let Some(scene) = self.scene.as_mut() else { return };
        scene.bounds = scene.bounds.union(bounds_of(&stamps));
        if let Some((_, screen)) = scene.screen.as_mut() {
            screen.add_stamps(&stamps);
            if let Some(all) = all {
                scene.bounds = scene.bounds.union(bounds_of(&all));
                // a smudge has already changed what's under it: only the rest of it goes on
                if screen.stroke_tool() == Some(StrokeTool::Smudge) {
                    screen.add_stamps(all.get(drawn..).unwrap_or(&[]));
                } else {
                    screen.replace_stamps(&all);
                }
            }
        }
        if last {
            // carried on at once and kept, so undo sees it as soon as the pen lifts
            scene.ending = true;
            self.carry_stroke();
        } else {
            self.painted_cursor.note(self);
        }
    }

    pub(crate) fn scene_stroke_cancel(&mut self) {
        // A gesture cancel is not an instruction to end the independent
        // picture tool's exact open placement stroke.
        if self.scene.as_ref().and_then(|s| s.placing.as_ref()).is_some_and(|p| p.owner.current(self))
            && self.scene.as_ref().is_some_and(|s| !s.stroking)
        {
            return;
        }
        self.painted_cursor.forget();
        self.stroke = None;
        let Some(scene) = self.scene.as_mut() else { return };
        let projected = scene.stroking;
        #[cfg(test)]
        let drain = projected && !scene.former_deferred_drawn_cancel;
        #[cfg(not(test))]
        let drain = projected;
        let gpu = self.gpu.as_ref().filter(|_| drain);
        scene.stroking = false;
        scene.ending = false;
        scene.laying = None;
        scene.material_preview = None;
        scene.pending_color = None;
        scene.carried_at = None;
        scene.color_recovering = false;
        if let Some(view) = scene.view.as_mut() {
            view.invalidate_carried_stroke();
        }
        if let Some((_, screen)) = scene.screen.as_mut() {
            // Screen stamps themselves are queued; their next render
            // orders the cancel before any new stamps are projected.
            screen.cancel_stroke();
        }
        if let Some(paint) = scene.material_paint.take()
            && let Some(channels) = scene.channels.get_mut(scene.current)
        {
            for (p, slot) in paint.iter().zip(channels.iter_mut()) {
                if let Some(set) = slot.as_mut()
                    && let Some(canvas) = set.canvas.as_mut().filter(|c| Some(c.id()) == p.owner)
                {
                    canvas.cancel_stroke();
                    if let Some(gpu) = gpu {
                        canvas.settle_drawn_cancel(gpu, &mut set.doc);
                    }
                }
            }
        }
        if let Some(canvas) = self.canvas.as_mut() {
            canvas.cancel_stroke();
            if let Some(gpu) = gpu {
                canvas.settle_drawn_cancel(gpu, &mut self.doc);
            }
        }
    }

    /// One finger dragged by (`dx`, `dy`) window pixels: the model turns under it.
    pub(crate) fn scene_turn(&mut self, dx: f32, dy: f32) -> bool {
        let size = self.window_size;
        let side = size.0.min(size.1).max(1) as f32;
        let Some(view) = self.scene.as_mut().and_then(|s| s.view.as_mut()) else { return false };
        let mut next = view.orbit;
        let length = (dx * dx + dy * dy).sqrt();
        next.turn(dx, dy, length / side * TURN_PER_SIDE);
        if next == view.orbit || !usable_model_camera(&next, size) {
            return false;
        }
        view.orbit = next;
        true
    }

    /// Two fingers: pinching brings the model nearer, moving them moves it across the screen.
    pub(crate) fn scene_gesture(&mut self, pan: Vec2, scale: f32) -> bool {
        // A malformed pan must not leave a half-applied zoom or poison the
        // saved camera. An invalid scale still leaves an ordinary pan usable.
        if !pan.is_finite() {
            return false;
        }
        let size = self.window_size;
        let side = size.0.min(size.1).max(1) as f32;
        let Some(scene) = self.scene.as_mut() else { return false };
        let Some(view) = scene.view.as_mut() else { return false };
        let mut next = view.orbit;
        if scale.is_finite() && scale > 0.0 {
            let unit = view.framing_unit();
            next.distance = (next.distance / scale).clamp(NEAREST * unit, FARTHEST * unit);
        }
        // the target moves in the screen's plane, as far as the fingers did at its distance
        if pan != Vec2::ZERO {
            let per_pixel = 2.0 * next.distance * (next.fov / 2.0).tan() / side;
            let (right, up) = (next.right(), next.up());
            for k in 0..3 {
                if let (Some(t), Some(r), Some(u)) = (next.target.get_mut(k), right.get(k), up.get(k)) {
                    *t += (-pan.x * r + pan.y * u) * per_pixel;
                }
            }
        }
        if next == view.orbit || !usable_model_camera(&next, size) {
            return false;
        }
        view.orbit = next;
        true
    }

    /// Carries the stroke drawn on the screen so far onto the current texture set; once the pen
    /// has lifted, the stroke ends there. Not before the model has been drawn once.
    fn carry_stroke(&mut self) {
        let size = self.window_size;
        let (Some(gpu), Some(scene)) = (self.gpu.as_ref(), self.scene.as_mut()) else { return };
        if !scene.stroking {
            return;
        }
        let Some(canvas) = self.canvas.as_mut() else { return };
        #[cfg(test)]
        let former_preview = scene.former_unproved_material_preview;
        #[cfg(not(test))]
        let former_preview = false;
        if scene.ending {
            // Final production gets new independent whole-role receipts.
            // Old asynchronous preview commands remain ordered in the
            // queue, but cannot authorize a consumer after this point.
            scene.material_preview = None;
        } else if scene.material_preview.is_some() {
            match carry_material_preview(gpu, scene, canvas, self.doc.current(), size, None) {
                MaterialPreviewStatus::Done | MaterialPreviewStatus::NewLanding => {}
                MaterialPreviewStatus::Waiting(again) => {
                    self.needs_frame |= again;
                    return;
                }
                MaterialPreviewStatus::LostOwner => {
                    self.scene_stroke_cancel();
                    self.crop_edit.failure.get_or_insert_with(|| {
                        crate::tr("The model stroke could not be kept because its projection did not complete.")
                            .to_owned()
                    });
                    return;
                }
            }
        }
        let parts = match prepare_color_carry(gpu, scene, canvas, size) {
            ColorCarryStatus::Ready { parts, again } => {
                self.needs_frame |= again;
                parts
            }
            ColorCarryStatus::Waiting => {
                self.needs_frame = true;
                return;
            }
            ColorCarryStatus::Refused { retry, terminal } => {
                if scene.ending || terminal {
                    // Never leave a refused final projection available
                    // for a later generic layer command to commit.
                    self.scene_stroke_cancel();
                    self.crop_edit.failure.get_or_insert_with(|| {
                        crate::tr("The model stroke could not be kept because its projection did not complete.")
                            .to_owned()
                    });
                } else {
                    self.needs_frame |= retry;
                }
                return;
            }
        };
        if parts.is_empty() && !scene.ending {
            return;
        }
        if !scene.ending && !former_preview {
            let dirty = parts.iter().fold(IRect::EMPTY, |all, part| all.union(*part));
            match carry_material_preview(gpu, scene, canvas, self.doc.current(), size, Some(dirty)) {
                MaterialPreviewStatus::Done => {}
                MaterialPreviewStatus::Waiting(again) => self.needs_frame |= again,
                MaterialPreviewStatus::NewLanding => self.needs_frame = true,
                MaterialPreviewStatus::LostOwner => {
                    self.scene_stroke_cancel();
                    self.crop_edit.failure.get_or_insert_with(|| {
                        crate::tr("The model stroke could not be kept because its projection did not complete.")
                            .to_owned()
                    });
                }
            }
            return;
        }
        #[cfg(test)]
        let former = scene.former_unproved_material_final;
        #[cfg(not(test))]
        let former = false;
        let prepared = scene.ending && !former;
        let restore = if prepared {
            match prove_final_materials(gpu, scene, canvas, self.doc.current()) {
                Some(restore) => restore,
                None => {
                    // No linked channel has kept its stroke yet. A
                    // proved earlier role is only speculative, too.
                    self.scene_stroke_cancel();
                    self.crop_edit.failure.get_or_insert_with(|| {
                        crate::tr("The model stroke could not be kept because its projection did not complete.")
                            .to_owned()
                    });
                    return;
                }
            }
        } else {
            None
        };
        let (Some((screen_doc, screen)), Some(view)) = (scene.screen.as_mut(), scene.view.as_mut()) else { return };
        let together = |parts: &[IRect]| parts.iter().fold(IRect::EMPTY, |all, part| all.union(*part));
        // as the pen lifts, where the stroke really reached in the texture (the colour, roughness
        // and metalness the same): each canvas's undo step keeps only that, not all the texels
        // whose triangles lie under it on the screen (every one of them, where faces share a
        // texture)
        let cumulative = view.carried_parts_shared();
        let reach = together(&cumulative);
        let within = if scene.ending { view.footprint(gpu, canvas.stroke_view(), reach) } else { None };
        // Name the actual screen tool, even when its texture projection uses Laid.
        let stroke_name = crate::stroke_step_name(screen.stroke_tool(), false);
        // each canvas's step made as the pen lifts, to be undone and redone together
        let made = |c: &mut Canvas, doc: &mut Document| {
            let before = c.steps_made();
            match &within {
                Some(rects) => c.end_stroke_within(rects.clone()),
                None => c.end_stroke(),
            }
            c.render(gpu, doc, None);
            if c.steps_made() <= before {
                return None;
            }
            c.name_stroke_step(c.strokes_ended(), stroke_name);
            c.undo_step().map(|made| JointChannelStep { canvas: c.id(), made })
        };
        // the roughness and metalness take the colour's coverage as it is now, one after the
        // other through the stroke texture they share: each drawn there, then shown (or kept)
        let part = scene.current;
        let mut steps = [None, None, None];
        if let Some((paint, channels)) = scene.material_paint.zip(scene.channels.get_mut(part)) {
            for (k, ((look, set), step)) in
                paint.iter().zip(channels.iter_mut()).zip(steps.iter_mut().skip(1)).enumerate()
            {
                let Some(set) = set.as_mut() else { continue };
                let Some(target) = set.canvas.as_mut() else { continue };
                let source =
                    linked_material_source(scene.material_sources.get(k).and_then(Option::as_ref), look.source)
                        .flatten();
                let look = menrva_gpu::MaterialLook {
                    amount: look.amount,
                    source,
                    tile: look.tile,
                    follows_camera: look.follows_camera,
                };
                // the texture they share holds the other's stroke but where this one's is drawn: all of
                // it as it is kept (or a filter layer reads round each pixel), else all that is
                // composited now
                let whole = scene.ending || target.spreads_changes(&set.doc);
                let parts = if whole {
                    cumulative.clone()
                } else {
                    Arc::new(vec![together(&parts).union(target.waiting_to_composite())])
                };
                if !prepared {
                    // Exact former preview/final route for native
                    // comparison. Normal preview and publication both
                    // take their independently proved role outputs.
                    let mut encoder = gpu
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("3D material") });
                    let (coverage, into) = (canvas.stroke_view(), target.stroke_target());
                    view.carry_material(gpu, &mut encoder, part, k, coverage, &look, into, &parts, whole);
                    #[cfg(test)]
                    let refuse = if scene.ending {
                        scene.refuse_final_material == Some(k)
                    } else {
                        scene.refuse_preview_material == Some(k)
                    };
                    #[cfg(test)]
                    if refuse {
                        gpu.refuse_work(true);
                    }
                    gpu.queue.submit([encoder.finish()]);
                    #[cfg(test)]
                    if refuse {
                        gpu.refuse_work(false);
                    }
                }
                target.stroke_drawn_in(&parts);
                if scene.ending {
                    *step = made(target, &mut set.doc);
                    if k == 0
                        && let Some(shared) = restore.as_ref()
                        && !target.draw_strokes_in(gpu, shared)
                    {
                        log::warn!("final material target still has queued work");
                    }
                } else {
                    target.render(gpu, &mut set.doc, None);
                }
            }
        }
        if scene.ending {
            // the colour last: its stroke is what the others were drawn from
            steps[0] = made(canvas, &mut self.doc);
            let joint = scene.material_paint.take().is_some() && steps.iter().flatten().count() > 1;
            screen.cancel_stroke();
            screen.render(gpu, screen_doc, None);
            scene.stroking = false;
            scene.ending = false;
            scene.laying = None;
            scene.material_preview = None;
            scene.pending_color = None;
            scene.carried_at = None;
            scene.color_recovering = false;
            // The real canvases have committed/trimmed their steps. Do not evict a different
            // part or a step retained only in a material channel (including redo).
            scene.prune_joint_steps(part, Some(canvas));
            if joint {
                scene.joint_steps.entry(part).or_default().push(JointStep { steps });
            }
        }
    }

    /// After an undo or redo (`before`: the session canvas's next undo and redo steps before
    /// it), the rest of a stroke that painted every channel follows: the step it made in each
    /// other channel is undone or redone too, if that is that channel's next step.
    pub(crate) fn follow_joint_step(&mut self, before: (Option<u64>, Option<u64>)) {
        let Some(active) = self.canvas.as_deref() else { return };
        let Some((step, undone)) = stepped(before, active) else { return };
        let (Some(gpu), Some(scene)) = (self.gpu.as_ref(), self.scene.as_mut()) else { return };
        let (part, channel) = (scene.current, scene.channel);
        let joint = scene.joint_steps.get(&part).and_then(|joints| {
            joints
                .iter()
                .find(|j| j.steps.get(channel).copied().flatten().is_some_and(|want| want.matches(active, step)))
                .copied()
        });
        if let Some(joint) = joint {
            for (k, want) in joint.steps.iter().enumerate() {
                let Some(want) = *want else { continue };
                if k == channel {
                    continue;
                }
                let Some(set) = scene.slot(part, k).and_then(Option::as_mut) else { continue };
                let Some(c) = set.canvas.as_mut() else { continue };
                if want.canvas != c.id() {
                    continue; // a replacement canvas cannot inherit the old step number
                }
                if undone && c.undo_step() == Some(want.made) {
                    c.undo();
                } else if !undone && c.redo_step() == Some(want.made) {
                    c.redo();
                } else {
                    continue;
                }
                c.render(gpu, &mut set.doc, None);
            }
        }
        scene.prune_joint_steps(part, Some(active));
    }

    /// Draws a frame of the model into `target` (the window's size): the stroke carried onto it,
    /// the current texture set composited, the model drawn with each set showing.
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) fn render_scene(
        &mut self,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        size: (u32, u32),
        convert: Option<[[f32; 3]; 3]>,
    ) {
        self.scene_frame(Some(target), format, size, convert);
    }

    /// Brings the model up to date with its textures and draws it into `target` if there is one.
    fn scene_frame(
        &mut self,
        target: Option<&wgpu::TextureView>,
        format: wgpu::TextureFormat,
        size: (u32, u32),
        convert: Option<[[f32; 3]; 3]>,
    ) {
        {
            let (Some(gpu), Some(scene)) = (self.gpu.as_ref(), self.scene.as_mut()) else { return };
            if scene.view.is_none() {
                let mut view = MeshView::new(gpu, &scene.mesh, scene.texture_size, format);
                if let Some(orbit) = scene.orbit.take() {
                    view.orbit = orbit;
                }
                // the surround behind the model until an environment comes
                view.show_environment(gpu, false);
                scene.view = Some(view);
                // A newly made renderer has its own default list. Bind the
                // authored list (which may have come from a file or a
                // pre-view edit) once, and thereafter on effective edits.
                scene.tell_view_point_lights();
                // A new view has no resident Color or scalar map bindings.
                Arc::make_mut(&mut scene.composites_shown).fill([None; 3]);
                scene.pending_albedo = None;
                scene.albedo_uncertain.fill(false);
                scene.albedo_failures = 0;
                scene.environment_retry = false;
                scene.surface_uploaded.clear();
                scene.surface_shown = false;
            }
            // Only a new ordinary call after the prior retry sequence
            // stopped can reopen its small retry allowance.
            if scene.pending_albedo.is_none() {
                scene.albedo_failures = 0;
            }
            scene.resolve_albedo_frame(gpu, target.is_none());
            // the waiting texture sets' canvases (and channels), with the pixels they opened with,
            // drawing in the stroke textures of their kind
            let unmade = |s: &Option<TextureSet>| s.as_ref().is_some_and(|s| s.canvas.is_none());
            let colour = scene.sets.iter().any(unmade).then(|| scene.stroke(gpu, false));
            let material = scene.channels.iter().flatten().any(unmade).then(|| scene.stroke(gpu, true));
            let linked = scene.stroking && scene.material_paint.is_some();
            let colours = scene.sets.iter_mut().flatten().map(|s| (s, &colour));
            let channels = scene.channels.iter_mut().flatten().flatten().map(|s| (s, &material));
            for (set, stroke) in colours.chain(channels) {
                if let (None, Some(stroke)) = (set.canvas.as_ref(), stroke) {
                    if let Err(e) = set_canvas(gpu, set, stroke) {
                        log::error!("a texture set's canvas: {e}");
                    }
                    if let TextureSet { canvas: Some(c), doc, .. } = set {
                        c.render(gpu, doc, None);
                    }
                } else if let TextureSet { canvas: Some(c), doc, .. } = set
                    && c.layer_put_pending(None)
                    && !(linked && c.has_stroke())
                {
                    // An active linked material canvas may only consume
                    // its own proved shared-target preview. An explicit
                    // texture replacement on another waiting owner must reach its
                    // real composite and layer version even if no channel tile is chosen.
                    c.render(gpu, doc, None);
                }
            }
        }
        self.carry_stroke();
        self.carry_picture(false);
        let grid = self.surround_grid(Vec2::ZERO);
        let (Some(gpu), Some(scene)) = (self.gpu.as_ref(), self.scene.as_mut()) else { return };
        // A newly selected environment is admitted only when its own
        // prefilter passes have run. On refusal keep the previous look
        // and request just one automatic frame for the pending source.
        self.needs_frame |= scene.prepare_environment(gpu);
        if let Some(view) = scene.view.as_mut() {
            view.show_environment(gpu, scene.lit && scene.environment_shown);
            view.set_exposure(scene.exposure);
        }
        if let Some(canvas) = self.canvas.as_mut() {
            canvas.render(gpu, &mut self.doc, None);
            // the session's canvas draws its strokes in the texture its kind shares, as the others
            let stroke = scene.stroke(gpu, scene.channel != 0);
            canvas.draw_strokes_in(gpu, &stroke);
        }
        // The active canvas has rendered (including a queued undo or a live
        // opacity drag). Its document is the current part's shared authority.
        // Other parts' parked Color documents own their matching layer settings.
        // The retained channel views and albedo mip inputs must reflect these
        // settings before the model binds them, not just after a channel switch.
        if scene.channel != 0
            && let Some(set) = scene.sets.get_mut(scene.current).and_then(Option::as_mut)
        {
            follow_waiting_picture(gpu, set, &self.doc);
        }
        let linked = scene.stroking && scene.channel == 0 && scene.material_paint.is_some();
        for (part, pair) in scene.channels.iter_mut().enumerate() {
            let shared = if part == scene.current {
                Some(&self.doc)
            } else {
                scene.sets.get(part).and_then(Option::as_ref).map(|set| &set.doc)
            };
            if let Some(shared) = shared {
                for (k, slot) in pair.iter_mut().enumerate() {
                    if (part, k + 1) != (scene.current, scene.channel)
                        && let Some(set) = slot.as_mut()
                        && !(linked && part == scene.current && set.canvas.as_ref().is_some_and(|c| c.has_stroke()))
                    {
                        // Layer-picture changes on a live linked role
                        // are not permission to composite the other role's
                        // shared target. Adopt after its stroke retires.
                        follow_waiting_picture(gpu, set, shared);
                    }
                }
            }
        }
        scene.tell_view_what_shows();
        scene.tell_view_surface_maps(gpu);
        let Some(view) = scene.view.as_mut() else { return };
        view.set_convert(convert);
        view.set_grid(Some(grid));
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("3D view") });
        // each set's texture, its smaller levels made again when its picture has changed (the
        // current part's colour is the session's own unless a channel is painted on)
        let painting_colour = scene.channel == 0;
        // A newly changed source may supersede unfinished work without a
        // pen-thread wait. Re-encode every still unproved current source
        // from the last confirmed prefix, not just the new delta. Keep
        // unchanged pending batches intact, with one retained marker receipt.
        let new_albedo = scene.pending_albedo.as_ref().is_none_or(|pending| {
            scene.sets.iter().enumerate().any(|(i, set)| {
                let canvas = if i == scene.current && painting_colour {
                    self.canvas.as_ref()
                } else {
                    set.as_ref().and_then(|s| s.canvas.as_ref())
                };
                canvas.is_some_and(|c| {
                    let key = ModelCompositeBinding::of(c, i == scene.current);
                    match pending.binding(i) {
                        Some(queued) => queued != key,
                        None => {
                            scene.albedo_uncertain.get(i).copied().unwrap_or(true)
                                || scene.composites_shown.get(i).is_none_or(|row| row[0] != Some(key))
                        }
                    }
                })
            })
        });
        let mut albedo_updates = Vec::new();
        if new_albedo {
            let earlier = scene.pending_albedo.take();
            for (i, set) in scene.sets.iter().enumerate() {
                let canvas = if i == scene.current && painting_colour {
                    self.canvas.as_ref()
                } else {
                    set.as_ref().and_then(|s| s.canvas.as_ref())
                };
                let Some(c) = canvas else { continue };
                let key = ModelCompositeBinding::of(c, i == scene.current);
                let (Some(filtered), Some(uncertain_slot)) =
                    (scene.composites_shown.get(i).map(|row| row[0]), scene.albedo_uncertain.get_mut(i))
                else {
                    continue;
                };
                let uncertain = *uncertain_slot;
                if filtered == Some(key) && !uncertain {
                    continue;
                }
                let queued = earlier.as_ref().and_then(|p| p.update(i));
                let changed = filtered
                    .filter(|old| can_reuse_albedo_prefix(*old, key, uncertain, queued))
                    .and_then(|old| c.composited_since(old.source.redraws));
                #[cfg(test)]
                if changed.is_some() {
                    scene.albedo_frame_work.1 += 1;
                } else {
                    scene.albedo_frame_work.2 += 1;
                }
                view.set_albedo_filtered(gpu, &mut encoder, i, c.composite_view(), changed.as_deref());
                *uncertain_slot = true;
                albedo_updates.push(AlbedoUpdate { part: i, binding: key, retains_prefix: changed.is_some() });
            }
        }
        // each set's roughness and metalness, as painted
        for part in 0..scene.mesh.parts.len() {
            for k in 1..=2usize {
                let session_own = part == scene.current && scene.channel == k;
                let canvas = if session_own {
                    self.canvas.as_deref()
                } else {
                    scene
                        .channels
                        .get(part)
                        .and_then(|c| c.get(k - 1))
                        .and_then(|s| s.as_ref())
                        .and_then(|s| s.canvas.as_deref())
                };
                let key = canvas.map(|c| ModelCompositeBinding::of(c, session_own));
                if scene.composites_shown.get(part).and_then(|row| row.get(k)).is_some_and(|old| *old != key) {
                    view.set_channel_view(gpu, part, k, canvas.map(Canvas::composite_view));
                    if let Some(slot) =
                        Arc::make_mut(&mut scene.composites_shown).get_mut(part).and_then(|row| row.get_mut(k))
                    {
                        *slot = key;
                    }
                }
            }
        }
        #[cfg(test)]
        if scene.former_point_light_frame_list {
            // The former unconditional frame path, for exact raster and work
            // comparison on the same already-created renderer.
            scene.point_light_work.0 += 1;
            scene.point_light_work.1 += scene.lights.len();
            scene.point_light_work.2 += usize::from(!scene.lights.is_empty());
            view.lights = scene.lights.iter().map(|l| l.to_gpu()).collect();
        }
        view.light_turn = scene.light_turn.unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let s = crate::SURROUND;
        let clear = [f64::from(s[0]), f64::from(s[1]), f64::from(s[2]), 1.0];
        let turn = scene.light_turn;
        let studio = scene.studio_open.then(|| {
            *scene.studio.get_or_insert_with(|| {
                let first = view.studio_orbit();
                Orbit { rotation: turn.unwrap_or(first.rotation), ..first }
            })
        });
        let Some(target) = target else {
            scene.submit_albedo_frame(gpu, encoder, albedo_updates, true);
            return;
        };
        match studio {
            Some(orbit) => view.render_studio(gpu, &mut encoder, target, size.0, size.1, clear, orbit),
            None => view.render(gpu, &mut encoder, target, size.0, size.1, clear),
        }
        scene.submit_albedo_frame(gpu, encoder, albedo_updates, false);
        // One unresolved batch requests another nonblocking frame. A
        // sustained refusal cannot keep an otherwise idle window spinning.
        self.needs_frame |= scene.pending_albedo.is_some() && scene.albedo_failures < 2;
        let Some(view) = scene.view.as_mut() else { return };
        // frosted panels over the model: it drawn again, small, and blurred under each
        let glass = !self.backdrops.is_empty() || !self.backdrop_windows.is_empty();
        if let Some(canvas) = self.canvas.as_mut().filter(|_| glass) {
            let backdrop = menrva_gpu::Backdrop {
                regions: &self.backdrops,
                windows: &self.backdrop_windows,
                sigma: crate::BACKDROP_SIGMA_PT * self.display_scale,
                window_sigma: crate::WINDOW_SIGMA_PT * self.display_scale,
            };
            canvas.frost_over(gpu, target, format, size, s, backdrop, &mut |encoder, small, (w, h)| match studio {
                Some(orbit) => view.render_studio(gpu, encoder, small, w, h, clear, orbit),
                None => view.render(gpu, encoder, small, w, h, clear),
            });
        }
    }
}

/// Prepare all required linked material roles before opening or counting
/// the screen or Color stroke. New canvases remain local candidates
/// until even the second role has been admitted; an existing waiting
/// owner with unavailable pixels is not a new, blank role. No previous
/// open role may be implicitly ended by the preparation.
fn prepare_material_strokes(
    gpu: &Gpu,
    scene: &mut Scene,
    structure: &Document,
    brush: &menrva_engine::brush::Brush,
    style: StrokeStyle,
    layer: LayerId,
) -> bool {
    if scene.material_paint.is_some() {
        return false;
    }
    if scene.channel != 0 {
        return true;
    }
    let (part, side) = (scene.current, scene.texture_size);
    let values = [scene.channel_value(part, 1), scene.channel_value(part, 2)];
    let sources = [&brush.roughness, &brush.metallic];
    let keys = sources.map(crate::studio::source_key);
    let amounts = [brush.setting("roughness_amount"), brush.setting("metallic_amount")].map(|v| v.clamp(0.0, 1.0));
    let scales = [brush.setting("roughness_scale"), brush.setting("metallic_scale")];
    let follows_camera = brush.setting("grain_follows_camera") >= 0.5;
    let mut paint = [(amounts[0], scales[0]), (amounts[1], scales[1])].map(|(amount, scale)| MaterialPaint {
        owner: None,
        amount,
        tile: (scale * MAX_GRAIN_SCALE).max(4.0),
        source: None,
        follows_camera,
    });
    // Retain the former lazy channel-table initialization, even where
    // both ordinary plain default roles are intentionally omitted.
    if scene.slot(part, 1).is_none() {
        return false;
    }
    let Some(channels) = scene.channels.get_mut(part) else { return false };
    let into_base = layer == base_layer() && structure.layer(layer).is_some();
    let wanted = [
        (channels[0].is_some(), keys[0], amounts[0], values[0]),
        (channels[1].is_some(), keys[1], amounts[1], values[1]),
    ]
    .map(|(exists, key, amount, value)| {
        exists || !(into_base && key.is_none() && style.tool == StrokeTool::Paint && same_texel(amount, value))
    });
    if !wanted.iter().any(|v| *v) {
        scene.material_paint = Some(paint);
        return true;
    }
    // A waiting persisted set whose canvas has not loaded is not
    // replaceable by a new blank candidate. Let the ordinary frame
    // loading path settle it; the user's next stroke can retry.
    if channels.iter().flatten().any(|s| s.canvas.is_none()) {
        return false;
    }
    let mut staged_sources: [Option<ModelMaterialSource>; 2] = [None, None];
    let mut serial = scene.material_source_serial;
    for k in 0..2 {
        let (Some(&needed), Some(&source), Some(&key), Some(material), Some(staged_source), Some(cached)) = (
            wanted.get(k),
            sources.get(k),
            keys.get(k),
            paint.get_mut(k),
            staged_sources.get_mut(k),
            scene.material_sources.get(k),
        ) else {
            return false;
        };
        let Some(key) = key.filter(|_| needed) else { continue };
        if let Some(cached) = cached.as_ref().filter(|s| s.matches(source, key)) {
            material.source = Some(cached.receipt);
            continue;
        }
        let Some(next) = serial.checked_add(1) else { return false };
        let stock;
        let (owner, pixels): (MaterialImageOwner, &[u8]) = if let Some(image) = source.source.as_ref() {
            // Existing immutable custom pixels may be borrowed, rather
            // than materializing another Vec on this cold path.
            (MaterialImageOwner::Custom(image.pixels.downgrade()), image.pixels.as_slice())
        } else {
            let Some(index) = source.image else { return false };
            let Some(image) = menrva_engine::textures::grain_image(index) else { return false };
            stock = image.pixels;
            (MaterialImageOwner::Stock(index), stock.as_slice())
        };
        #[cfg(test)]
        if scene.refuse_material_source == Some(k) {
            gpu.refuse_work(true);
        }
        let result = menrva_gpu::material_source_proved(gpu, menrva_engine::textures::TEXTURE_SIZE as u32, pixels);
        #[cfg(test)]
        if scene.refuse_material_source == Some(k) {
            gpu.refuse_work(false);
        }
        let view = match result {
            Ok(view) => view,
            Err(e) => {
                log::warn!("linked material source {k}: {e}");
                return false;
            }
        };
        serial = next;
        let receipt = MaterialSourceReceipt { key, serial };
        material.source = Some(receipt);
        *staged_source = Some(ModelMaterialSource { receipt, owner, view });
    }
    let shared = match &scene.strokes[1] {
        Some(stroke) => stroke.clone(),
        None => match gpu.checked(|| SharedStroke::new(gpu, side, side)) {
            Ok(stroke) => stroke,
            Err(e) => {
                log::warn!("linked material stroke target: {e}");
                return false;
            }
        },
    };
    let mut staged: [Option<TextureSet>; 2] = [None, None];
    for k in 0..2 {
        let (Some(&needed), Some(channel), Some(material), Some(&value), Some(candidate)) =
            (wanted.get(k), channels.get_mut(k), paint.get_mut(k), values.get(k), staged.get_mut(k))
        else {
            return false;
        };
        if !needed {
            continue;
        }
        if let Some(set) = channel.as_mut() {
            let Some(c) = set.canvas.as_mut() else { return false };
            if !c.draw_strokes_in(gpu, &shared) || !c.admits_drawn_stroke_begin(layer, Some(&shared)) {
                return false;
            }
            material.owner = Some(c.id());
        } else {
            let mut set = TextureSet::filled(side, structure, opaque([value; 3]));
            #[cfg(test)]
            if scene.refuse_material_begin == Some(k) {
                gpu.refuse_canvases(true);
            }
            // This is a new local default candidate, not the ordinary
            // persisted-layer loader. Prove its actual base before it
            // can become an admitted role.
            let made = gpu.checked(|| Canvas::for_drawn_strokes(gpu, &set.doc, &shared));
            #[cfg(test)]
            if scene.refuse_material_begin == Some(k) {
                gpu.refuse_canvases(false);
            }
            let mut c = match made {
                Ok(Ok(c)) => Box::new(c),
                Ok(Err(e)) | Err(e) => {
                    log::warn!("opening linked material role {k}: {e}");
                    return false;
                }
            };
            if let Some((id, [r, g, b, a])) = set.fill {
                if r != g || r != b || a != 255 {
                    return false;
                }
                #[cfg(test)]
                if scene.refuse_material_fill == Some(k) {
                    gpu.refuse_work(true);
                }
                let filled = c.initialize_material_base_proved(gpu, &set.doc, id, r);
                #[cfg(test)]
                if scene.refuse_material_fill == Some(k) {
                    gpu.refuse_work(false);
                }
                if let Err(e) = filled {
                    log::warn!("initializing linked material role {k}: {e}");
                    return false;
                }
                set.fill = None;
            }
            c.take_changed();
            set.canvas = Some(c);
            let Some(c) = set.canvas.as_ref() else { return false };
            if !c.admits_drawn_stroke_begin(layer, Some(&shared)) {
                return false;
            }
            material.owner = Some(c.id());
            *candidate = Some(set);
        }
    }
    // All required actual owners are now admitted, including the second
    // role. Only now may any layer topology follow or a new role become
    // a member of the model. No subsequent allocation refusal can leave
    // the first material stroke open by itself.
    scene.material_source_serial = serial;
    for (slot, candidate) in scene.material_sources.iter_mut().zip(staged_sources) {
        if let Some(source) = candidate {
            *slot = Some(source);
        }
    }
    scene.strokes[1] = Some(shared);
    for (slot, candidate) in channels.iter_mut().zip(staged) {
        if let Some(set) = candidate {
            *slot = Some(set);
        }
    }
    for (slot, amount) in channels.iter_mut().zip(amounts) {
        let Some(set) = slot.as_mut() else { continue };
        follow_layers(set, structure, None);
        let Some(c) = set.canvas.as_mut() else { return false };
        let plain =
            StrokeStyle { color: [amount; 3], blend: 0, burnt_edges: 0.0, grain: None, wet_pull: None, ..style };
        c.begin_drawn_stroke(layer, plain);
    }
    scene.material_paint = Some(paint);
    true
}

/// Carries actual Color into the shared stroke target. Its incremental
/// screen and geometry checkpoints become usable only after the producer
/// proves its own commands. The linked material and final footprint may
/// consume only a Ready result, never a speculative preview.
fn prepare_color_carry(gpu: &Gpu, scene: &mut Scene, canvas: &mut Canvas, size: (u32, u32)) -> ColorCarryStatus {
    scene.tell_view_what_takes_paint();
    let (Some((screen_doc, screen)), Some(view)) = (scene.screen.as_mut(), scene.view.as_mut()) else {
        return ColorCarryStatus::Waiting;
    };
    screen.render(gpu, screen_doc, None);
    view.paint_through = scene.paint_through;
    view.within = canvas.selection_view().cloned();
    let seen = screen.layer_view(screen_doc.current());
    let (stroke, was) = match (scene.laying.as_ref(), seen) {
        (Some(was), Some(now)) => (now, Some(was)),
        _ => (screen.stroke_view(), None),
    };
    let owner = (canvas.id(), screen.id(), scene.current, scene.channel);
    let at = screen.composites();
    let waiting = screen.waiting_to_composite();
    let bounds = scene.bounds;
    let fresh = |before: Option<u64>| {
        before.map(|at| {
            screen.composited_since(at).map_or(bounds, |parts| parts.iter().fold(waiting, |all, part| all.union(*part)))
        })
    };
    let encoder = || gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("3D stroke") });

    #[cfg(test)]
    if scene.former_unproved_color_carry {
        // Native witness: the former actual external submission and
        // both eagerly published checkpoints, not a simulated lost dab.
        let carry = StrokeCarry { part: scene.current, stroke, was, size, bounds, fresh: fresh(scene.carried_at) };
        scene.carried_at = Some(at);
        let mut e = encoder();
        let parts = view.carry_stroke(gpu, &mut e, &carry, canvas.stroke_target());
        gpu.refuse_work(scene.refuse_color_projection);
        gpu.queue.submit([e.finish()]);
        gpu.refuse_work(false);
        canvas.stroke_drawn_in(&parts);
        return ColorCarryStatus::Ready { parts: Arc::new(parts), again: false };
    }

    let mut unshown = IRect::EMPTY;
    if let Some(pending) = scene.pending_color.take() {
        if pending.owner != owner {
            scene.carried_at = None;
            view.invalidate_carried_stroke();
            return ColorCarryStatus::Refused { retry: false, terminal: true };
        }
        let result = if scene.ending {
            pending.proof.finish(gpu).map(|()| menrva_gpu::ProductionPoll::Proven)
        } else {
            pending.proof.poll(gpu)
        };
        match result {
            Ok(menrva_gpu::ProductionPoll::Proven) => {
                scene.carried_at = Some(pending.at);
                scene.color_recovering = false;
                if !scene.ending && view.carried_matches_landing(scene.current, size) {
                    // Consume this now-proved coverage before the next
                    // external projection can overwrite the target. If
                    // screen stamps accumulated while it was pending,
                    // their exact changes start at this checkpoint.
                    return ColorCarryStatus::Ready { parts: pending.parts, again: true };
                }
                // The final screen or a changed landing still needs
                // its current projection; checked carry detects both.
                // A recovered full dirty receipt also covers material
                // pixels from earlier failed landings; do not lose it
                // when the pose changes again before material consumes it.
                unshown = pending.parts.iter().fold(IRect::EMPTY, |all, r| all.union(*r));
            }
            Ok(menrva_gpu::ProductionPoll::Pending(proof)) => {
                scene.pending_color = Some(PendingColorCarry { owner, at: pending.at, parts: pending.parts, proof });
                return ColorCarryStatus::Waiting;
            }
            Err(e) => {
                log::warn!("projected Color was not proved: {e}");
                let retry = scene.ending || !scene.color_recovering;
                scene.carried_at = None;
                view.invalidate_carried_stroke();
                scene.color_recovering = true;
                if !retry {
                    return ColorCarryStatus::Refused { retry: false, terminal: false };
                }
            }
        }
    }

    // Final publication may try the whole accumulated screen once more
    // after a refused producer. Ordinary preview never blocks waiting
    // and may retry when the next normal frame or pen sample arrives.
    let attempts = if scene.ending { 2 } else { 1 };
    for _ in 0..attempts {
        let carry = StrokeCarry { part: scene.current, stroke, was, size, bounds, fresh: fresh(scene.carried_at) };
        let mut e = encoder();
        let Some(projection) = view.carry_stroke_checked_shared(gpu, &mut e, &carry, canvas.stroke_target()) else {
            let retry = !scene.color_recovering;
            scene.carried_at = None;
            view.invalidate_carried_stroke();
            scene.color_recovering = true;
            return ColorCarryStatus::Refused { retry, terminal: false };
        };
        if !projection.drew {
            // The already proved identical landing needs no new GPU
            // work; advancing its unchanged/outside screen is safe.
            scene.carried_at = Some(at);
            let parts = if unshown.is_empty() { projection.parts } else { Arc::new(vec![unshown]) };
            return ColorCarryStatus::Ready { parts, again: false };
        }
        // A refused previous attempt may have left a speculative
        // composite elsewhere. Full recovery clears and redraws the
        // current accumulated screen, and dirties the old preview too.
        let parts = if scene.color_recovering {
            Arc::new(vec![IRect::from_size(view.texture_size(), view.texture_size())])
        } else if !unshown.is_empty() {
            Arc::new(vec![projection.parts.iter().fold(unshown, |all, r| all.union(*r))])
        } else {
            projection.parts
        };
        #[cfg(test)]
        if scene.refuse_color_projection {
            gpu.refuse_work(true);
        }
        let result = if scene.ending {
            gpu.submit_proved(e).map(|()| menrva_gpu::ProductionPoll::Proven)
        } else {
            gpu.submit_pending_proof(e).and_then(|p| p.poll(gpu))
        };
        #[cfg(test)]
        if scene.refuse_color_projection {
            gpu.refuse_work(false);
        }
        match result {
            Ok(menrva_gpu::ProductionPoll::Proven) => {
                scene.carried_at = Some(at);
                scene.color_recovering = false;
                canvas.stroke_drawn_in(&parts);
                return ColorCarryStatus::Ready { parts, again: false };
            }
            Ok(menrva_gpu::ProductionPoll::Pending(proof)) => {
                // A speculative Color preview may appear in the normal
                // queued composite, but no linked output or history can
                // consume it until this receipt is verified.
                canvas.stroke_drawn_in(&parts);
                scene.pending_color = Some(PendingColorCarry { owner, at, parts, proof });
                return ColorCarryStatus::Waiting;
            }
            Err(e) => {
                log::warn!("could not start or prove projected Color: {e}");
                let retry = !scene.color_recovering;
                scene.carried_at = None;
                view.invalidate_carried_stroke();
                scene.color_recovering = true;
                if !scene.ending {
                    return ColorCarryStatus::Refused { retry, terminal: false };
                }
            }
        }
    }
    ColorCarryStatus::Refused { retry: false, terminal: true }
}

/// A stroke's grain fixed to the canvas read along the model's three axes into the current
/// part's texture space, one tile every `tile` canvas pixels, if the brush has one and the model
/// has been drawn: for [`Canvas::set_stroke_grain`].
fn stroke_grain(
    gpu: &Gpu,
    scene: &mut Scene,
    brush: &menrva_engine::brush::Brush,
    tile: f32,
) -> Result<Option<wgpu::TextureView>, menrva_gpu::GpuError> {
    let g = &brush.grain;
    if g.mode != menrva_engine::brush::GrainMode::Texturized || g.depth <= 0.0 {
        return Ok(None);
    }
    let Some(key) = g.source.as_ref().map(|s| s.id).or_else(|| g.image.map(|i| (1 << 63) | u64::from(i))) else {
        return Ok(None);
    };
    if scene.grain_source.as_ref().map(|(k, _)| *k) != Some(key) {
        let Some(pixels) = crate::brush_files::grain_pixels(brush) else { return Ok(None) };
        let made = menrva_gpu::material_source(gpu, menrva_engine::textures::TEXTURE_SIZE as u32, &pixels);
        scene.grain_source = made.map(|v| (key, v));
    }
    let Some(source) = scene.grain_source.as_ref().map(|(_, v)| v) else { return Ok(None) };
    let look = menrva_gpu::GrainLook {
        source,
        tile: tile.max(1.0),
        follows_camera: brush.setting("grain_follows_camera") >= 0.5,
    };
    let Some(view) = scene.view.as_mut() else { return Ok(None) };
    let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("3D grain") });
    let grain = view
        .project_grain(gpu, &mut encoder, scene.current, &look)
        .ok_or_else(|| menrva_gpu::GpuError::Readback("could not project the admitted grain".into()))?; // i18n: literal (internal log diagnostic)
    // The projector deliberately reuses an R8 texture. A failed
    // submission must not bind its previous pattern to a new stroke.
    #[cfg(test)]
    if scene.refuse_projected_grain {
        gpu.refuse_work(true);
    }
    let proved = gpu.submit_proved(encoder);
    #[cfg(test)]
    if scene.refuse_projected_grain {
        gpu.refuse_work(false);
    }
    proved.map(|()| Some(grain))
}

/// Input as window pixels (3D strokes are built on the screen).
fn window_samples(samples: &[PenSample]) -> Vec<Sample> {
    samples
        .iter()
        .map(|s| Sample {
            pos: Vec2::new(s.x, s.y),
            pressure: s.pressure,
            tilt: s.tilt,
            azimuth: s.orientation,
            roll: s.roll,
            time_ms: s.time_ms,
        })
        .collect()
}

/// The pixels stamps can touch.
fn bounds_of(stamps: &[menrva_engine::stroke::Stamp]) -> IRect {
    stamps.iter().fold(IRect::EMPTY, |r, s| r.union(IRect::around(s.center, s.radius * std::f32::consts::SQRT_2)))
}

/// A light on the model as the interface sets it: its place (in the framing's units from the
/// model's middle: x right, y up, z toward the front), its hue (a place along the hue bar, 0 to 1),
/// how much of that colour it has (0 white, 1 the hue's own), and its intensity (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record, serde::Serialize, serde::Deserialize)]
pub struct ModelLight {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub hue: f32,
    pub saturation: f32,
    pub intensity: f32,
}

/// One explicit shared-layer deletion question. It cannot keep a closed
/// Canvas's GPU or model alive, and cannot be used on a second session.
#[derive(uniffi::Object)]
pub struct SharedModelLayerDeleteReview {
    owner: Weak<crate::Shared>,
    part: usize,
    channel: usize,
    revision: u64,
    layer: LayerId,
    used: std::sync::atomic::AtomicBool,
}

impl SharedModelLayerDeleteReview {
    fn current(&self, st: &State) -> bool {
        !st.closed
            && st.revision == self.revision
            && st.scene.as_ref().is_some_and(|scene| {
                scene.current == self.part
                    && scene.channel == self.channel
                    && scene.mesh.submeshes.iter().filter(|mesh| mesh.part == self.part).take(2).count() == 2
            })
            && !st.plugin_layer_off(self.layer)
            && crate::layers::delete_row_trial(&st.doc, self.layer).is_some()
    }
}

/// A Rust-only desktop editing receipt for a light hit in one exact authored
/// list. No saved ID, GPU resource, or strong reference to the model's bytes.
#[derive(Clone)]
pub struct DesktopModelLightOwner {
    source: Weak<ModelSource>,
    revision: u64,
    index: u32,
}

impl DesktopModelLightOwner {
    pub fn index(&self) -> u32 {
        self.index
    }

    fn matches(&self, scene: &Scene) -> bool {
        self.source.as_ptr() == Arc::as_ptr(&scene.source)
            && scene.light_list_revision == Some(self.revision)
            && scene.lights.get(self.index as usize).is_some()
    }
}

/// A mobile press's opaque receipt, using the same authored-list owner as
/// desktop. It holds neither the scene nor its GPU resources alive.
#[derive(uniffi::Object)]
pub struct StudioLightGrab {
    owner: parking_lot::Mutex<DesktopModelLightOwner>,
    visit: Weak<()>,
}

impl StudioLightGrab {
    fn matches(&self, scene: &Scene, owner: &DesktopModelLightOwner) -> bool {
        scene.studio_light_visit.as_ref().is_some_and(|visit| self.visit.as_ptr() == Arc::as_ptr(visit))
            && owner.matches(scene)
    }
}

/// One live light's settings and screen geometry in native window pixels.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct StudioLightSettings {
    pub light: ModelLight,
    pub x: f32,
    pub y: f32,
    pub reach: f32,
}

/// A light added in the studio shines this strongly.
const DEFAULT_INTENSITY: f32 = 0.35;

impl ModelLight {
    fn from_gpu(l: &Light) -> ModelLight {
        let [x, y, z] = l.place;
        ModelLight { x, y, z, hue: 0.0, saturation: 0.0, intensity: l.intensity }
    }

    /// Kept within its ranges, any value that isn't a number reset.
    fn sane(self) -> ModelLight {
        let f = |v: f32, lo: f32, hi: f32, or: f32| if v.is_finite() { v.clamp(lo, hi) } else { or };
        ModelLight {
            x: f(self.x, -1e4, 1e4, 0.0),
            y: f(self.y, -1e4, 1e4, 0.0),
            z: f(self.z, -1e4, 1e4, 0.0),
            hue: f(self.hue, 0.0, 1.0, 0.0),
            saturation: f(self.saturation, 0.0, 1.0, 0.0),
            intensity: f(self.intensity, 0.0, 1.0, DEFAULT_INTENSITY),
        }
    }

    /// The light as the renderer takes it: its colour the hue bar's at its hue, mixed with white
    /// by its saturation, in linear light.
    fn to_gpu(self) -> Light {
        let srgb = hue_color(self.hue).map(|c| 1.0 + (c - 1.0) * self.saturation.clamp(0.0, 1.0));
        Light { place: [self.x, self.y, self.z], color: srgb.map(srgb_to_linear), intensity: self.intensity }
    }
}

/// The hue bar's colour (sRGB) at `t` along it (0 to 1).
fn hue_color(t: f32) -> [f32; 3] {
    let at = t.clamp(0.0, 1.0) * (HUE_STOPS.len() - 1) as f32;
    let i = (at.floor() as usize).min(HUE_STOPS.len() - 2);
    let f = at - i as f32;
    let (a, b) = (HUE_STOPS.get(i).copied().unwrap_or([1.0; 3]), HUE_STOPS.get(i + 1).copied().unwrap_or([1.0; 3]));
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f]
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// An orbit's turn about the upright and its tilt up (radians), its camera held level.
fn yaw_pitch(orbit: &Orbit) -> (f32, f32) {
    let back = {
        let e = orbit.eye();
        let t = orbit.target;
        let v = [e[0] - t[0], e[1] - t[1], e[2] - t[2]];
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
        [v[0] / l, v[1] / l, v[2] / l]
    };
    (back[0].atan2(back[2]), back[1].clamp(-1.0, 1.0).asin())
}

/// Whether an edited model camera can actually be represented by the view's
/// f32 look-at and projection. Finite target coordinates alone are not enough:
/// a sufficiently large pan can round eye and target to the same position.
fn usable_model_camera(orbit: &Orbit, size: (u32, u32)) -> bool {
    if !(orbit.distance.is_finite()
        && orbit.distance > 0.0
        && orbit.fov.is_finite()
        && orbit.fov > 0.0
        && orbit.fov < std::f32::consts::PI
        && orbit.target.iter().chain(&orbit.rotation).all(|v| v.is_finite()))
    {
        return false;
    }
    let eye = orbit.eye();
    if !eye.into_iter().all(f32::is_finite) {
        return false;
    }
    // The same length and cross-product admission as the renderer's look-at,
    // without substituting the fallback direction for a collapsed camera.
    let [tx, ty, tz] = orbit.target;
    let [ex, ey, ez] = eye;
    let forward = [tx - ex, ty - ey, tz - ez];
    let length = forward.iter().map(|v| v * v).sum::<f32>().sqrt();
    if !(length > 1e-12 && length.is_finite()) {
        return false;
    }
    let [x, y, z] = forward.map(|v| v / length);
    let [ux, uy, uz] = orbit.up();
    let cross = [y * uz - z * uy, z * ux - x * uz, x * uy - y * ux];
    let across = cross.iter().map(|v| v * v).sum::<f32>().sqrt();
    if !(across > 1e-12 && across.is_finite()) {
        return false;
    }
    let aspect = size.0.max(1) as f32 / size.1.max(1) as f32;
    orbit.view_proj(aspect).into_iter().flatten().all(f32::is_finite)
}

/// `turn` as a unit quaternion, if it is a turn at all. Already-unit turns
/// within the small f32 roundoff of their construction retain their exact
/// components on save/reopen; materially nonunit legacy turns are normalized.
fn unit_turn(turn: [f32; 4]) -> Option<[f32; 4]> {
    let length = turn.iter().map(|v| v * v).sum::<f32>().sqrt();
    if !(length > 1e-3 && length.is_finite()) {
        return None;
    }
    Some(if (length - 1.0).abs() <= 4.0 * f32::EPSILON { turn } else { turn.map(|v| v / length) })
}

impl Scene {
    /// Publishes the exact authored point-light list to its retained renderer.
    /// The file-open paths set the list before a view exists; live list changes
    /// and every new view use this same conversion, not every window frame.
    fn tell_view_point_lights(&mut self) {
        let Some(view) = self.view.as_mut() else { return };
        #[cfg(test)]
        {
            self.point_light_work.0 += 1;
            self.point_light_work.1 += self.lights.len();
        }
        view.lights.clear();
        view.lights.extend(self.lights.iter().map(|light| light.to_gpu()));
    }

    /// The retained view's CPU-side light orientation, before any requested picture.
    fn tell_view_light_turn(&mut self) {
        if let Some(view) = self.view.as_mut() {
            view.light_turn = self.light_turn.unwrap_or([0.0, 0.0, 0.0, 1.0]);
        }
    }

    /// The studio's camera: where it was left, else as it first opens, turned as the light is
    /// (once the model has been drawn).
    fn studio_orbit(&self) -> Option<Orbit> {
        self.studio.or_else(|| {
            let first = self.view.as_ref()?.studio_orbit();
            Some(Orbit { rotation: self.light_turn.unwrap_or(first.rotation), ..first })
        })
    }

    fn light_owner(&self, index: u32) -> Option<DesktopModelLightOwner> {
        self.lights.get(index as usize)?;
        Some(DesktopModelLightOwner {
            source: Arc::downgrade(&self.source),
            revision: self.light_list_revision?,
            index,
        })
    }

    fn studio_light_grab(&self, index: u32) -> Option<Arc<StudioLightGrab>> {
        Some(Arc::new(StudioLightGrab {
            owner: parking_lot::Mutex::new(self.light_owner(index)?),
            visit: Arc::downgrade(self.studio_light_visit.as_ref()?),
        }))
    }

    fn light_settings_at(&self, index: u32, (w, h): (u32, u32)) -> Option<(ModelLight, [f32; 3])> {
        let view = self.view.as_ref()?;
        let orbit = self.studio_orbit()?;
        let light = *self.lights.get(index as usize)?;
        let at = view.place_on_screen(&orbit, [light.x, light.y, light.z], w, h)?;
        Some((light, at))
    }

    fn light_at(&self, x: f32, y: f32, (w, h): (u32, u32)) -> Option<u32> {
        let view = self.view.as_ref()?;
        let orbit = self.studio_orbit()?;
        let gpu_view = self.lights_view(view);
        (0..gpu_view.lights.len())
            .filter_map(|i| {
                let [lx, ly, reach] = gpu_view.light_on_screen(&orbit, i, w, h)?;
                let d = ((lx - x).powi(2) + (ly - y).powi(2)).sqrt();
                (d <= reach + LIGHT_SLACK).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .and_then(|(i, _)| u32::try_from(i).ok())
    }

    /// Geometry reads need only the same authored positions, not each light's
    /// converted display colour or a copy of the list.
    fn lights_view<'a>(&'a self, view: &'a MeshView) -> LightsView<'a> {
        LightsView { view, lights: &self.lights }
    }
}

/// The view's way of placing lights on the screen, for lights of the scene's own.
struct LightsView<'a> {
    view: &'a MeshView,
    lights: &'a [ModelLight],
}

impl LightsView<'_> {
    fn light_on_screen(&self, orbit: &Orbit, index: usize, width: u32, height: u32) -> Option<[f32; 3]> {
        let light = self.lights.get(index)?;
        self.view.place_on_screen(orbit, [light.x, light.y, light.z], width, height)
    }
}

/// A model and its texture sets, as the interface sees them.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ModelInfo {
    pub texture_sets: Vec<String>,
    pub triangles: u32,
    /// The model's meshes, each in its texture set, in order.
    pub submeshes: Vec<SubmeshInfo>,
    /// Each texture set's side, pixels.
    pub texture_size: u32,
}

/// A texture set's share of a model's layers, as Canvas information lists it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct TextureSetStats {
    pub name: String,
    /// Its layers with pixels, and how many it can hold.
    pub used: u32,
    pub maximum: u32,
}

/// An image a model's file brings for a texture set's channel (0 colour, 1 roughness, 2
/// metalness, 3 its normal map, 4 its occlusion): its file's bytes, and which of its components
/// to take (-1: as it is, or its grey).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ModelTextureFile {
    pub texture_set: u32,
    pub channel: u32,
    pub component: i32,
    pub bytes: Vec<u8>,
}

/// One of a model's meshes: its name and the texture set it is painted in.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SubmeshInfo {
    pub name: String,
    pub texture_set: u32,
}

impl ModelInfo {
    pub(crate) fn of(scene: &Scene) -> ModelInfo {
        ModelInfo {
            texture_sets: scene.set_names(),
            triangles: u32::try_from(scene.mesh.triangles.len()).unwrap_or(u32::MAX),
            submeshes: scene
                .mesh
                .submeshes
                .iter()
                .map(|m| SubmeshInfo { name: m.name.clone(), texture_set: u32::try_from(m.part).unwrap_or(0) })
                .collect(),
            texture_size: scene.texture_size,
        }
    }
}

/// What each warning is called, as a list in a dialog shows it.
#[uniffi::export]
pub fn model_warning_name(warning: ModelWarning) -> String {
    match warning {
        ModelWarning::OverlappingUvs => crate::tr("Overlapping UV Coordinates"),
        ModelWarning::RepeatingTextures => crate::tr("Repeating Textures"),
    }
    .to_owned()
}

// A fixture may wait for already issued receipts, but must not sample an old
// complete Color checkpoint while input still waits on the screen canvas.
#[cfg(test)]
fn settle_model_preview_for_test(s: &CanvasSession, gpu: &Gpu, advance: Option<(u64, u64)>) {
    let mut owner = None;
    for _ in 0..12 {
        gpu.wait().unwrap();
        let mut guard = s.shared.lock();
        assert!(!s.shared.input_waiting());
        let st = &mut *guard;
        let scene = st.scene.as_mut().unwrap();
        assert!(scene.stroking && !scene.ending);
        let canvas = st.canvas.as_deref().unwrap();
        let screen = &scene.screen.as_ref().unwrap().1;
        assert!(canvas.has_stroke() && screen.has_stroke());
        let source = (st.strokes, canvas.id(), screen.id(), scene.current, scene.channel, st.doc.current());
        assert_eq!(*owner.get_or_insert(source), source, "fixture stroke owner must not change");
        let advanced = advance.is_none_or(|(id, before)| {
            assert_eq!(screen.id(), id);
            screen.composites() > before
        });
        if advanced
            && !screen.stroke_stamps_queued()
            && !screen.wants_frame()
            && !screen.lays_over_frames()
            && screen.waiting_to_composite().is_empty()
            && scene.carried_at == Some(screen.composites())
            && scene.pending_color.is_none()
            && scene.material_preview.is_none()
            && !scene.color_recovering
            && scene.view.as_mut().unwrap().carried_matches_landing(scene.current, st.window_size)
        {
            return;
        }
        if scene.material_preview.is_some() {
            // Claim only the outstanding real role(s). A normal extra carry
            // can immediately enqueue a redundant whole-reference projection.
            assert!(!matches!(
                carry_material_preview(gpu, scene, canvas, st.doc.current(), st.window_size, None),
                MaterialPreviewStatus::LostOwner
            ));
        } else {
            // Includes the screen's actual queued stamps and a pending Color
            // producer. In particular, completing an old role isn't enough.
            st.carry_stroke();
        }
    }
    panic!("native model preview did not prove the current completed screen");
}

#[cfg(test)]
#[path = "scene3d_smooth_tests.rs"]
mod smooth_tests;

#[cfg(test)]
mod tests {
    use menrva_gpu::{Gpu, wgpu};

    use super::ModelFile;
    use crate::{CanvasSession, PenSample, PointerKind};

    // A successful unnamed model step can return None from undo/redo.
    // Witness the exact committed stack movement instead of requiring a name.
    fn assert_model_history_move(s: &CanvasSession, undo: bool, linked: bool) {
        type History = (u64, (usize, usize, u64), [Option<u64>; 2], [Option<String>; 2]);
        let from = usize::from(!undo);
        let to = 1 - from;
        let capture = |c: &menrva_gpu::Canvas| -> History {
            let counts = c.history_at();
            assert_eq!(c.undo_steps(), counts.0);
            assert_eq!(c.steps_made(), counts.2);
            (c.id(), counts, [c.undo_step(), c.redo_step()], [c.undo_name(), c.redo_name()])
        };
        let read = || {
            let st = s.shared.state.lock();
            let scene = st.scene.as_ref().unwrap();
            let active = capture(st.canvas.as_deref().unwrap());
            let roles = linked.then(|| {
                assert_eq!(scene.channel, 0);
                scene.channels[scene.current]
                    .each_ref()
                    .map(|set| capture(set.as_ref().unwrap().canvas.as_deref().unwrap()))
            });
            ((scene.current, scene.channel), active, roles)
        };
        let before = read();
        if let Some(roles) = &before.2 {
            let st = s.shared.state.lock();
            let scene = st.scene.as_ref().unwrap();
            let receipt = |owner: &History| super::JointChannelStep { canvas: owner.0, made: owner.2[from].unwrap() };
            let color = receipt(&before.1);
            let joint = scene.joint_steps[&scene.current].iter().find(|j| j.steps[0] == Some(color)).unwrap();
            assert_eq!(joint.steps, [Some(color), Some(receipt(&roles[0])), Some(receipt(&roles[1]))]);
        }
        let named = if undo { s.undo() } else { s.redo() };
        let after = read();
        assert_eq!(after.0, before.0);
        let moved = |before: &History, after: &History| {
            let made = before.2[from].unwrap();
            assert_eq!(after.0, before.0);
            let (u, r, n) = before.1;
            assert_eq!(after.1, if undo { (u - 1, r + 1, n) } else { (u + 1, r - 1, n) });
            assert_eq!(after.2[to], Some(made));
            assert_ne!(after.2[from], Some(made));
            assert_eq!(after.3[to], before.3[from]);
        };
        moved(&before.1, &after.1);
        assert_eq!(named, before.1.3[from]);
        if let Some(roles) = before.2 {
            let after_roles = after.2.unwrap();
            for (before, after) in roles.iter().zip(&after_roles) {
                moved(before, after);
            }
        }
    }

    /// A cube whose every face covers the whole texture.
    const CUBE: &str = "v -1 -1 -1\nv 1 -1 -1\nv 1 1 -1\nv -1 1 -1\nv -1 -1 1\nv 1 -1 1\nv 1 1 1\nv -1 1 1\n\
                        vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n\
                        f 1/1 4/4 3/3 2/2\nf 5/1 6/2 7/3 8/4\nf 4/1 8/2 7/3 3/4\n\
                        f 1/1 2/2 6/3 5/4\nf 2/1 3/2 7/3 6/4\nf 1/1 5/2 8/3 4/4\n";

    fn sample(x: f32, y: f32, t: f64) -> PenSample {
        PenSample { x, y, pressure: 1.0, tilt: 0.0, orientation: 0.0, time_ms: t, roll: 0.0 }
    }

    /// Draws a frame of the model into a `side` square texture.
    fn frame(s: &CanvasSession, side: u32) {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = st.gpu.as_ref().unwrap().device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test frame"),
            size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        st.render_scene(&view, format, (side, side), None);
        let gpu = st.gpu.as_ref().unwrap();
        if let Some(scene) = st.scene.as_mut() {
            scene.resolve_albedo_frame(gpu, true);
        }
        assert_eq!(gpu.errors(), 0, "GPU validation errors");
    }

    /// A frame of `s`'s model, `side` square, read back (RGBA8).
    fn frame_pixels(s: &CanvasSession, side: u32) -> Vec<u8> {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = st.gpu.as_ref().unwrap().device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test frame"),
            size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        st.render_scene(&view, format, (side, side), None);
        let gpu = st.gpu.as_ref().unwrap();
        assert_eq!(gpu.errors(), 0, "GPU validation errors");
        menrva_gpu::read_texture(gpu, &target, side, side).unwrap()
    }

    #[test]
    fn panels_over_a_model_blur_it_under_them() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        let plain = frame_pixels(&s, 200);
        // a panel over the left half
        s.shared.lock().backdrops = vec![[0.0, 0.0, 100.0, 200.0, 0.0, 1.0]];
        let frosted = frame_pixels(&s, 200);
        let at = |p: &[u8], x: usize, y: usize| p[(y * 200 + x) * 4..][..4].to_vec();
        // the model's edge softened under it, and nothing changed beside it
        let under = (0..200).flat_map(|y| (0..100).map(move |x| (x, y)));
        let changed = under.filter(|&(x, y)| at(&plain, x, y) != at(&frosted, x, y)).count();
        assert!(changed > 200, "{changed}");
        assert!((0..200).all(|y| (100..200).all(|x| at(&plain, x, y) == at(&frosted, x, y))));
    }

    /// What the current channel of the current texture set starts as (its Base Layer's fill).
    fn fresh(s: &CanvasSession) -> [u8; 4] {
        let st = s.shared.lock();
        let scene = st.scene.as_ref().unwrap();
        let (colour, roughness, metallic) = scene.mesh.surface(scene.current);
        super::opaque(match scene.channel {
            0 => colour,
            1 => [roughness; 3],
            _ => [metallic; 3],
        })
    }

    /// How many of the current texture set's pixels have been painted: changed from what the
    /// model's material gave them.
    fn painted(s: &CanvasSession) -> usize {
        let fresh = fresh(s);
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        canvas.render(gpu, &mut st.doc, None);
        canvas.read_composite(gpu).unwrap().chunks(4).filter(|p| *p != fresh).count()
    }

    #[test]
    fn a_stroke_across_a_model_paints_its_texture() {
        let gpu = match Gpu::headless() {
            Ok(g) => g,
            Err(e) => return eprintln!("skipped: {e}"),
        };
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 256).unwrap();
        let info = s.model_info().unwrap();
        assert_eq!((info.texture_sets.len(), info.triangles), (1, 12));
        {
            let mut st = s.shared.lock();
            st.window_size = (200, 200);
            st.gpu = Some(gpu);
            st.ensure_canvas();
        }
        // lit by an environment, shown behind it (set up on the next frame)
        let sky = menrva_engine::environment::Equirect::uniform([0.8, 0.9, 1.0]);
        assert!(s.set_model_environment("sky".into(), menrva_engine::environment::write_hdr(&sky)));
        assert!(!s.set_model_environment("bad".into(), b"not a picture".to_vec()));
        assert_eq!(s.model_environment().as_deref(), Some("sky"));
        frame(&s, 200);
        assert_eq!(painted(&s), 0);
        // across the middle of the window, where the cube faces the camera
        s.stroke_begin(PointerKind::Stylus, vec![sample(70.0, 100.0, 0.0)]);
        frame(&s, 200);
        s.stroke_add((1..16).map(|i| sample(70.0 + i as f32 * 4.0, 100.0, f64::from(i) * 8.0)).collect());
        frame(&s, 200);
        s.stroke_end(vec![sample(134.0, 100.0, 140.0)]);
        // kept as the pen lifts, before the next frame
        assert!(s.info().can_undo);
        frame(&s, 200);
        let kept = painted(&s);
        assert!(kept > 100, "{kept} pixels painted");
        assert!(s.info().can_undo);
        s.undo();
        assert_eq!(painted(&s), 0);

        // turning the model and painting again reaches another face
        s.turn_model(100.0, 0.0);
        s.stroke_begin(PointerKind::Stylus, vec![sample(100.0, 70.0, 0.0)]);
        s.stroke_end(vec![sample(100.0, 130.0, 100.0)]);
        frame(&s, 200);
        assert!(painted(&s) > 100);
    }

    /// #444's follow-up: where the GPU reads what it draws into 32-bit floats back as nothing (as
    /// a PowerVR Rogue GE8320's OpenGL ES, which can't filter them: see the GPU crate's
    /// `float_reads.rs`), a pen's stroke across a model paints its texture as on a full GPU, within
    /// a step of 8 bits here and there: the nearest surface is found in a float's bytes, where in
    /// floats every surface would seem behind it and the stroke lay nothing. On any backend
    /// (OpenGL with `WGPU_BACKEND=gl`).
    #[test]
    fn a_stroke_paints_a_model_where_full_floats_read_as_nothing() {
        let (Ok(full), Ok(weak)) = (Gpu::headless(), Gpu::headless()) else { return eprintln!("skipped: no GPU") };
        weak.settle_float_reads(wgpu::TextureFormat::R32Float, false);
        let [(on_full, full_n), (on_weak, weak_n)] = [full, weak].map(|gpu| {
            let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 256).unwrap();
            {
                let mut st = s.shared.lock();
                st.window_size = (200, 200);
                st.gpu = Some(gpu);
                st.ensure_canvas();
            }
            frame(&s, 200);
            s.stroke_begin(PointerKind::Stylus, vec![sample(70.0, 100.0, 0.0)]);
            frame(&s, 200);
            s.stroke_add((1..16).map(|i| sample(70.0 + i as f32 * 4.0, 100.0, f64::from(i) * 8.0)).collect());
            frame(&s, 200);
            s.stroke_end(vec![sample(134.0, 100.0, 140.0)]);
            frame(&s, 200);
            let n = painted(&s);
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
            assert_eq!(gpu.errors(), 0);
            (canvas.read_composite(gpu).unwrap(), n)
        });
        let most = on_full.iter().zip(&on_weak).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
        let differ = on_full.iter().zip(&on_weak).filter(|(a, b)| a != b).count();
        eprintln!(
            "painted {full_n} texels on a full GPU, {weak_n} on the weak; {most} apart at most, {differ} channels"
        );
        assert!(full_n > 100 && weak_n > 100, "{full_n} {weak_n}");
        assert!(most <= 2, "{most}");
    }

    #[test]
    fn a_finger_on_the_model_turns_it_and_the_pen_paints() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 128).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        let orbit = |s: &CanvasSession| s.shared.lock().scene.as_ref().and_then(|c| c.view.as_ref()).map(|v| v.orbit);
        let before = orbit(&s);
        assert!(before.is_some());
        s.touch_down(1, PointerKind::Finger, vec![sample(70.0, 100.0, 0.0)]);
        s.touch_move(1, vec![sample(130.0, 100.0, 16.0)]);
        let out = s.touch_up(1, vec![sample(130.0, 100.0, 32.0)]);
        assert!(!out.contains(&crate::TouchCommand::StrokeEnded), "{out:?}");
        assert_ne!(orbit(&s), before);
        frame(&s, 200);
        assert_eq!(painted(&s), 0);
        // the pen paints on it
        s.touch_down(2, PointerKind::Stylus, vec![sample(70.0, 100.0, 100.0)]);
        frame(&s, 200);
        s.touch_move(2, (1..16).map(|i| sample(70.0 + i as f32 * 4.0, 100.0, 100.0 + f64::from(i) * 8.0)).collect());
        frame(&s, 200);
        s.touch_up(2, vec![sample(134.0, 100.0, 240.0)]);
        frame(&s, 200);
        let kept = painted(&s);
        assert!(kept > 100);
        // a second finger hands both to the gestures: spread apart, they bring the model nearer
        let distance = |s: &CanvasSession| orbit(s).map_or(0.0, |o| o.distance);
        let far = distance(&s);
        s.touch_down(3, PointerKind::Finger, vec![sample(80.0, 100.0, 300.0)]);
        s.touch_move(3, vec![sample(90.0, 100.0, 308.0)]);
        s.touch_down(4, PointerKind::Finger, vec![sample(120.0, 100.0, 316.0)]);
        s.touch_move(3, vec![sample(60.0, 100.0, 332.0)]);
        s.touch_move(4, vec![sample(150.0, 100.0, 332.0)]);
        let mut out = s.touch_up(4, vec![sample(150.0, 100.0, 348.0)]);
        out.extend(s.touch_up(3, vec![sample(60.0, 100.0, 348.0)]));
        assert!(!out.contains(&crate::TouchCommand::Undo), "{out:?}");
        assert!(distance(&s) < far, "{} from {far}", distance(&s));
        frame(&s, 200);
        assert_eq!(painted(&s), kept);
    }

    #[test]
    fn a_mouse_following_touch_turns_a_model_as_a_finger_does() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 128).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        let orbit = |s: &CanvasSession| s.shared.lock().scene.as_ref().and_then(|c| c.view.as_ref()).map(|v| v.orbit);
        let drag = |s: &CanvasSession, t: f64| {
            s.touch_down(1, PointerKind::Mouse, vec![sample(70.0, 100.0, t)]);
            frame(s, 200);
            s.touch_move(1, (1..16).map(|i| sample(70.0 + i as f32 * 4.0, 100.0, t + f64::from(i) * 8.0)).collect());
            frame(s, 200);
            let out = s.touch_up(1, vec![sample(134.0, 100.0, t + 140.0)]);
            frame(s, 200);
            out
        };
        // a tablet's: the mouse turns it, painting nothing
        s.set_touch_settings(crate::TouchSettings { pointer_follows_touch: true, ..Default::default() });
        let before = orbit(&s);
        let out = drag(&s, 0.0);
        assert!(!out.contains(&crate::TouchCommand::StrokeEnded), "{out:?}");
        assert_ne!(orbit(&s), before);
        assert_eq!(painted(&s), 0);
        // set to paint the model with a finger, it paints it as a finger would
        s.set_touch_settings(crate::TouchSettings {
            pointer_follows_touch: true,
            model_finger_paint: true,
            ..Default::default()
        });
        let turned = orbit(&s);
        drag(&s, 1000.0);
        assert_eq!(orbit(&s), turned);
        let kept = painted(&s);
        assert!(kept > 100, "{kept}");
        // a desktop's: the mouse paints it as the pen does
        s.set_touch_settings(crate::TouchSettings::default());
        let _ = s.undo();
        assert_eq!(painted(&s), 0);
        drag(&s, 2000.0);
        assert_eq!(orbit(&s), turned);
        assert!(painted(&s) > 100);
    }

    /// Two squares facing the camera side by side, Left and Right, one material: Left on the left
    /// half of the texture, Right on the right.
    const TWO_MESHES: &str = "v -2 -1 0\nv -0.2 -1 0\nv -0.2 1 0\nv -2 1 0\n\
                              v 0.2 -1 0\nv 2 -1 0\nv 2 1 0\nv 0.2 1 0\n\
                              vt 0 0\nvt 0.5 0\nvt 0.5 1\nvt 0 1\nvt 0.5 0\nvt 1 0\nvt 1 1\nvt 0.5 1\n\
                              o Left\nf 1/1 2/2 3/3 4/4\no Right\nf 5/5 6/6 7/7 8/8\n";

    /// A pen stroke from (`x0`, `y`) to (`x1`, `y`), each step drawn.
    fn pen_across(s: &CanvasSession, x0: f32, x1: f32, y: f32, t: f64) {
        s.touch_down(7, PointerKind::Stylus, vec![sample(x0, y, t)]);
        frame(s, 200);
        let at = |i: u32| x0 + (x1 - x0) * i as f32 / 20.0;
        s.touch_move(7, (1..20).map(|i| sample(at(i), y, t + f64::from(i) * 8.0)).collect());
        frame(s, 200);
        s.touch_up(7, vec![sample(x1, y, t + 170.0)]);
        frame(s, 200);
    }

    /// How many texels of the current set's left and right halves are painted.
    fn painted_halves(s: &CanvasSession) -> (usize, usize) {
        let fresh = fresh(s);
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let side = st.doc.width() as usize;
        let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        canvas.render(gpu, &mut st.doc, None);
        let pixels = canvas.read_composite(gpu).unwrap();
        let on = pixels.chunks(4).enumerate().filter(|(_, p)| *p != fresh).map(|(i, _)| i % side);
        on.fold((0, 0), |(l, r), x| if x < side / 2 { (l + 1, r) } else { (l, r + 1) })
    }

    #[test]
    fn a_stroke_reaches_the_mesh_picked_and_spares_a_locked_one() {
        let s = CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Two".into(), 128).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        assert_eq!(s.model_info().unwrap().submeshes.len(), 2);
        // a mesh under each side of the window, nothing in the gap or round the edge
        assert_eq!((s.submesh_at(60.0, 100.0), s.submesh_at(140.0, 100.0)), (Some(0), Some(1)));
        assert_eq!((s.submesh_at(100.0, 100.0), s.submesh_at(100.0, 10.0)), (None, None));
        // the left picked: a stroke across both stays on it
        s.pick_submesh(0);
        assert_eq!(s.active_submeshes(), [0]);
        pen_across(&s, 40.0, 160.0, 100.0, 0.0);
        let (left, right) = painted_halves(&s);
        assert!(left > 50 && right == 0, "{left} {right}");
        // both picked, it reaches both
        assert!(s.pick_more_submeshes(1));
        pen_across(&s, 40.0, 160.0, 80.0, 500.0);
        let (more, right) = painted_halves(&s);
        assert!(more > left && right > 50, "{more} {right}");
        // the left locked: it stays as it is, the right goes on taking paint
        s.set_submesh_locked(0, true);
        assert_eq!(s.submeshes_locked(), [true, false]);
        pen_across(&s, 40.0, 160.0, 120.0, 1000.0);
        let (still, grown) = painted_halves(&s);
        assert!(still == more && grown > right, "{still} {grown}");
        // the locks and picks undo as steps of their own
        s.undo();
        assert!(s.submeshes_locked() == [true, false], "the stroke goes first");
        s.undo();
        assert_eq!(s.submeshes_locked(), [false, false]);
        s.redo();
        assert_eq!(s.submeshes_locked(), [true, false]);
        // every mesh meant locked or hidden, a stroke can't land and the session says why
        s.set_submesh_locked(1, true);
        assert_eq!(s.why_blocked(), Some(crate::Blocked::MeshLocked));
        s.set_submesh_hidden(0, true);
        s.set_submesh_hidden(1, true);
        assert_eq!(s.why_blocked(), Some(crate::Blocked::MeshHidden));
        assert_eq!(s.submesh_at(60.0, 100.0), None);
        s.set_submesh_hidden(0, false);
        s.set_submesh_hidden(1, false);
        s.set_submesh_locked(0, false);
        s.set_submesh_locked(1, false);
        assert_eq!(s.why_blocked(), None);
        // a texture set locked or hidden takes its meshes with it
        s.set_texture_set_locked(0, true);
        assert_eq!(s.why_blocked(), Some(crate::Blocked::MeshLocked));
        s.undo();
        assert_eq!(s.texture_sets_locked(), [false]);
        s.set_texture_set_hidden(0, true);
        assert_eq!(s.why_blocked(), Some(crate::Blocked::MeshHidden));
        assert_eq!(s.submesh_at(60.0, 100.0), None);
    }

    #[test]
    fn streamed_model_look_predicates_match_former_flags_including_short_and_invalid_owners() {
        let flags = |n: usize, bits: usize| (0..n).map(|i| bits & (1 << i) != 0).collect::<Vec<_>>();
        let mut cases = 0usize;
        for bits in 0..1024 {
            for mesh_len in 0..=3 {
                for set_len in 0..=2 {
                    let mut look = super::MeshLook {
                        hidden: flags(mesh_len, bits),
                        locked: flags(mesh_len, bits >> 3),
                        sets_hidden: flags(set_len, bits >> 6),
                        sets_locked: flags(set_len, bits >> 8),
                        active: Vec::new(),
                    };
                    for active in [vec![], vec![0], vec![2, 2], vec![0, 1], vec![usize::MAX]] {
                        look.active = active;
                        for (index, part) in [(0, Some(0)), (1, Some(1)), (2, Some(3)), (3, None)] {
                            // Exact former Scene expressions, including the
                            // defaults for absent flags/index/out-of-set parts.
                            let hidden = look.hidden.get(index).copied().unwrap_or(false)
                                || part.and_then(|p| look.sets_hidden.get(p)).copied().unwrap_or(false);
                            let locked = look.locked.get(index).copied().unwrap_or(false)
                                || part.and_then(|p| look.sets_locked.get(p)).copied().unwrap_or(false);
                            let painted =
                                (look.active.is_empty() || look.active.contains(&index)) && !hidden && !locked;
                            assert_eq!(look.mesh_hidden(index, part), hidden);
                            assert_eq!(look.mesh_locked(index, part), locked);
                            assert_eq!(look.mesh_painted(index, part), painted);
                            cases += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(cases, 245_760);
    }

    #[test]
    fn actual_model_look_streams_without_flag_vectors_and_keeps_exact_visibility_and_paint_projection() {
        let s = CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Look".into(), 64).unwrap();
        assert!(s.set_model_texture(0, 0, [182u8, 114, 70, 255].repeat(64 * 64)));
        // Before a view exists, neither publication has any GPU destination.
        {
            let mut st = s.shared.lock();
            let scene = st.scene.as_mut().unwrap();
            assert!(scene.view.is_none());
            scene.former_mesh_flag_vectors = true;
            scene.tell_view_what_shows();
            scene.tell_view_what_takes_paint();
            assert_eq!(scene.mesh_flag_work, (4, 4, 2));
            scene.former_mesh_flag_vectors = false;
            scene.mesh_flag_work = (0, 0, 0);
            scene.tell_view_what_shows();
            scene.tell_view_what_takes_paint();
            assert_eq!(scene.mesh_flag_work, (0, 0, 0));
        }
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE STREAMED MESH LOOK GPU");
        }
        frame(&s, 200);
        let paint = s.model_pixels().unwrap().pixels;
        frame(&s, 200);
        {
            let mut st = s.shared.lock();
            st.scene.as_mut().unwrap().view.as_mut().unwrap().set_grid(None);
        }
        let owner = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let c = st.canvas.as_ref().unwrap();
            (
                scene.look.clone(),
                scene.current,
                scene.channel,
                scene.orbit(),
                st.doc.clone(),
                st.color,
                c.id(),
                (c.steps_made(), c.undo_step(), c.redo_step()),
                st.revision,
            )
        };
        let screen_coverage = vec![255; 200 * 200];
        let read = |former| {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap();
            let scene = st.scene.as_mut().unwrap();
            scene.former_mesh_flag_vectors = former;
            scene.mesh_flag_work = (0, 0, 0);
            // These are the actual publication methods used by the normal
            // scene frame and the projection path. The only test switch is
            // the former temporary vector or current streaming owner.
            scene.tell_view_what_shows();
            scene.tell_view_what_takes_paint();
            let view = scene.view.as_mut().unwrap();
            let visible = view.picture(gpu, 200, 200, [0.0; 4]).unwrap();
            let projected = view.project_coverage(gpu, 0, &screen_coverage, 200, 200).unwrap();
            assert_eq!(scene.mesh_flag_work, if former { (4, 4, 2) } else { (4, 0, 0) });
            assert_eq!(gpu.errors(), 0);
            (visible, projected)
        };
        let compare = || {
            let before = owner();
            let former = read(true);
            let streamed = read(false);
            assert_eq!(former, streamed, "real full viewport RGBA and projected texture mask");
            assert_eq!(owner(), before, "publication does not alter the model, layer or history");
            streamed
        };
        // Ignore two-texel growth at the shared UV border; positive interior
        // checks establish that each actual painted half is independently owned.
        let interiors = |coverage: &[u8]| {
            assert_eq!(coverage.len(), 64 * 64);
            (
                coverage.iter().enumerate().filter(|(i, p)| i % 64 < 28 && **p > 0).count() > 0,
                coverage.iter().enumerate().filter(|(i, p)| i % 64 >= 36 && **p > 0).count() > 0,
            )
        };
        let both = compare();
        assert_eq!(interiors(&both.1), (true, true));
        s.set_submesh_hidden(1, true);
        let hidden = compare();
        assert_ne!(hidden.0, both.0);
        assert_eq!(interiors(&hidden.1), (true, false));
        s.set_submesh_hidden(1, false);
        s.set_submesh_locked(0, true);
        let locked = compare();
        assert_eq!(locked.0, both.0);
        assert_eq!(interiors(&locked.1), (false, true));
        s.set_submesh_locked(0, false);
        s.pick_submesh(1);
        let picked = compare();
        assert_eq!(picked.0, both.0);
        assert_eq!(interiors(&picked.1), (false, true));
        s.set_texture_set_locked(0, true);
        let set_locked = compare();
        assert_eq!(set_locked.0, both.0);
        assert!(set_locked.1.iter().all(|&p| p == 0));
        s.set_texture_set_hidden(0, true);
        let all_hidden = compare();
        assert!(all_hidden.0.iter().all(|&p| p == 0));
        assert!(all_hidden.1.iter().all(|&p| p == 0));
        assert!(s.undo().is_some());
        let restored = compare();
        assert_eq!(restored.0, both.0);
        assert_eq!(restored.1, set_locked.1);
        s.set_texture_set_locked(0, false);
        assert!(s.pick_more_submeshes(0));
        let both_picked = compare();
        assert_eq!(both_picked.0, both.0);
        assert_eq!(both_picked.1, both.1);
        assert_eq!(s.model_pixels().unwrap().pixels, paint, "read-only projection did not paint or flatten");
        eprintln!("NATIVE STREAMED MESH LOOK EXECUTED: exact 8 visibility/projection states, no temporary flags");
    }

    #[test]
    fn actual_meant_mesh_show_and_unlock_have_independent_history_and_keep_texture_bytes() {
        use crate::Blocked::{MeshHidden, MeshLocked};
        let obj = format!(
            "{}v -1 2 0\nv 1 2 0\nv 0 3 0\no Spare\nusemtl Spare material\nf 9/1 10/2 11/3\n",
            TWO_MESHES.replacen("o Left", "usemtl Shared\no Left", 1)
        );
        let s =
            CanvasSession::open_model(obj.into_bytes(), "three.obj".into(), Vec::new(), "Meant".into(), 64).unwrap();
        let info = s.model_info().unwrap();
        assert_eq!(info.texture_sets, ["Shared", "Spare material"]);
        assert_eq!(
            info.submeshes.iter().map(|m| (m.name.as_str(), m.texture_set)).collect::<Vec<_>>(),
            [("Left", 0), ("Right", 0), ("Spare", 1)]
        );
        let pixels = [
            [[22, 77, 118, 255], [43, 43, 43, 255], [151, 151, 151, 255]],
            [[190, 70, 33, 255], [125, 125, 125, 255], [15, 15, 15, 255]],
        ]
        .map(|part| part.map(|p| p.repeat(64 * 64)));
        for (part, channels) in pixels.iter().enumerate() {
            for (channel, rgba) in channels.iter().enumerate() {
                assert!(s.set_model_texture(part as u32, channel as u32, rgba.clone()));
            }
        }
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MEANT MESH SHOW UNLOCK GPU");
        }
        frame(&s, 200);
        s.pick_submesh(0);
        for i in 0..3 {
            s.set_submesh_hidden(i, true);
            s.set_submesh_locked(i, true);
        }
        for i in 0..2 {
            s.set_texture_set_hidden(i, true);
            s.set_texture_set_locked(i, true);
        }
        let check = |hidden, locked, sets_hidden, sets_locked, why| {
            assert_eq!(s.submeshes_hidden(), hidden);
            assert_eq!(s.submeshes_locked(), locked);
            assert_eq!(s.texture_sets_hidden(), sets_hidden);
            assert_eq!(s.texture_sets_locked(), sets_locked);
            assert_eq!(s.why_blocked(), why);
            assert_eq!((s.texture_set(), s.model_channel()), (0, 0));
            assert_eq!(s.active_submeshes(), [0]);
            // Read the actual full-resolution current and parked maps through the export owner.
            assert_eq!(s.model_pixels().unwrap().pixels.as_slice(), pixels.as_slice());
        };
        let all = [true; 3];
        let except = [false, true, true];
        let sets = [true; 2];
        let other = [false, true];
        check(all, all, sets, sets, Some(MeshHidden));
        s.show_meant_meshes();
        check(except, all, other, sets, Some(MeshLocked));
        let before = (s.steps_ahead(), s.info().revision);
        s.show_meant_meshes();
        assert_eq!((s.steps_ahead(), s.info().revision), before, "already shown is not a step");
        s.unlock_meant_meshes();
        check(except, except, other, other, None);
        let before = (s.steps_ahead(), s.info().revision);
        s.unlock_meant_meshes();
        assert_eq!((s.steps_ahead(), s.info().revision), before, "already unlocked is not a step");

        assert_eq!(s.undo().as_deref(), Some("Unlock mesh"));
        check(except, all, other, sets, Some(MeshLocked));
        assert_eq!(s.undo().as_deref(), Some("Show Submesh"));
        check(all, all, sets, sets, Some(MeshHidden));
        assert_eq!(s.redo().as_deref(), Some("Show Submesh"));
        check(except, all, other, sets, Some(MeshLocked));
        assert_eq!(s.redo().as_deref(), Some("Unlock mesh"));
        check(except, except, other, other, None);

        // Unlock is also enough on its own even if a mesh remains hidden. The old explicit
        // combined entry point still clears both kinds and still takes just one step.
        s.undo();
        s.undo();
        s.unlock_meant_meshes();
        check(all, except, sets, other, Some(MeshHidden));
        assert_eq!(s.undo().as_deref(), Some("Unlock mesh"));
        check(all, all, sets, sets, Some(MeshHidden));
        s.free_meant_meshes();
        check(except, except, other, other, None);
        assert_eq!(s.undo().as_deref(), Some("Show Submesh"));
        check(all, all, sets, sets, Some(MeshHidden));

        // The real dialog can offer Unlock with a visible, locked mesh amongst hidden picks.
        s.show_meant_meshes();
        assert!(s.pick_more_submeshes(1));
        assert_eq!(s.active_submeshes(), [0, 1]);
        assert_eq!(s.why_blocked(), Some(MeshLocked));
        s.unlock_meant_meshes();
        assert_eq!(s.submeshes_hidden(), except);
        assert_eq!(s.submeshes_locked(), [false, false, true]);
        assert_eq!(s.texture_sets_hidden(), other);
        assert_eq!(s.texture_sets_locked(), other);
        assert_eq!(s.why_blocked(), None);
        assert_eq!(s.model_pixels().unwrap().pixels.as_slice(), pixels.as_slice());
        assert_eq!(s.model_info().unwrap(), info);
        assert_eq!(s.shared.lock().gpu.as_ref().unwrap().errors(), 0);
        eprintln!(
            "NATIVE MEANT MESH SHOW UNLOCK EXECUTED: separate flags, undo, preserved maps and mixed picked meshes"
        );
    }

    /// A pen stroke on the model with `tool`, from (`x0`, `y`) to (`x1`, `y`).
    fn tool_across(s: &CanvasSession, tool: crate::ToolKind, x0: f32, x1: f32, y: f32, t: f64) {
        s.shared.lock().tool = tool;
        pen_across(s, x0, x1, y, t);
    }

    /// The texels of the current set that aren't `like`, with the left half of the texture's
    /// colour most changed, red first.
    fn texels(s: &CanvasSession) -> Vec<[u8; 4]> {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        canvas.render(gpu, &mut st.doc, None);
        canvas.read_composite(gpu).unwrap().as_chunks::<4>().0.to_vec()
    }

    #[test]
    fn native_refused_model_smudge_baseline_does_not_accept_previous_screen_pixels() {
        let s = CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Two".into(), 128).unwrap();
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MODEL SMUDGE BASELINE");
        }
        frame(&s, 200);
        let initial = texels(&s);
        s.set_color(1.0, 0.0, 0.0);
        pen_across(&s, 55.0, 80.0, 100.0, 0.0);
        let warm = {
            let mut st = s.shared.lock();
            let st = &mut *st;
            let gpu = st.gpu.as_ref().unwrap();
            let id = st.doc.current();
            let canvas = st.canvas.as_mut().unwrap();
            canvas.render(gpu, &mut st.doc, None);
            let layer = canvas.layer_view(id).unwrap().clone();
            let scene = st.scene.as_mut().unwrap();
            let seen = scene.see_layer(gpu, &layer, st.window_size).unwrap();
            let pixels = menrva_gpu::read_texture(gpu, seen.texture(), 200, 200).unwrap();
            let (doc, screen) = scene.screen.as_ref().unwrap();
            assert_eq!(screen.read_layer(gpu, doc.current()).unwrap(), pixels);
            pixels
        };
        assert!(warm.as_chunks::<4>().0.iter().any(|p| p[0] > 200 && p[2] < 100));
        // Replace the actual texture set's artwork, not the scratch
        // layer in the screen canvas, with a blue band.
        assert_model_history_move(&s, true, false);
        assert_eq!(texels(&s), initial);
        s.set_color(0.0, 0.0, 1.0);
        pen_across(&s, 55.0, 80.0, 100.0, 500.0);
        let blue = texels(&s);
        assert!(blue.iter().any(|p| p[2] > 200 && p[0] < 100));
        assert!(!blue.iter().any(|p| p[0] > 200 && p[2] < 100));

        let screen_pixels = || {
            let st = s.shared.lock();
            let (doc, screen) = st.scene.as_ref().unwrap().screen.as_ref().unwrap();
            screen.read_layer(st.gpu.as_ref().unwrap(), doc.current()).unwrap()
        };
        assert_eq!(screen_pixels(), warm, "actual previous red scratch belongs to a different layer observation");
        let expected_blue = {
            // Independent real draw of the current texture set's layer
            // into a fresh texture; do NOT overwrite the warm scratch.
            let mut st = s.shared.lock();
            let st = &mut *st;
            let gpu = st.gpu.as_ref().unwrap();
            let layer = st.canvas.as_ref().unwrap().layer_view(st.doc.current()).unwrap().clone();
            let scene = st.scene.as_mut().unwrap();
            scene.tell_view_what_takes_paint();
            let part = scene.current;
            let view = scene.view.as_mut().unwrap();
            let image = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("independent blue seen layer"),
                size: wgpu::Extent3d { width: 200, height: 200, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let mut e = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("independent blue seen draw") });
            view.draw_seen(gpu, &mut e, part, &layer, &image.create_view(&Default::default()), 200, 200);
            gpu.queue.submit([e.finish()]);
            menrva_gpu::read_texture(gpu, &image, 200, 200).unwrap()
        };
        assert_ne!(expected_blue, warm);
        assert!(expected_blue.as_chunks::<4>().0.iter().any(|p| p[2] > 200 && p[0] < 100));
        assert_eq!(screen_pixels(), warm);
        s.shared.lock().tool = crate::ToolKind::Smudge;
        let history = || {
            let st = s.shared.lock();
            let c = st.canvas.as_ref().unwrap();
            (c.steps_made(), c.undo_step(), c.redo_step(), c.strokes_ended(), st.strokes, st.info.strokes)
        };
        let before = history();
        s.shared.lock().scene.as_mut().unwrap().refuse_seen_baseline = true;
        s.touch_down(7, PointerKind::Stylus, vec![sample(65.0, 100.0, 1000.0)]);
        {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            assert!(st.stroke.is_none() && !scene.stroking && !scene.ending && scene.laying.is_none());
            assert!(st.canvas.as_ref().unwrap().stroke_tool().is_none());
            assert!(scene.screen.as_ref().unwrap().1.stroke_tool().is_none());
        }
        frame(&s, 200);
        s.touch_move(7, vec![sample(77.0, 100.0, 1080.0)]);
        s.touch_up(7, vec![sample(88.0, 100.0, 1170.0)]);
        frame(&s, 200);
        assert_eq!(history(), before, "refused baseline accepts no stroke or undo step");
        assert_eq!(texels(&s), blue, "the artwork is untouched");
        assert_eq!(screen_pixels(), warm, "only the coupled producer/copy submission was refused");

        s.shared.lock().scene.as_mut().unwrap().refuse_seen_baseline = false;
        s.touch_down(7, PointerKind::Stylus, vec![sample(65.0, 100.0, 2000.0)]);
        {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            assert!(st.stroke.is_some() && scene.stroking);
            let gpu = st.gpu.as_ref().unwrap();
            let seen = scene.laying.as_ref().unwrap();
            assert_eq!(menrva_gpu::read_texture(gpu, seen.texture(), 200, 200).unwrap(), expected_blue);
        }
        frame(&s, 200);
        let at = |i: u32| 65.0 + 23.0 * i as f32 / 20.0;
        s.touch_move(7, (1..20).map(|i| sample(at(i), 100.0, 2000.0 + f64::from(i) * 8.0)).collect());
        frame(&s, 200);
        s.touch_up(7, vec![sample(88.0, 100.0, 2170.0)]);
        frame(&s, 200);
        let after = texels(&s);
        assert_ne!(after, blue);
        assert!(!after.iter().any(|p| p[0] > 200 && p[2] < 100), "no stale red can be dragged");
        let ended = history();
        assert_eq!(ended.0, before.0 + 1);
        assert_eq!(ended.3, before.3 + 1);
        assert_eq!(ended.4, before.4.wrapping_add(1));
        assert_eq!(ended.5, before.5.saturating_add(1));
        assert_model_history_move(&s, true, false);
        assert_eq!(texels(&s), blue);
        assert_model_history_move(&s, false, false);
        assert_eq!(texels(&s), after);
    }

    #[test]
    fn a_smudge_on_a_model_only_drags_paint_the_way_it_goes() {
        let s = CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Two".into(), 128).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        s.set_color(1.0, 0.0, 0.0);
        pen_across(&s, 40.0, 80.0, 100.0, 0.0);
        let before = texels(&s);
        let side = 128usize;
        let band = (0..side).find(|y| before[y * side..(y + 1) * side].iter().any(|p| p[1] < 200)).unwrap();
        assert!(band > 30, "{band}");
        // down the model, across the band
        s.shared.lock().tool = crate::ToolKind::Smudge;
        let (x, top, bottom, t) = (60.0, 70.0, 130.0, 1000.0);
        s.touch_down(7, PointerKind::Stylus, vec![sample(x, top, t)]);
        frame(&s, 200);
        let at = |i: u32| top + (bottom - top) * i as f32 / 20.0;
        s.touch_move(7, (1..20).map(|i| sample(x, at(i), t + f64::from(i) * 8.0)).collect());
        frame(&s, 200);
        s.touch_up(7, vec![sample(x, bottom, t + 170.0)]);
        frame(&s, 200);
        let after = texels(&s);
        // what lies before the band stays bare, and what lies past it takes some on
        let upper = (band - 4) * side;
        assert_eq!(before[..upper], after[..upper]);
        let last_row = &after[(side - 8) * side..(side - 7) * side];
        assert!(last_row.iter().any(|p| p[1] < 250), "nothing was dragged past the band");
    }

    #[test]
    fn a_smudge_on_a_model_drags_what_is_painted_along_its_surface() {
        let s = CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Two".into(), 128).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        s.set_color(1.0, 0.0, 0.0);
        // a red band on the left mesh, then a smudge across it, on and off it
        pen_across(&s, 55.0, 80.0, 100.0, 0.0);
        let before = texels(&s);
        let red = |t: &[[u8; 4]]| t.iter().filter(|p| p[0] > 200 && p[1] < 120).count();
        let pink = |t: &[[u8; 4]]| t.iter().filter(|p| p[1] < 245 && p[1] >= 40).count();
        tool_across(&s, crate::ToolKind::Smudge, 65.0, 88.0, 100.0, 1000.0);
        let after = texels(&s);
        assert_ne!(before, after);
        assert!(pink(&after) > pink(&before), "{} from {}", pink(&after), pink(&before));
        assert!(after.iter().all(|p| p[3] == 255), "the base layer stays opaque");
        // one undo step, whole
        s.undo();
        assert_eq!(texels(&s), before);
        s.redo();
        assert_eq!(texels(&s), after);
        assert!(red(&after) > 0);
        // the right mesh, and what the smudge didn't reach, are as they were
        let side = 128usize;
        let right = |t: &[[u8; 4]]| {
            t.iter().enumerate().filter(|(i, _)| i % side >= side / 2).map(|(_, p)| *p).collect::<Vec<_>>()
        };
        assert_eq!(right(&before), right(&after));
    }

    #[test]
    fn fills_and_adjustments_keep_to_the_mesh_picked() {
        let s = CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Two".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        let base = s.layers().first().unwrap().id;
        s.set_color(1.0, 0.0, 0.0);
        // with nothing picked a fill reaches the whole set
        assert!(s.fill_layer(base));
        frame(&s, 200);
        let (left, right) = painted_halves(&s);
        assert!(left > 500 && right > 500, "{left} {right}");
        s.undo();
        // the left mesh picked, the right stays as it was
        s.pick_submesh(0);
        assert!(s.fill_layer(base));
        frame(&s, 200);
        let (left, right) = painted_halves(&s);
        // (it reaches two texels past its edge, as a stroke does: two columns, here)
        assert!(left > 500 && right <= 2 * 64, "{left} {right}");
        s.undo();
        // an adjustment too, and it leaves no selection behind
        let paint = s.add_layer();
        assert!(s.fill_layer(paint));
        s.pick_submesh(1);
        frame(&s, 200);
        assert!(s.adjustment_start(crate::Adjustment::Hsb));
        s.adjustment_hsb(0.7, 0.5, 0.5);
        frame(&s, 200);
        assert!(s.adjustment_end(true));
        frame(&s, 200);
        assert!(!s.has_selection());
        let t = texels(&s);
        let (red, turned) =
            (t.iter().filter(|p| p[0] > 200 && p[2] < 40).count(), t.iter().filter(|p| p[2] > 100).count());
        assert!(red > 500 && turned > 500, "{red} {turned}");
        // a clear keeps to it as well
        s.clear_layer();
        frame(&s, 200);
        assert!(texels(&s).iter().filter(|p| p[0] > 200 && p[2] < 40).count() > 500);
    }

    #[test]
    fn a_channels_content_is_replaced_by_a_picture_as_an_undo_step() {
        let s = CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Two".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        let base = s.layers().first().unwrap().id;
        let grey = crate::layers::ThumbnailImage { width: 2, height: 2, rgba: [128u8, 128, 128, 255].repeat(4) };
        assert!(s.replace_material_map(base, 1, grey));
        assert_eq!((s.model_channel(), s.channel_tile_chosen()), (1, true));
        frame(&s, 200);
        assert!(texels(&s).iter().all(|p| p[0] == 128 && p[3] == 255));
        s.undo();
        assert!(texels(&s).iter().all(|p| p[0] != 128));
    }

    #[test]
    fn the_reference_window_has_a_camera_of_its_own_on_the_model() {
        let s = CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Two".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        let first = s.reference_model_picture(64).unwrap();
        let seen = s.shared.lock().scene.as_ref().unwrap().orbit();
        s.reference_model_turn(30.0, 0.0, 300.0);
        let turned = s.reference_model_picture(64).unwrap();
        assert_ne!(first.rgba, turned.rgba);
        assert_eq!(s.shared.lock().scene.as_ref().unwrap().orbit(), seen);
        // shown flat, it still shows what is painted
        s.set_model_flat(true);
        s.set_color(1.0, 0.0, 0.0);
        let base = s.layers().first().unwrap().id;
        assert!(s.fill_layer(base));
        let painted = s.reference_model_picture(64).unwrap();
        assert_ne!(painted.rgba, turned.rgba);
    }

    #[test]
    fn actual_reference_camera_turn_refuses_malformed_width_noop_and_f32_eye_collapse() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Reference camera".into(), 64)
            .unwrap();
        let initial = super::Orbit { target: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], distance: 6.0, fov: 0.7 };
        let install = |orbit| {
            let mut st = s.shared.lock();
            assert!(st.gpu.is_none());
            let scene = st.scene.as_mut().unwrap();
            scene.orbit = Some(orbit);
            scene.reference_orbit = None;
        };
        let choices = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            (scene.orbit(), scene.reference_orbit, st.revision)
        };
        let former_turn = |first: super::Orbit, dx: f32, dy: f32, side: f32| {
            let mut next = first;
            next.turn(dx, dy, (dx * dx + dy * dy).sqrt() / side.max(1.0) * super::TURN_PER_SIDE);
            next
        };
        install(initial);
        let original = choices();
        assert!(super::usable_model_camera(&initial, (1, 1)));
        // The previous width expression actually produced a different, valid
        // rotation when given NaN, zero or a negative side.
        for side in [f32::NAN, 0.0, -1.0, f32::NEG_INFINITY] {
            assert_ne!(former_turn(initial, 1.0, 0.5, side), initial);
        }
        for (dx, dy, side) in [
            (1.0, 0.5, f32::NAN),
            (1.0, 0.5, f32::INFINITY),
            (1.0, 0.5, f32::NEG_INFINITY),
            (1.0, 0.5, -1.0),
            (1.0, 0.5, 0.0),
            (0.0, 0.0, 300.0),
            (f32::NAN, 1.0, 300.0),
            (1.0, f32::INFINITY, 300.0),
            (f32::MAX, f32::MAX, 300.0),
        ] {
            s.reference_model_turn(dx, dy, side);
            assert_eq!(choices(), original, "refusal must not freeze an independent camera");
        }

        // Here the f32 spacing is exactly 8 in each direction: before the
        // turn the eye has a representable z displacement, but afterward
        // all three back components are smaller than half that spacing.
        let distant = super::Orbit { target: [100_663_296.0; 3], ..initial };
        assert!(super::usable_model_camera(&distant, (1, 1)));
        assert_ne!(distant.eye(), distant.target);
        let collapsed = former_turn(distant, 15.0, 15.0, 200.0);
        assert!(collapsed.rotation.into_iter().all(f32::is_finite));
        assert_eq!(collapsed.eye(), collapsed.target);
        assert!(!super::usable_model_camera(&collapsed, (1, 1)));
        install(distant);
        let before = choices();
        s.reference_model_turn(15.0, 15.0, 200.0);
        assert_eq!(choices(), before);

        // Positive geometry keeps the exact former trackball arithmetic,
        // including a legitimate subpixel logical width.
        install(initial);
        let expected = former_turn(initial, 0.1, 0.2, 0.5);
        assert!(super::usable_model_camera(&expected, (1, 1)));
        s.reference_model_turn(0.1, 0.2, 0.5);
        assert_eq!(choices(), (Some(initial), Some(expected), original.2));
        s.reference_model_turn(1.0, 0.5, f32::NAN);
        assert_eq!(choices(), (Some(initial), Some(expected), original.2));

        // A later collapse of an already independent camera must keep its
        // previous admitted orbit rather than falling back to the main one.
        install(initial);
        s.shared.lock().scene.as_mut().unwrap().reference_orbit = Some(distant);
        let before = choices();
        s.reference_model_turn(15.0, 15.0, 200.0);
        assert_eq!(choices(), before);
    }

    #[test]
    fn actual_reference_picture_keeps_admitted_orientation_and_ignores_invalid_turns() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Reference".into(), 64).unwrap();
        assert!(s.set_model_texture(0, 0, [182u8, 120, 65, 255].repeat(64 * 64)));
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE REFERENCE CAMERA GPU");
        }
        frame(&s, 200);
        s.choose_channel_tile(1);
        frame(&s, 200);
        s.set_color(1.0, 1.0, 1.0);
        dab(&s);
        let paint = s.model_pixels().unwrap().pixels;
        frame(&s, 200);
        let reference = || s.shared.lock().scene.as_ref().unwrap().reference_orbit;
        let owner = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let canvas = st.canvas.as_ref().unwrap();
            (
                scene.orbit().unwrap(),
                scene.current,
                scene.channel,
                scene.tile_chosen,
                st.doc.clone(),
                st.color,
                canvas.id(),
                (canvas.steps_made(), canvas.undo_step(), canvas.redo_step()),
                st.revision,
            )
        };
        let original_main = owner().0;
        assert_eq!(reference(), None);
        s.reference_model_turn(1.0, 0.5, f32::NAN);
        s.reference_model_turn(0.0, 0.0, 300.0);
        assert_eq!(reference(), None);
        s.turn_model(12.0, -3.0);
        frame(&s, 200);
        let before = owner();
        assert_ne!(before.0, original_main);
        let first = s.reference_model_picture(96).unwrap();
        assert_eq!(reference(), Some(before.0), "the first picture follows the still-current main camera");
        for (dx, dy, side) in [
            (40.0, 10.0, f32::NAN),
            (40.0, 10.0, 0.0),
            (40.0, 10.0, -300.0),
            (40.0, 10.0, f32::INFINITY),
            (0.0, 0.0, 300.0),
            (f32::MAX, f32::MAX, 300.0),
        ] {
            s.reference_model_turn(dx, dy, side);
            assert_eq!(reference(), Some(before.0));
            assert_eq!(s.reference_model_picture(96).unwrap().rgba, first.rgba);
        }
        let mut expected = before.0;
        let (dx, dy, side) = (30.0f32, 8.0f32, 300.0f32);
        expected.turn(dx, dy, (dx * dx + dy * dy).sqrt() / side * super::TURN_PER_SIDE);
        s.reference_model_turn(dx, dy, side);
        assert_eq!(reference(), Some(expected));
        let turned = s.reference_model_picture(96).unwrap();
        assert_ne!(turned.rgba, first.rgba, "the effective trackball turn changes the actual picture");
        s.reference_model_turn(dx, dy, f32::NAN);
        assert_eq!(reference(), Some(expected));
        assert_eq!(s.reference_model_picture(96).unwrap().rgba, turned.rgba);
        assert_eq!(owner(), before);
        assert_eq!(s.model_pixels().unwrap().pixels, paint);
        eprintln!("NATIVE REFERENCE CAMERA EXECUTED: actual independent picture, exact refusal and paint owner");
    }

    #[test]
    fn a_model_left_showing_itself_in_the_reference_window_opens_on_it_again() {
        let s = CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Two".into(), 64).unwrap();
        let mut window = s.reference_window();
        assert_eq!(window.shows, crate::ReferenceShows::Canvas);
        window.shown = true;
        window.shows = crate::ReferenceShows::Model;
        s.set_reference_window(window);
        assert_eq!(s.reference_window(), window);
        let dir = std::env::temp_dir().join(format!("procraft-model-reference-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.to_string_lossy().into_owned();
        s.save(path.clone()).unwrap();
        assert_eq!(CanvasSession::open(path.clone()).unwrap().reference_window(), window);
        // and in the model's own file
        let shared = std::env::temp_dir().join(format!("procraft-model-reference-{}.procraft", std::process::id()));
        let unpacked = std::env::temp_dir().join(format!("procraft-model-reference-in-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&unpacked);
        s.export_model_artwork(path.clone(), shared.to_string_lossy().into_owned()).unwrap();
        assert!(crate::unpack_model_artwork(
            shared.to_string_lossy().into_owned(),
            unpacked.to_string_lossy().into_owned()
        ));
        let opened = CanvasSession::open(unpacked.to_string_lossy().into_owned()).unwrap();
        assert_eq!(opened.reference_window().shows, crate::ReferenceShows::Model);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&unpacked);
        let _ = std::fs::remove_file(&shared);
    }

    #[test]
    fn gallery_share_model_kind_checks_membership_and_does_not_treat_missing_as_flat() {
        let dir = std::env::temp_dir().join(format!("menrva-checked-share-kind-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(super::gallery_share_model_kind(&dir).is_err());
        std::fs::write(dir.join("artwork.json"), b"{}").unwrap();
        assert!(!super::gallery_share_model_kind(&dir).unwrap());
        std::fs::create_dir(dir.join("nested")).unwrap();
        std::fs::write(dir.join("nested/model.obj"), b"ignored").unwrap();
        assert!(!super::gallery_share_model_kind(&dir).unwrap());
        std::fs::write(dir.join("model.OBJ"), b"marker").unwrap();
        assert!(super::gallery_share_model_kind(&dir).unwrap());
        assert!(crate::holds_model(dir.to_string_lossy().into_owned()));
        std::fs::remove_file(dir.join("model.OBJ")).unwrap();
        assert!(!super::gallery_share_model_kind(&dir).unwrap());
        assert!(!crate::holds_model(dir.to_string_lossy().into_owned()));
        assert!(super::gallery_share_model_kind(&dir.join("artwork.json")).is_err());
        std::fs::remove_file(dir.join("artwork.json")).unwrap();
        std::fs::write(dir.join("model.obj"), b"marker alone").unwrap();
        assert!(super::gallery_share_model_kind(&dir).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(super::gallery_share_model_kind(&dir).is_err());
    }

    #[test]
    fn a_saved_models_artwork_is_shared_whole_and_no_other_is() {
        let folder = std::env::temp_dir().join(format!("procraft-model-shared-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let at = |name: &str| folder.join(name).to_string_lossy().into_owned();
        let s = CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Two".into(), 64).unwrap();
        s.save(at("model")).unwrap();
        CanvasSession::new(64, 64).save(at("flat")).unwrap();
        assert!(crate::holds_model(at("model")));
        assert!(!crate::holds_model(at("flat")) && !crate::holds_model(at("nothing")));

        assert!(crate::share_model_artwork(at("model"), at("model.procraft")).unwrap());
        assert_eq!(crate::zip_file_kind(at("model.procraft")), crate::ZipKind::ModelArtwork);
        assert!(crate::unpack_model_artwork(at("model.procraft"), at("back")));
        let back = CanvasSession::open(at("back")).unwrap();
        assert_eq!(back.texture_set_stats().len(), s.texture_set_stats().len());
        // another artwork is left to the package it is written as
        assert!(!crate::share_model_artwork(at("flat"), at("flat.procraft")).unwrap());
        assert!(!folder.join("flat.procraft").exists());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_saved_model_turns_in_the_gallerys_preview_without_a_window() {
        let s = CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Two".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        let dir = std::env::temp_dir().join(format!("procraft-model-preview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.to_string_lossy().into_owned();
        s.save(path.clone()).unwrap();
        assert!(crate::project::artwork_plays(path.clone()));
        let opened = CanvasSession::open(path).unwrap();
        assert!(opened.draw_without_window());
        let a = opened.model_preview_picture(0, 64).unwrap();
        let b = opened.model_preview_picture(opened.model_preview_frames() / 4, 64).unwrap();
        assert_eq!(a.rgba.len(), 64 * 64 * 4);
        assert_ne!(a.rgba, b.rgba);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_model_warns_once_of_what_painting_it_may_not_go_well_with() {
        use super::ModelWarning::{OverlappingUvs, RepeatingTextures};
        let open = |text: &str| {
            CanvasSession::open_model(text.as_bytes().to_vec(), "m.obj".into(), Vec::new(), "M".into(), 64).unwrap()
        };
        let s = open(TWO_MESHES);
        assert_eq!(s.take_model_warnings(), []);
        // every face of the cube covers the whole texture
        let s = open(CUBE);
        assert_eq!(s.take_model_warnings(), [OverlappingUvs]);
        assert_eq!(s.take_model_warnings(), []);
        // coordinates past the texture's edge
        let tiled = TWO_MESHES.replace("vt 1 1", "vt 2 1");
        let s = open(&tiled);
        assert!(s.take_model_warnings().contains(&RepeatingTextures));
    }

    #[test]
    fn a_models_artwork_goes_out_as_one_file_and_comes_back_whole() {
        let s = CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Two".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        pen_across(&s, 40.0, 160.0, 100.0, 0.0);
        s.set_submesh_locked(1, true);
        let painted = painted_halves(&s);
        let work = std::env::temp_dir().join(format!("procraft-model-artwork-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&work);
        let (dir, file, again) = (work.join("artwork"), work.join("Two.procraft"), work.join("again"));
        std::fs::create_dir_all(&work).unwrap();
        let path = |p: &std::path::Path| p.to_string_lossy().into_owned();
        s.export_model_artwork(path(&dir), path(&file)).unwrap();
        assert_eq!(crate::zip_file_kind(path(&file)), crate::ZipKind::ModelArtwork);
        assert!(super::unpack_model_artwork(path(&file), path(&again)));
        let opened = CanvasSession::open(path(&again)).unwrap();
        assert!(shown(&opened));
        frame(&opened, 200);
        assert_eq!(opened.model_info().unwrap().submeshes.len(), 2);
        assert_eq!(opened.submeshes_locked(), [false, true]);
        assert_eq!(painted_halves(&opened), painted);
        // a file that isn't one is left alone, and nothing leaves the folder given
        let mut zip = menrva_engine::zip::ZipWriter::new();
        zip.add("artwork.json", b"{}");
        zip.add("model.obj", b"");
        zip.add("../outside.txt", b"x");
        std::fs::write(work.join("sly.procraft"), zip.finish()).unwrap();
        assert!(super::unpack_model_artwork(path(&work.join("sly.procraft")), path(&work.join("sly"))));
        assert!(!work.join("outside.txt").exists());
        assert!(!super::unpack_model_artwork(path(&work.join("artwork/artwork.json")), path(&work.join("no"))));
        let _ = std::fs::remove_dir_all(&work);
    }

    const TWO_SETS: &str = "v -2 -1 0\nv -0.2 -1 0\nv -0.2 1 0\nv -2 1 0\nv 0.2 -1 0\nv 2 -1 0\nv 2 1 0\nv 0.2 1 0\n\
                            vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n\
                            usemtl a\no A\nf 1/1 2/2 3/3 4/4\nusemtl b\no B\nf 5/1 6/2 7/3 8/4\n";

    #[test]
    fn model_map_import_admission_keeps_each_pending_receivers_exact_profile() {
        use menrva_engine::{
            cms::{CanvasIcc, IccProfile},
            profile::Profile,
        };
        use std::sync::Arc;
        let obj = format!("mtllib maps.mtl\n{TWO_SETS}");
        let mtl = b"newmtl a\nKd .5 .25 .8\nmap_Kd source.png\nmap_Pr source.png\nmap_Pm source.png\n\
                    newmtl b\nKd .5 .25 .8\nmap_Kd source.png\nmap_Pr source.png\nmap_Pm source.png\n";
        let source = [200u8, 100, 50, 255].repeat(64 * 64);
        let plain_png = crate::project::png_of(64, 64, &source).unwrap();
        assert!(crate::tagged_png::model_colour_srgb_png(&plain_png));
        let files = vec![
            ModelFile { name: "maps.mtl".into(), bytes: mtl.to_vec() },
            ModelFile { name: "source.png".into(), bytes: plain_png },
        ];
        let s = CanvasSession::open_model(obj.into_bytes(), "maps.obj".into(), files, "Profiles".into(), 64).unwrap();
        assert_eq!(s.model_info().unwrap().texture_sets, ["a", "b"]);
        assert!(s.set_new_profile(Profile::DisplayP3.name().to_owned()));
        // Exact owned ICC, not resolved by its shared descriptive name. This is
        // the same internal owner shape assigned by the public RGB profile API.
        let custom = Arc::new(IccProfile::parse(&menrva_engine::icc::icc(Profile::Srgb)).unwrap());
        s.shared.lock().doc.assign_profile(Profile::DisplayP3, Some(CanvasIcc(custom.clone())));
        let assert_colour = || {
            let st = s.shared.lock();
            assert_eq!(st.doc.profile, Profile::DisplayP3);
            assert!(Arc::ptr_eq(&st.doc.icc.as_ref().unwrap().0, &custom), "exact receiver-owned ICC retained");
        };
        s.set_model_channel(1);
        assert_eq!(s.profile(), Profile::Srgb.name());
        assert!(s.set_new_profile(Profile::SrgbV4Appearance.name().to_owned()));
        s.set_model_channel(2);
        assert_eq!(s.profile(), Profile::Srgb.name(), "a new scalar role does not inherit another role's profile");
        s.set_model_channel(0);
        assert_colour();
        s.choose_texture_set(1);
        assert_eq!(s.profile(), Profile::Srgb.name(), "another part does not inherit this Color profile");
        s.choose_texture_set(0);
        assert_colour();
        s.set_model_channel(1);
        assert_eq!(s.profile(), Profile::SrgbV4Appearance.name());
        assert!(s.shared.lock().doc.icc.is_none());
        // One actual authored PNG feeds the six mapped roles. Only the second
        // part has the admitted plain-sRGB Color destination. The first's owned
        // profile therefore takes the existing untinted route, as do scalar maps.
        assert_eq!(s.load_model_textures(), 6);
        let tinted = [99u8, 19, 38, 255].repeat(64 * 64); // independent IEC sRGB + Kd numeric control
        let expected = [[source.clone(), source.clone(), source.clone()], [tinted, source.clone(), source.clone()]];
        let base = super::base_layer();
        {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            assert!(st.gpu.is_none());
            for (part, channels) in expected.iter().enumerate() {
                for (channel, want) in channels.iter().enumerate() {
                    let pending = if (part, channel) == (scene.current, scene.channel) {
                        st.pending_pixels.clone()
                    } else if channel == 0 {
                        scene.sets[part].as_ref().unwrap().pending_with_fill()
                    } else {
                        scene.channels[part][channel - 1].as_ref().unwrap().pending_with_fill()
                    };
                    let (_, opened) = pending.into_iter().find(|(id, _)| *id == base).unwrap();
                    assert_eq!(&opened.pixels(64, 64).unwrap(), want, "actual source admission {part}:{channel}");
                }
            }
        }
        let dir = std::env::temp_dir().join(format!(
            "menrva-model-map-profile-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let path = dir.to_string_lossy().into_owned();
        s.save(path.clone()).unwrap();
        assert_eq!(s.model_channel(), 1);
        assert_eq!(s.profile(), Profile::SrgbV4Appearance.name(), "temporary Color save restores scalar profile");
        s.set_model_channel(0);
        assert_colour();
        assert_raster_install_reopened(&dir, &expected, base);
        let again = CanvasSession::open(path).unwrap();
        {
            let st = again.shared.lock();
            assert_eq!(st.doc.profile, Profile::DisplayP3);
            assert_eq!(st.doc.icc.as_ref().unwrap().0.bytes, custom.bytes, "exact persisted ICC bytes");
        }
        again.set_model_channel(1);
        assert_eq!(again.profile(), Profile::SrgbV4Appearance.name());
        again.set_model_channel(2);
        assert_eq!(again.profile(), Profile::Srgb.name());
        again.set_model_channel(0);
        assert_eq!(again.shared.lock().doc.icc.as_ref().unwrap().0.bytes, custom.bytes);
        again.choose_texture_set(1);
        assert_eq!(again.profile(), Profile::Srgb.name());
    }

    #[test]
    fn model_profile_channel_switches_preserve_raw_numeric_maps_and_real_history() {
        use menrva_engine::profile::Profile;
        let s = CanvasSession::open_model(TWO_SETS.into(), "two.obj".into(), Vec::new(), "Profile history".into(), 64)
            .unwrap();
        let base = super::base_layer();
        let mut expected: [[Vec<u8>; 3]; 2] =
            std::array::from_fn(|p| std::array::from_fn(|k| raster_install_pattern(p, k, 0)));
        for (p, channels) in expected.iter().enumerate() {
            for (k, rgba) in channels.iter().enumerate() {
                assert!(s.set_model_texture(p as u32, k as u32, rgba.clone()));
            }
        }
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MODEL PROFILE HISTORY GPU");
        }
        frame(&s, 200);
        let history = || {
            let st = s.shared.lock();
            let c = st.canvas.as_ref().unwrap();
            (c.id(), c.steps_made(), c.steps_ahead(), c.undo_step(), c.redo_step())
        };
        let finish_history = || {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap().clone();
            st.canvas.as_mut().unwrap().render_finished(&gpu, &mut st.doc);
        };
        let before_colour = history();
        assert!(s.change_profile(Profile::DisplayP3.name().to_owned()));
        finish_history();
        let colour_history = history();
        assert_eq!(
            colour_history,
            (before_colour.0, before_colour.1 + 1, (before_colour.2.0 + 1, 0), Some(before_colour.1 + 1), None)
        );
        s.set_model_channel(1);
        assert_eq!(s.profile(), Profile::Srgb.name());
        let before_rough = history();
        assert!(s.change_profile(Profile::SrgbV4Appearance.name().to_owned()));
        finish_history();
        let rough_history = history();
        assert_eq!(
            rough_history,
            (before_rough.0, before_rough.1 + 1, (before_rough.2.0 + 1, 0), Some(before_rough.1 + 1), None)
        );
        s.set_model_channel(2);
        assert_eq!(s.profile(), Profile::Srgb.name());
        let metal_history = history();
        // Same asymmetric opaque numeric sample into all roles, without a
        // color-space conversion or implicit gray rewrite of layer contents.
        let raw = [230u8, 40, 91, 255].repeat(64 * 64);
        for (k, expected) in expected[0].iter_mut().enumerate() {
            *expected = raw.clone();
            assert!(s.set_model_texture(0, k as u32, raw.clone()));
        }
        frame(&s, 200);
        let exported = || s.model_pixels().unwrap().pixels;
        let picture = exported();
        let scalar = [84u8, 84, 84, 255].repeat(64 * 64); // 0.2126*230 + 0.7152*40 + 0.0722*91 = 84.0762
        assert_eq!(picture[0], [raw.clone(), scalar.clone(), scalar.clone()]);
        for (k, encoding, owner) in [
            (0, Profile::DisplayP3, colour_history),
            (1, Profile::SrgbV4Appearance, rough_history),
            (2, Profile::Srgb, metal_history),
        ] {
            s.set_model_channel(k);
            assert_eq!(s.profile(), encoding.name());
            assert_eq!(history(), owner, "same canvas and exact history retained on channel {k}");
            let st = s.shared.lock();
            assert_eq!(st.canvas.as_ref().unwrap().read_layer(st.gpu.as_ref().unwrap(), base).unwrap(), raw);
        }
        // Actual profile assignment history remains independently usable.
        for (k, encoding) in [(0, Profile::DisplayP3), (1, Profile::SrgbV4Appearance)] {
            s.set_model_channel(k);
            assert!(s.undo().is_some());
            assert_eq!(s.profile(), Profile::Srgb.name());
            assert_eq!(exported(), picture, "profile assignment undo does not replace raw raster edits");
            assert!(s.redo().is_some());
            assert_eq!(s.profile(), encoding.name());
            assert_eq!(exported(), picture);
        }
        assert_eq!(s.model_channel(), 1);
        let before = history();
        let dir = std::env::temp_dir().join(format!(
            "menrva-model-profile-history-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let path = dir.to_string_lossy().into_owned();
        s.save(path.clone()).unwrap();
        assert_eq!(s.model_channel(), 1);
        assert_eq!(s.profile(), Profile::SrgbV4Appearance.name());
        assert_eq!(history(), before);
        assert_raster_install_reopened(&dir, &expected, base);
        let again = CanvasSession::open(path).unwrap();
        assert_eq!(again.profile(), Profile::DisplayP3.name());
        if !shown(&again) {
            return eprintln!("SKIPPED NATIVE MODEL PROFILE REOPEN GPU (disk checks passed)");
        }
        frame(&again, 200);
        again.set_model_channel(1);
        assert_eq!(again.profile(), Profile::SrgbV4Appearance.name());
        again.set_model_channel(2);
        assert_eq!(again.profile(), Profile::Srgb.name());
        assert_eq!(again.model_pixels().unwrap().pixels, picture);
    }

    #[test]
    fn actual_model_save_visibility_thumbnail_matches_the_saved_look_before_window_frame() {
        let s = CanvasSession::open_model(TWO_SETS.into(), "two.obj".into(), Vec::new(), "Visible".into(), 64).unwrap();
        assert!(s.set_model_texture(0, 0, [170u8, 43, 62, 255].repeat(64 * 64)));
        assert!(s.set_model_texture(1, 0, [24u8, 126, 195, 255].repeat(64 * 64)));
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MODEL SAVE VISIBILITY GPU");
        }
        frame(&s, 200);
        let maps = s.model_pixels().unwrap().pixels;
        let dir = std::env::temp_dir().join(format!(
            "menrva-model-save-visibility-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let path = dir.to_string_lossy().into_owned();
        // No test helper calls scene_frame during this save. The headless fixture has no
        // running window; only the explicit rendered control below updates the view that way.
        let capture = || {
            let (look, doc, owner, steps, heads) = {
                let st = s.shared.lock();
                assert!(
                    st.frame_thread.is_none() && st.lapse_wanted.is_none(),
                    "no alternate scene frame before saving"
                );
                let scene = st.scene.as_ref().unwrap();
                let c = st.canvas.as_ref().unwrap();
                (
                    scene.look.clone(),
                    st.doc.clone(),
                    (scene.current, scene.channel),
                    scene.look_steps.len(),
                    (c.steps_ahead(), c.undo_step(), c.redo_step()),
                )
            };
            s.save(path.clone()).unwrap();
            {
                let st = s.shared.lock();
                let scene = st.scene.as_ref().unwrap();
                let c = st.canvas.as_ref().unwrap();
                assert_eq!(scene.look, look);
                assert_eq!(st.doc, doc);
                assert_eq!((scene.current, scene.channel), owner);
                assert_eq!(scene.look_steps.len(), steps);
                assert_eq!((c.steps_ahead(), c.undo_step(), c.redo_step()), heads);
            }
            let value: serde_json::Value =
                serde_json::from_slice(&std::fs::read(dir.join("artwork.json")).unwrap()).unwrap();
            let saved: super::SavedModel = serde_json::from_value(value["model"].clone()).unwrap();
            assert_eq!(saved.hidden, super::places(&look.hidden));
            assert_eq!(saved.sets_hidden, super::places(&look.sets_hidden));
            assert_eq!(saved.locked, super::places(&look.locked));
            assert_eq!(saved.sets_locked, super::places(&look.sets_locked));
            assert_eq!(saved.active, look.active);
            assert_eq!(saved.current, owner.0);
            crate::project::read_png(&dir.join("thumbnail.png"), super::THUMBNAIL_SIDE, super::THUMBNAIL_SIDE).unwrap()
        };
        // Independent of model_snapshot: the actual view after scene_frame, drawn at exactly
        // the saved thumbnail's size and in the same texture colour basis, not an image mock.
        let drawn = || {
            frame(&s, 200);
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap();
            let view = st.scene.as_mut().unwrap().view.as_mut().unwrap();
            let side = super::THUMBNAIL_SIDE;
            let [r, g, b] = crate::SURROUND;
            let pixels = view.picture(gpu, side, side, [f64::from(r), f64::from(g), f64::from(b), 1.0]).unwrap();
            let (_, _, picture) = crate::project::thumbnail(&pixels, side, side, side);
            picture
        };
        let different = |a: &[u8], b: &[u8]| {
            assert_eq!(a.len(), b.len());
            a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()).filter(|(a, b)| a != b).count()
        };
        let same = |actual: &[u8], want: &[u8]| assert_eq!(different(actual, want), 0, "saved thumbnail differs");
        let full = capture();
        same(&full, &drawn());

        s.set_submesh_hidden(0, true);
        let local = capture(); // immediately, before a model window frame
        assert!(different(&full, &local) > 200, "the left mesh must disappear on disk immediately");
        same(&local, &drawn());

        s.set_texture_set_hidden(1, true);
        let neither = capture();
        assert!(different(&local, &neither) > 200, "the remaining mesh must respect its parent texture set");
        same(&neither, &drawn());

        assert_eq!(s.undo().as_deref(), Some("Hide Texture Set"));
        same(&capture(), &local);
        same(&drawn(), &local);
        assert_eq!(s.undo().as_deref(), Some("Hide Submesh"));
        same(&capture(), &full);
        same(&drawn(), &full);
        assert_eq!(s.redo().as_deref(), Some("Hide Submesh"));
        same(&capture(), &local);
        same(&drawn(), &local);
        assert_eq!(s.redo().as_deref(), Some("Hide Texture Set"));
        same(&capture(), &neither);
        same(&drawn(), &neither);

        // Hidden is a look, not an edit to either material's underlying texture.
        assert_eq!(s.model_pixels().unwrap().pixels, maps);
        assert_eq!(s.shared.lock().gpu.as_ref().unwrap().errors(), 0);
        eprintln!("NATIVE MODEL SAVE VISIBILITY EXECUTED: exact saved thumbnail after local/set hide and undo/redo");
    }

    #[test]
    fn canvas_information_counts_a_models_layers_by_texture_set() {
        let s = CanvasSession::open_model(TWO_SETS.into(), "two.obj".into(), Vec::new(), "Two".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        let most = s.layer_stats().maximum;
        let used = |s: &CanvasSession| s.texture_set_stats().iter().map(|t| t.used).collect::<Vec<_>>();
        let names = s.texture_set_stats().into_iter().map(|t| t.name).collect::<Vec<_>>();
        assert_eq!(names, s.model_info().unwrap().texture_sets);
        assert!(s.texture_set_stats().iter().all(|t| t.maximum == most));
        assert_eq!((used(&s), s.layer_stats().used), (vec![1, 1], 2));
        // a layer on the first, counted where it is whichever set or channel is painted on
        assert_ne!(s.add_layer(), 0);
        assert_eq!((used(&s), s.layer_stats().used), (vec![2, 1], 3));
        s.set_model_channel(1);
        assert_eq!((used(&s), s.layer_stats().used), (vec![2, 1], 3));
        s.set_model_channel(0);
        s.choose_texture_set(1);
        assert_eq!((used(&s), s.layer_stats().used), (vec![2, 1], 3));
        assert_eq!(s.layer_stats().maximum, most);
    }

    #[test]
    fn meshes_of_another_texture_set_cant_be_picked_together() {
        let s = CanvasSession::open_model(TWO_SETS.into(), "two.obj".into(), Vec::new(), "Two".into(), 64).unwrap();
        assert_eq!(s.model_info().unwrap().texture_sets.len(), 2);
        s.pick_submesh(0);
        assert!(!s.pick_more_submeshes(1));
        assert_eq!(s.active_submeshes(), [0]);
        // picking it alone moves to its texture set
        s.pick_submesh(1);
        assert_eq!((s.active_submeshes(), s.texture_set()), (vec![1], 1));
    }

    #[test]
    fn native_placed_picture_owns_its_exact_new_row_canvas_and_stroke_lease() {
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE PLACED PICTURE OWNER");
        };
        let setup = || {
            let s = CanvasSession::open_model(TWO_SETS.into(), "two.obj".into(), Vec::new(), "Two".into(), 64).unwrap();
            {
                let mut st = s.shared.lock();
                st.window_size = (200, 200);
                st.gpu = Some(gpu.clone());
                st.ensure_canvas();
            }
            frame(&s, 200);
            s
        };
        let start = |s: &CanvasSession| {
            let rgba = [210u8, 40, 120, 255].repeat(16 * 16);
            assert!(s.model_picture_begin(crate::layers::ThumbnailImage { width: 16, height: 16, rgba }, true));
            frame(s, 200);
            assert!(s.shared.lock().carry_picture(true));
            let st = s.shared.lock();
            let p = st.scene.as_ref().unwrap().placing.as_ref().unwrap();
            assert!(p.owner.current(&st));
            p.owner.clone()
        };
        let rows = |s: &CanvasSession| s.layers().iter().map(|l| l.id).collect::<Vec<_>>();
        let raw = |s: &CanvasSession, id: menrva_engine::document::LayerId| {
            let st = s.shared.lock();
            st.canvas.as_ref().unwrap().read_layer(&gpu, id).unwrap()
        };

        let s = setup();
        s.choose_texture_set(1);
        let b = s.add_layer();
        assert_ne!(b, 0);
        s.set_color(0.1, 0.7, 0.2);
        assert!(s.fill_layer(b));
        frame(&s, 200);
        let b_rows = rows(&s);
        let b_raw = raw(&s, menrva_engine::document::LayerId(b));
        assert!(b_raw.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
        s.choose_texture_set(0);
        let a_rows = rows(&s);
        let owner = start(&s);
        assert_eq!(owner.layer.0, b, "actual distinct texture documents reuse the row number");
        assert_eq!(owner.part, 0);
        let placement_rows = rows(&s);
        assert_eq!(placement_rows.len(), a_rows.len() + 1);
        assert!(raw(&s, owner.layer).iter().all(|&p| p == 0));
        assert!(!s.model_picture_begin(
            crate::layers::ThumbnailImage { width: 1, height: 1, rgba: vec![0, 0, 0, 255] },
            true
        ));
        assert_eq!(rows(&s), placement_rows, "no second orphan placement layer");
        assert!(!s.select_layer(a_rows[0]));
        s.choose_texture_set(1);
        s.set_model_channel(1);
        s.choose_channel_tile(2);
        s.set_model_flat(true);
        s.stroke_cancel();
        {
            let st = s.shared.lock();
            assert!(owner.current(&st));
            assert_eq!(st.scene.as_ref().unwrap().current, 0);
            assert_eq!(st.scene.as_ref().unwrap().channel, 0);
        }
        // A real user Cancel removes only the actual new placement row.
        s.model_picture_end(false);
        assert!(s.model_picture_box().is_none());
        assert_eq!(rows(&s), a_rows);
        frame(&s, 200);
        s.choose_texture_set(1);
        assert_eq!(rows(&s), b_rows);
        assert_eq!(raw(&s, menrva_engine::document::LayerId(b)), b_raw);
        let b_next = s.add_layer();
        assert_ne!(b_next, 0);
        s.set_color(0.2, 0.3, 0.8);
        assert!(s.fill_layer(b_next));
        frame(&s, 200);
        s.choose_texture_set(0);

        // Force a real stale cross-part transition through the old
        // admission boundary, retaining the original parked canvas.
        let owner = start(&s);
        assert_eq!(owner.layer.0, b_next, "stale current layer has the exact same numeric ID");
        {
            let mut st = s.shared.lock();
            st.scene.as_mut().unwrap().force_stale_picture_part = true;
        }
        s.choose_texture_set(1);
        frame(&s, 200);
        let other_rows = rows(&s);
        let selected = s.shared.lock().doc.current();
        assert_eq!(selected, owner.layer, "the stale layer number resolves to a different native document");
        let other_raw = raw(&s, selected);
        let other_history = {
            let st = s.shared.lock();
            let c = st.canvas.as_ref().unwrap();
            (c.steps_made(), c.undo_step(), c.redo_step(), c.strokes_ended())
        };
        assert!(!owner.current(&s.shared.lock()));
        s.model_picture_end(true);
        assert!(s.model_picture_box().is_some(), "stale Keep is refused");
        s.model_picture_end(false);
        assert!(s.model_picture_box().is_none(), "stale Cancel retires only its picture");
        assert_eq!(rows(&s), other_rows);
        assert_eq!(raw(&s, selected), other_raw);
        {
            let st = s.shared.lock();
            let c = st.canvas.as_ref().unwrap();
            assert_eq!((c.steps_made(), c.undo_step(), c.redo_step(), c.strokes_ended()), other_history);
            let parked = st.scene.as_ref().unwrap().sets[0].as_ref().unwrap().canvas.as_ref().unwrap();
            assert_eq!(parked.id(), owner.canvas);
            assert!(!parked.owns_placed_picture(owner.layer, &owner.lease));
            assert!(parked.read_layer(&gpu, owner.layer).unwrap().iter().all(|&p| p == 0));
        }

        // An unrelated generic layer edit used to end_stroke and keep
        // the speculative picture. It must instead cancel the exact
        // lease, and later stale Cancel must not remove either row.
        let other = setup();
        let old = start(&other);
        let new_row = other.add_layer();
        assert_ne!(new_row, 0);
        frame(&other, 200);
        assert!(raw(&other, old.layer).iter().all(|&p| p == 0), "generic end cannot publish picture pixels");
        let kept = rows(&other);
        other.model_picture_end(false);
        assert_eq!(rows(&other), kept);
        assert!(other.model_picture_box().is_none());
        assert!(other.layers().iter().any(|l| l.id == new_row));

        // An identical row and native Canvas with a replacement active
        // ordinary stroke is still NOT the same picture lease.
        let exact = setup();
        let old = start(&exact);
        {
            let mut guard = exact.shared.lock();
            let st = &mut *guard;
            let c = st.canvas.as_mut().unwrap();
            c.cancel_stroke();
            c.settle_drawn_cancel(&gpu, &mut st.doc);
            let layer = st.doc.current();
            st.canvas
                .as_mut()
                .unwrap()
                .begin_drawn_stroke(layer, menrva_gpu::StrokeStyle::new(menrva_gpu::StrokeTool::Paint, [0.0; 3], 1.0));
            assert!(!old.current(st));
        }
        let kept = rows(&exact);
        exact.model_picture_end(true);
        assert!(exact.model_picture_box().is_some());
        exact.model_picture_end(false);
        assert_eq!(rows(&exact), kept);
        assert!(exact.shared.lock().canvas.as_ref().unwrap().has_stroke(), "unrelated replacement stroke untouched");

        let keep = setup();
        let owner = start(&keep);
        keep.model_picture_end(true);
        assert!(keep.model_picture_box().is_none());
        assert!(raw(&keep, owner.layer).as_chunks::<4>().0.iter().any(|p| p[3] > 0));
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_picture_keep_proves_current_pose_and_retries_refused_preview() {
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE PROJECTED PICTURE PROOF");
        };
        let setup = || {
            let s =
                CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Two".into(), 128).unwrap();
            {
                let mut st = s.shared.lock();
                st.window_size = (200, 200);
                st.gpu = Some(gpu.clone());
                st.ensure_canvas();
            }
            frame(&s, 200);
            let rgba = (0..16 * 16)
                .flat_map(|i| {
                    if i / 16 >= 8 {
                        [0u8, 0, 255, 255]
                    } else if i % 16 < 8 {
                        [255u8, 0, 0, 255]
                    } else {
                        [0u8, 255, 0, 255]
                    }
                })
                .collect();
            assert!(s.model_picture_begin(crate::layers::ThumbnailImage { width: 16, height: 16, rgba }, true));
            frame(&s, 200);
            assert!(s.shared.lock().carry_picture(true));
            s
        };
        let raw = |s: &CanvasSession| {
            let st = s.shared.lock();
            st.canvas.as_ref().unwrap().read_layer(&gpu, st.doc.current()).unwrap()
        };
        let history = |s: &CanvasSession| {
            let st = s.shared.lock();
            let c = st.canvas.as_ref().unwrap();
            (c.steps_made(), c.undo_step(), c.redo_step(), c.strokes_ended(), st.revision)
        };
        let current_proof = |s: &CanvasSession| {
            let st = s.shared.lock();
            let sc = st.scene.as_ref().unwrap();
            let p = sc.placing.as_ref().unwrap();
            (p.place, p.carried, p.pending.as_ref().map(|(key, _)| *key))
        };
        let move_b = |s: &CanvasSession| s.model_picture_move(-40.0, 0.0, 0.3, 0.25);
        let clean = setup();
        let initial = raw(&clean);
        assert!(initial.iter().all(|&p| p == 0));
        let a = texels(&clean);
        assert!(painted_halves(&clean).0 > 0 && painted_halves(&clean).1 > 0);
        move_b(&clean);
        // No intervening frame: explicit Keep must produce the final pose.
        clean.model_picture_end(true);
        assert!(clean.model_picture_box().is_none());
        let expected = raw(&clean);
        let b = texels(&clean);
        assert_ne!(b, a);
        assert!(painted_halves(&clean).0 > 0 && painted_halves(&clean).1 == 0);

        let s = setup();
        assert_eq!(texels(&s), a);
        assert_eq!(raw(&s), initial);
        let before = history(&s);
        move_b(&s);
        let box_b = s.model_picture_box().unwrap();
        s.shared.lock().scene.as_mut().unwrap().refuse_picture_projection = true;
        frame(&s, 200);
        let (pose, certified, pending) = current_proof(&s);
        assert!(certified.is_none() && pending.is_some_and(|k| k.0 == pose));
        assert_eq!(texels(&s), a, "the refused actual producer left the old preview texture");
        assert_eq!(raw(&s), initial);
        s.model_picture_end(true);
        assert_eq!(s.model_picture_box(), Some(box_b.clone()), "Keep refusal leaves the actual placement open");
        assert_eq!(history(&s), before);
        assert_eq!(raw(&s), initial);
        assert!(s.take_failure().is_some(), "Keep refusal is reported to every host");
        assert!(current_proof(&s).1.is_none());
        s.shared.lock().scene.as_mut().unwrap().refuse_picture_projection = false;
        // Unchanged B: after refusal an ordinary preview requests it
        // again and the exact pending generation can be completed.
        frame(&s, 200);
        assert!(s.shared.lock().carry_picture(true));
        let (pose, certified, pending) = current_proof(&s);
        assert!(certified.is_some_and(|k| k.0 == pose) && pending.is_none());
        assert_eq!(texels(&s), b);
        assert_eq!(history(&s), before);
        s.model_picture_end(true);
        assert!(s.model_picture_box().is_none());
        assert_eq!(raw(&s), expected);
        assert_eq!(texels(&s), b);
        let committed = history(&s);
        assert_eq!(committed.0, before.0 + 1);
        assert_eq!(committed.3, before.3 + 1);
        assert_model_history_move(&s, true, false);
        assert_eq!(raw(&s), initial);
        assert_model_history_move(&s, false, false);
        assert_eq!(raw(&s), expected);

        // A pending old pose may finish after a newer request. Only the
        // newest exact receipt is inspected; no late callback certifies C.
        let later = setup();
        move_b(&later);
        frame(&later, 200);
        assert!(current_proof(&later).2.is_some());
        later.model_picture_move(80.0, 0.0, 1.0, -0.25);
        frame(&later, 200);
        let (pose_c, _, pending_c) = current_proof(&later);
        assert!(pending_c.is_some_and(|k| k.0 == pose_c));
        assert!(later.shared.lock().carry_picture(true));
        assert!(current_proof(&later).1.is_some_and(|k| k.0 == pose_c));
        later.model_picture_end(true);
        assert!(later.model_picture_box().is_none());
        assert_ne!(raw(&later), expected);
        assert!(painted_halves(&later).1 > 0 && painted_halves(&later).0 == 0);
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn a_picture_placed_on_a_model_lands_on_a_layer_of_its_own() {
        let s = CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Two".into(), 128).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        let layers = s.layers().len();
        let rgba = [255u8, 0, 0, 255].repeat(16 * 16);
        assert!(s.model_picture_begin(crate::layers::ThumbnailImage { width: 16, height: 16, rgba }, true));
        assert_eq!(s.layers().len(), layers + 1);
        // centred on the window, it starts as a square: over the gap and both meshes
        let corners = s.model_picture_box().unwrap();
        assert_eq!(corners.len(), 8);
        assert!((corners[0] - 30.0).abs() < 1.0 && (corners[2] - 170.0).abs() < 1.0, "{corners:?}");
        frame(&s, 200);
        let (left, right) = painted_halves(&s);
        assert!(left > 50 && right > 50, "{left} {right}");
        // moved over the left mesh it leaves the right one
        s.model_picture_move(-40.0, 0.0, 0.3, 0.0);
        frame(&s, 200);
        let (left, right) = painted_halves(&s);
        assert!(left > 10 && right == 0, "{left} {right}");
        // kept, it stays and the box goes; undo takes it back
        s.model_picture_end(true);
        assert_eq!(s.model_picture_box(), None);
        frame(&s, 200);
        assert_eq!(painted_halves(&s), (left, 0));
        s.undo();
        frame(&s, 200);
        assert_eq!(painted_halves(&s), (0, 0));
        // cancelled, the layer goes too
        s.redo();
        let rgba = [0u8, 255, 0, 255].repeat(4);
        assert!(s.model_picture_begin(crate::layers::ThumbnailImage { width: 2, height: 2, rgba }, true));
        frame(&s, 200);
        s.model_picture_end(false);
        assert_eq!(s.layers().len(), layers + 1);
        frame(&s, 200);
        assert_eq!(painted_halves(&s), (left, 0));
    }

    #[test]
    fn a_transform_on_a_model_shows_its_texture_flat_until_it_ends() {
        let s = CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Two".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        pen_across(&s, 40.0, 160.0, 100.0, 0.0);
        assert!(!s.model_flat());
        assert!(s.transform_begin().is_some());
        assert!(s.model_flat());
        s.transform_end(false);
        assert!(!s.model_flat());
        // shown flat by the switch, it stays so
        s.set_model_flat(true);
        assert!(s.transform_begin().is_some());
        s.transform_end(false);
        assert!(s.model_flat());
    }

    #[test]
    fn a_placed_pictures_place_maps_the_window_onto_the_picture() {
        let place =
            super::PicturePlace { middle: [100.0, 50.0], half: [40.0, 20.0], turn: std::f32::consts::FRAC_PI_2 };
        // turned a quarter clockwise: its right side points down the window
        let [_, top_right, ..] = place.corners();
        assert!((top_right[0] - 120.0).abs() < 1e-3 && (top_right[1] - 90.0).abs() < 1e-3, "{top_right:?}");
        let [x, y] = place.to_picture((80, 40));
        let at = |p: [f32; 2]| (x[0] * p[0] + x[1] * p[1] + x[2], y[0] * p[0] + y[1] * p[1] + y[2]);
        let (px, py) = at(top_right);
        assert!((px - 80.0).abs() < 1e-3 && py.abs() < 1e-3, "{px} {py}");
        assert!(place.holds([100.0, 50.0]) && !place.holds([50.0, 50.0]));
        // flipped, the same corner reads the other side of the picture
        let flipped = super::PicturePlace { half: [-40.0, 20.0], ..place };
        let [x, _] = flipped.to_picture((80, 40));
        assert!((x[0] * 120.0 + x[1] * 90.0 + x[2]).abs() < 1e-3);
    }

    #[test]
    fn placed_picture_representability_checks_the_actual_inverse_and_corners() {
        let size = (4096, 1);
        let first = super::PicturePlace::first(size, (256, 160));
        assert_eq!(first.middle, [128.0, 80.0]);
        assert_eq!(first.half, [56.0, 0.013671875]);
        assert!(first.representable(size));
        // Actual native-review witness: the old positive-scale admission
        // accepted finite nonzero f32 extents and a finite box, but inverse
        // terms sent to the shader contained infinity/NaN.
        let tiny = super::PicturePlace { half: first.half.map(|v| v * f32::MIN_POSITIVE), ..first };
        assert!(tiny.half.iter().all(|h| h.is_finite() && *h != 0.0));
        assert!(tiny.corners().iter().flatten().all(|v| v.is_finite()));
        assert!(tiny.to_picture(size).iter().flatten().any(|v| !v.is_finite()));
        assert!(!tiny.representable(size));

        let flat_inverse = super::PicturePlace { middle: [0.0; 2], half: [f32::MAX, 1.0], turn: 0.0 };
        assert!(flat_inverse.corners().iter().flatten().all(|v| v.is_finite()));
        assert_eq!(flat_inverse.to_picture(size)[0][..2], [0.0; 2]);
        assert!(!flat_inverse.representable(size));
        let huge_box = super::PicturePlace { middle: [f32::MAX * 0.75, 0.0], half: [f32::MAX * 0.5, 1.0], turn: 0.0 };
        assert!(huge_box.to_picture(size).iter().flatten().all(|v| v.is_finite()));
        assert!(huge_box.corners().iter().flatten().any(|v| !v.is_finite()));
        assert!(!huge_box.representable(size));
        let huge_translation = super::PicturePlace { middle: [f32::MAX, 1.0], half: [2.0, 1.0], turn: 0.0 };
        assert!(huge_translation.corners().iter().flatten().all(|v| v.is_finite()));
        assert!(huge_translation.to_picture(size).iter().flatten().any(|v| !v.is_finite()));
        assert!(!huge_translation.representable(size));
        for invalid in [
            super::PicturePlace { half: [0.0, 2.0], ..first },
            super::PicturePlace { half: [-0.0, 2.0], ..first },
            super::PicturePlace { half: [1.0, f32::INFINITY], ..first },
            super::PicturePlace { middle: [f32::NAN, 0.0], ..first },
            super::PicturePlace { turn: f32::INFINITY, ..first },
        ] {
            assert!(!invalid.representable(size));
        }
        assert!(!first.representable((0, 1)));
        // All ordinary forward/inverse arithmetic is unchanged. A signed
        // half extent is a genuine flip, not a rejected negative scale.
        for image in [(1, 1), (4096, 1), (1, 4096), (1280, 720), (720, 1280)] {
            for window in [(1, 1), (256, 160), (160, 256), (1920, 1080), (1080, 1920)] {
                let first = super::PicturePlace::first(image, window);
                assert!(first.representable(image));
                for rotation in [-0.8, 0.0, 0.8, std::f32::consts::FRAC_PI_2] {
                    for (sx, sy) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
                        let p = super::PicturePlace {
                            middle: [first.middle[0] + 4.0, first.middle[1] - 3.0],
                            half: [first.half[0] * 1.5 * sx, first.half[1] * 1.5 * sy],
                            turn: rotation,
                        };
                        assert!(p.representable(image));
                    }
                }
            }
        }
        eprintln!(
            "NATIVE PLACED PICTURE AFFINE ADMISSION EXECUTED: finite-input inverse and corner overflow, zero axes, both flips and normal placements"
        );
    }

    #[test]
    fn native_rejected_picture_transform_keeps_existing_projection_and_exact_source_modes() {
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE PROJECTED PICTURE TRANSFORM GPU");
        };
        let image = crate::layers::ThumbnailImage {
            width: 4096,
            height: 1,
            rgba: (0..4096).flat_map(|x| if x < 2048 { [233u8, 40, 10, 127] } else { [10u8, 80, 237, 191] }).collect(),
        };
        let mut previous = None;
        for straight in [true, false] {
            let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Projection".into(), 128)
                .unwrap();
            {
                let mut st = s.shared.lock();
                st.window_size = (256, 160);
                st.gpu = Some(gpu.clone());
                st.ensure_canvas();
            }
            let frame_now = || {
                let mut st = s.shared.lock();
                let size = st.window_size;
                st.scene_frame(None, wgpu::TextureFormat::Rgba8Unorm, size, None);
                if st.scene.as_ref().is_some_and(|scene| scene.placing.is_some()) {
                    assert!(st.carry_picture(true), "complete each admitted preview before comparing its receipt");
                }
                assert_eq!(st.gpu.as_ref().unwrap().errors(), 0);
            };
            let composite = || {
                let mut guard = s.shared.lock();
                let st = &mut *guard;
                let c = st.canvas.as_mut().unwrap();
                c.render(&gpu, &mut st.doc, None);
                c.read_composite(&gpu).unwrap()
            };
            frame_now();
            let base = composite();
            let layers = s.layers().len();
            let source = if straight { image.clone() } else { crate::clipboard::premultiplied(image.clone()) };
            assert!(s.model_picture_begin(source, straight));
            assert_eq!(s.layers().len(), layers + 1);
            frame_now();
            let owner = || {
                let st = s.shared.lock();
                let scene = st.scene.as_ref().unwrap();
                let p = scene.placing.as_ref().unwrap();
                let c = st.canvas.as_ref().unwrap();
                assert!(p.place.representable(p.size));
                (
                    p.place,
                    p.first,
                    p.carried,
                    p.size,
                    st.doc.clone(),
                    c.id(),
                    (c.steps_made(), c.undo_step(), c.redo_step()),
                    st.revision,
                    scene.orbit(),
                    scene.current,
                )
            };
            let reject = |dx, dy, scale, turn| {
                let before = owner();
                let pixels = composite();
                let box_before = s.model_picture_box();
                s.shared.lock().needs_frame = false;
                s.model_picture_move(dx, dy, scale, turn);
                assert_eq!(owner(), before);
                assert_eq!(s.model_picture_box(), box_before);
                assert!(!s.shared.lock().needs_frame, "the refused candidate requests no redraw");
                frame_now();
                assert_eq!(owner(), before, "must keep the actual carried receipt and artwork/history owner");
                assert_eq!(composite(), pixels);
            };
            let first = owner().0;
            assert_eq!(first.half, [56.0, 0.013671875]);
            reject(7.0, -3.0, f32::MIN_POSITIVE, 0.0);
            reject(f32::MAX, 0.0, 1.0, 0.0);
            // Enlarge the thin strip enough to reach real texture pixels, then
            // rotate and flip both axes. A mere all-clear comparison would
            // not establish projected material custody.
            let place = || {
                s.model_picture_move(4.0, -3.0, 512.0, 0.25);
                s.model_picture_flip(true);
                s.model_picture_flip(false);
                assert_eq!(
                    owner().0,
                    super::PicturePlace { middle: [132.0, 77.0], half: [-28672.0, -7.0], turn: 0.25 }
                );
                // As before, a malformed scale alone is ignored; an otherwise
                // representable pan and turn still work.
                s.model_picture_move(5.0, -2.0, f32::NAN, 0.125);
                assert_eq!(
                    owner().0,
                    super::PicturePlace { middle: [137.0, 75.0], half: [-28672.0, -7.0], turn: 0.375 }
                );
                frame_now();
                composite()
            };
            let projected = place();
            assert_ne!(projected, base, "valid rotated and flipped strip must visibly project source paint");
            for (dx, dy, scale, turn) in [
                (1.0, -2.0, f32::MAX, 0.5),
                (2.0, -1.0, f32::from_bits(1), -0.5),
                (f32::INFINITY, 0.0, 1.0, 0.0),
                (0.0, f32::NAN, 1.0, 0.0),
                (0.0, 0.0, 1.0, f32::INFINITY),
            ] {
                reject(dx, dy, scale, turn);
            }
            s.model_picture_reset();
            assert_eq!(owner().0, first);
            frame_now();
            assert_eq!(place(), projected, "reset and ordinary edits reproduce the same projection");
            s.model_picture_end(true);
            assert!(s.model_picture_box().is_none());
            frame_now();
            let committed = composite();
            assert_ne!(committed, base);
            assert_model_history_move(&s, true, false);
            frame_now();
            assert_eq!(composite(), base);
            assert_model_history_move(&s, false, false);
            frame_now();
            assert_eq!(composite(), committed);
            if let Some((old_projected, old_committed)) = &previous {
                assert_eq!(&projected, old_projected);
                assert_eq!(&committed, old_committed);
            } else {
                previous = Some((projected, committed));
            }
        }
        eprintln!(
            "NATIVE PROJECTED PICTURE ADMISSION EXECUTED: retained carried RGBA, rejected atomic edits, exact straight/premultiplied projection, reset and history"
        );
    }

    /// A genuine nondegenerate UV chart whose middle lies at the repeating V
    /// boundary. The camera looks from +z exactly at that point; the chart
    /// crosses the seam inside the visible face, not just at a silhouette.
    fn uv_seam_session(centre: f32) -> std::sync::Arc<CanvasSession> {
        let lo = centre - 0.5;
        let hi = centre + 0.5;
        let obj = format!(
            "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\n\
                            vt 0.25 {lo}\nvt 0.75 {lo}\nvt 0.75 {hi}\nvt 0.25 {hi}\n\
                            vn 0 0 1\nf 1/1/1 2/2/1 3/3/1 4/4/1\n"
        );
        let s = CanvasSession::open_model(obj.into_bytes(), "seam.obj".into(), Vec::new(), "Seam".into(), 64).unwrap();
        {
            let mut st = s.shared.lock();
            st.window_size = (200, 200);
            st.scene.as_mut().unwrap().orbit =
                Some(super::Orbit { target: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], distance: 6.0, fov: 0.9 });
        }
        s
    }

    #[test]
    fn native_large_imported_ray_picks_the_nearest_chart_and_its_exact_raw_owner() {
        // 2^44 half-side: both finite input planes gave +infinity in the
        // former f32 distance quotient, so the first (farther) OBJ part won.
        let half = 2.0f32.powi(44);
        let obj = format!(
            "v -{half} -{half} -{half}\nv {half} -{half} -{half}\nv 0 {half} -{half}\n\
             v -{half} -{half} 0\nv {half} -{half} 0\nv 0 {half} 0\n\
             vt 0 0\nvt 0.5 0\nvt 0.25 0.5\nvt 0.5 0.5\nvt 1 0.5\nvt 0.75 1\nvn 0 0 1\n\
             o Far chart\nusemtl far_ink\nf 1/1/1 2/2/1 3/3/1\n\
             o Near chart\nusemtl near_ink\nf 4/4/1 5/5/1 6/6/1\n"
        );
        let s =
            CanvasSession::open_model(obj.into_bytes(), "large.obj".into(), Vec::new(), "Large".into(), 64).unwrap();
        {
            let mut st = s.shared.lock();
            st.window_size = (200, 200);
            let scene = st.scene.as_mut().unwrap();
            scene.orbit =
                Some(super::Orbit { target: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], distance: 4.0 * half, fov: 0.9 });
            assert!(scene.mesh.vertices.iter().all(|v| v.position.iter().all(|x| x.is_finite())));
        }
        let hit = || {
            let st = s.shared.lock();
            st.scene.as_ref().unwrap().surface_at(100.0, 100.0, st.window_size)
        };
        let seed = || {
            let st = s.shared.lock();
            let at = st.scene_texel(100.0, 100.0);
            assert_eq!(st.window_texel(100.0, 100.0), at);
            at
        };
        let expect = |part, uv, distance| {
            let h = hit().unwrap();
            assert_eq!((h.part, h.submesh, h.uv, h.distance), (part, Some(part), uv, distance));
            assert_eq!(s.submesh_at(100.0, 100.0), Some(part as u32));
        };
        assert_eq!(s.texture_set(), 0);
        expect(1, [0.75, 0.75], 4.0 * half);
        assert_eq!(seed(), None, "the nearer chart is not owned by the currently painted set");
        assert!(s.pick_submesh_at(100.0, 100.0).unwrap().ends_with(" on Near chart"));
        assert_eq!(s.texture_set(), 1);
        assert_eq!(seed(), Some((48, 16)));
        assert_eq!(s.submesh_at(0.0, 0.0), None);

        s.set_submesh_hidden(1, true);
        assert_eq!(s.submeshes_hidden(), [false, true]);
        expect(0, [0.25, 0.25], 5.0 * half);
        assert_eq!(seed(), None);
        assert!(s.pick_submesh_at(100.0, 100.0).unwrap().ends_with(" on Far chart"));
        assert_eq!(s.texture_set(), 0);
        assert_eq!(seed(), Some((16, 48)));
        s.set_texture_set_hidden(0, true);
        assert_eq!(s.submesh_at(100.0, 100.0), None);
        assert_eq!(s.pick_submesh_at(100.0, 100.0), None);
        assert_eq!(seed(), None);
        s.set_submesh_hidden(1, false);
        expect(1, [0.75, 0.75], 4.0 * half);
        assert_eq!(seed(), None);
        s.set_texture_set_hidden(0, false);
        expect(1, [0.75, 0.75], 4.0 * half);
        s.pick_submesh_at(100.0, 100.0).unwrap();
        assert_eq!(seed(), Some((48, 16)));
        // This is the actual CPU picking/selection seed path, with imported
        // geometry and real chosen/hidden set APIs; not a claim about the GPU
        // viewport's numeric precision at every large coordinate/scale.
        assert!(s.shared.lock().gpu.is_none());
        eprintln!(
            "NATIVE LARGE MODEL CPU PICK EXECUTED: nearest imported chart, exact texture owner/UV/raw texel, off-model and hidden sets"
        );
    }

    #[test]
    fn raw_model_texel_flip_before_wrap_matches_integer_and_negative_repeats() {
        let at = super::texel_of;
        for side in [0, 1, 17, 64, 137, 1024, 4096] {
            for k in -2048..=2048 {
                assert_eq!(at([k as f32, k as f32], side), (0, 0));
            }
        }
        for (uv, expected) in [
            ([0.25, 0.25], (16, 48)),
            ([1.25, 1.25], (16, 48)),
            ([-0.25, -0.25], (48, 16)),
            ([-1.25, -1.25], (48, 16)),
            ([0.5, -0.0], (32, 0)),
            ([0.5, f32::from_bits(1)], (32, 0)),
            ([0.5, 1.0f32.next_down()], (32, 0)),
            ([0.5, 1.0f32.next_up()], (32, 63)),
            ([0.5, (-1.0f32).next_up()], (32, 0)),
        ] {
            assert_eq!(at(uv, 64), expected, "{uv:?}");
        }
        // An actual ray hit feeds the same CPU seed used by Auto Selection,
        // ColorDrop and layer picking, with both adjacent sides distinct.
        for centre in [-2.0f32, -1.0, 0.0, 1.0, 2.0] {
            let s = uv_seam_session(centre);
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let hit = scene.surface_at(100.0, 100.0, st.window_size).unwrap();
            assert_eq!(hit.uv, [0.5, centre]);
            assert_eq!(st.scene_texel(100.0, 100.0), Some((32, 0)));
            assert_eq!(st.window_texel(100.0, 100.0), Some((32, 0)));
            let above = scene.surface_at(100.0, 99.0, st.window_size).unwrap();
            let below = scene.surface_at(100.0, 101.0, st.window_size).unwrap();
            assert!(above.uv[1] > centre && below.uv[1] < centre);
            assert!(st.window_texel(100.0, 99.0).unwrap().1 >= 32);
            assert!(st.window_texel(100.0, 101.0).unwrap().1 < 32);
            assert_eq!(st.window_texel(0.0, 0.0), None);
        }
    }

    #[test]
    fn native_model_repeat_seam_uses_first_raw_row_for_pick_selection_and_pour() {
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE MODEL REPEAT SEAM GPU");
        };
        const TOP: [u8; 4] = [255, 0, 0, 255];
        const BOTTOM: [u8; 4] = [0, 0, 255, 255];
        const FILLED: [u8; 4] = [0, 255, 0, 255];
        let bands = |top: [u8; 4]| [top.repeat(64 * 32), BOTTOM.repeat(64 * 32)].concat();
        for centre in [-1.0f32, 0.0, 1.0] {
            let s = uv_seam_session(centre);
            assert!(s.set_model_texture(0, 0, bands(TOP)));
            {
                let mut st = s.shared.lock();
                st.gpu = Some(gpu.clone());
                st.ensure_canvas();
            }
            frame(&s, 200);
            let centre_pick = s.pick(100.0, 100.0, 9).unwrap();
            assert_eq!(centre_pick.rgb, Some(0xff0000));
            assert_eq!(
                centre_pick.pixels.len(),
                9 * 9 * 4,
                "the existing lit viewport loupe still accompanies the raw texel"
            );
            assert_eq!(s.pick(100.0, 99.0, 1).unwrap().rgb, Some(0x0000ff));
            assert_eq!(s.pick(100.0, 101.0, 1).unwrap().rgb, Some(0xff0000));
            assert_eq!(s.pick(0.0, 0.0, 1).unwrap().rgb, None);

            // Independently exercise the real shader's explicit fract(1-v)
            // rather than deriving its result from texel_of. A constant V=0
            // visible chart makes the fragment's seam exact, not an interpolator
            // rounding near the boundary. It is only the shader read witness;
            // the actual edit fixture above uses a full nondegenerate chart.
            if centre == 0.0 {
                let obj = "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\n\
                           vt 0.25 0\nvt 0.75 0\nvn 0 0 1\nf 1/1/1 2/2/1 3/2/1 4/1/1\n";
                let mesh = menrva_engine::mesh::read_obj(obj, None).unwrap();
                let mut view = menrva_gpu::MeshView::with_samples(&gpu, &mesh, 64, wgpu::TextureFormat::Rgba8Unorm, 1);
                view.orbit = s.shared.lock().scene.as_ref().unwrap().orbit().unwrap();
                let side = 201;
                let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("actual model seen seam"),
                    size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                let output = target.create_view(&Default::default());
                let mut encoder = gpu
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("actual seam fs_seen") });
                {
                    let st = s.shared.lock();
                    let source = st.canvas.as_ref().unwrap().composite_view();
                    view.draw_seen(&gpu, &mut encoder, 0, source, &output, side, side);
                }
                gpu.queue.submit([encoder.finish()]);
                let image = menrva_gpu::read_texture(&gpu, &target, side, side).unwrap();
                let middle = ((side / 2 * side + side / 2) * 4) as usize;
                assert_eq!(&image[middle..middle + 4], &TOP, "actual fs_seen's first row");
                assert_eq!(&image[..4], &[0; 4]);
            }

            s.select_by_colour(100.0, 100.0, 0.0, crate::SelectionJoin::Add, false);
            {
                let st = s.shared.lock();
                let mask = st.selection.as_ref().unwrap();
                assert_eq!((mask.width, mask.height), (64, 64));
                assert!(mask.data[..64 * 32].iter().all(|&a| a == 255));
                assert!(mask.data[64 * 32..].iter().all(|&a| a == 0));
            }
            s.select_none();
            let read = || {
                let st = s.shared.lock();
                st.canvas.as_ref().unwrap().read_layer(st.gpu.as_ref().unwrap(), st.doc.current()).unwrap()
            };
            assert_eq!(read(), bands(TOP));
            assert!(s.pour_begin(100.0, 100.0, 0.0, 1.0, 0.0, 0.0));
            s.pour_end(true, None);
            frame(&s, 200);
            assert_eq!(read(), bands(FILLED), "actual seed paints the first band and leaves last row alone");
            assert!(s.undo().is_some());
            frame(&s, 200);
            assert_eq!(read(), bands(TOP));
            assert!(s.redo().is_some());
            frame(&s, 200);
            assert_eq!(read(), bands(FILLED));
            assert_eq!((s.texture_set(), s.model_channel()), (0, 0));
        }
        assert_eq!(gpu.errors(), 0);
        eprintln!(
            "NATIVE MODEL REPEAT SEAM EXECUTED: actual shader, negative/zero/positive seam pick, selection, pour and history"
        );
    }

    #[test]
    fn the_eyedropper_reads_what_is_painted_on_the_model_under_it() {
        let s = CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Two".into(), 128).unwrap();
        if !shown(&s) {
            return;
        }
        s.set_color(1.0, 0.0, 0.0);
        frame(&s, 200);
        pen_across(&s, 40.0, 160.0, 100.0, 0.0);
        let pick = s.pick(60.0, 100.0, 9).unwrap();
        let rgb = pick.rgb.unwrap();
        assert!(rgb >> 16 > 200 && rgb & 0xff < 60, "{rgb:06x}");
        assert_eq!(pick.pixels.len(), 9 * 9 * 4);
        // what shows there is the model, lit, in the picture round the point
        let middle = &pick.pixels[(4 * 9 + 4) * 4..][..4];
        assert!(middle[0] > middle[2], "{middle:?}");
        // off the model, no colour, but still a picture
        let pick = s.pick(100.0, 10.0, 9).unwrap();
        assert_eq!(pick.rgb, None);
        // where nothing is painted, the model's own white
        let top = (0..100).find(|&y| s.submesh_at(60.0, y as f32).is_some()).unwrap() as f32;
        assert_eq!(s.pick(60.0, top + 1.0, 1).unwrap().rgb, Some(0xffffff));
    }

    /// One square behind another, both filling the same place on the screen: the near one on the
    /// left half of the texture, the far one on the right.
    const FRONT_AND_BACK: &str = "v -2 -2 0\nv 2 -2 0\nv 2 2 0\nv -2 2 0\nv -2 -2 -1\nv 2 -2 -1\nv 2 2 -1\nv -2 2 -1\n\
                                  vt 0 0\nvt 0.5 0\nvt 0.5 1\nvt 0 1\nvt 0.5 0\nvt 1 0\nvt 1 1\nvt 0.5 1\n\
                                  o Near\nf 1/1 2/2 3/3 4/4\no Far\nf 5/5 6/6 7/7 8/8\n";

    #[test]
    fn actual_model_loupe_visibility_cache_matches_hit_before_window_frame_and_after_undo() {
        // Two overlapping surfaces with different colour AND roughness. Reading a rear hit
        // must not switch the currently painted front Roughness tile or its layer ownership.
        let obj =
            FRONT_AND_BACK.replacen("o Near", "usemtl Front\no Near", 1).replacen("o Far", "usemtl Back\no Far", 1);
        let s =
            CanvasSession::open_model(obj.into_bytes(), "overlap.obj".into(), Vec::new(), "Loupe".into(), 64).unwrap();
        assert_eq!(s.model_info().unwrap().texture_sets, ["Front", "Back"]);
        assert!(s.set_model_texture(0, 0, [220u8, 35, 54, 255].repeat(64 * 64)));
        assert!(s.set_model_texture(1, 0, [25u8, 129, 220, 255].repeat(64 * 64)));
        assert!(s.set_model_texture(0, 1, [47u8, 47, 47, 255].repeat(64 * 64)));
        assert!(s.set_model_texture(1, 1, [182u8, 182, 182, 255].repeat(64 * 64)));
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MODEL VISIBILITY LOUPE GPU");
        }
        frame(&s, 200);
        s.pick_submesh(0);
        s.set_model_channel(1);
        frame(&s, 200);
        assert_eq!(s.submesh_at(100.0, 100.0), Some(0));
        let maps = s.model_pixels().unwrap().pixels;
        let owner = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            (
                scene.current,
                scene.channel,
                scene.look.active.clone(),
                st.doc.layer_panel_choices(),
                st.canvas.as_ref().unwrap().id(),
                st.color,
                scene.orbit().unwrap(),
            )
        };
        let own = owner();
        assert_eq!((own.0, own.1, own.2.as_slice()), (0, 1, [0].as_slice()));
        let near = Some(0x2f2f2f);
        let far = Some(0xb6b6b6);
        let side = 13;
        let pick = |x, y, rgb| {
            let (revision, history) = (s.info().revision, s.steps_ahead());
            assert!(s.shared.lock().frame_thread.is_none(), "there is no implicit window frame");
            let p = s.pick(x, y, side).expect("native model loupe");
            assert_eq!(p.rgb, rgb);
            assert_eq!(p.side, side);
            assert_eq!(p.pixels.len(), (side * side * 4) as usize);
            assert!(!p.from_layer);
            assert_eq!(owner(), own);
            assert_eq!((s.info().revision, s.steps_ahead()), (revision, history));
            p
        };
        let center = |rgb| pick(100.0, 100.0, rgb);
        let cache = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let seen = scene.seen.as_ref().expect("the actual SeenFrame");
            assert_eq!(seen.revision, st.revision);
            assert_eq!(seen.size, st.window_size);
            assert_eq!(seen.orbit, scene.orbit().unwrap());
            (seen.pixels.as_ptr() as usize, seen.revision, seen.size, seen.orbit)
        };
        let control = |p: &crate::pick::Pick| {
            // This normal scene frame is deliberately AFTER the immediate pick. An
            // independent actual renderer read, not a pick or model_snapshot, is the oracle.
            frame(&s, 200);
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap();
            let size = st.window_size;
            let scene = st.scene.as_mut().unwrap();
            let [r, g, b] = crate::SURROUND;
            let pixels = scene
                .view
                .as_mut()
                .unwrap()
                .picture(gpu, size.0, size.1, [f64::from(r), f64::from(g), f64::from(b), 1.0])
                .unwrap();
            let scene_cache = scene.seen.as_ref().unwrap();
            assert!(scene_cache.pixels == pixels, "the full cached window must match the current rendered visibility");
            assert_eq!(p.pixels, super::window_round(&pixels, size, (100.0, 100.0), side));
        };
        let front = center(near);
        let c0 = cache();
        control(&front);
        assert_eq!(cache(), c0);

        s.set_submesh_hidden(0, true);
        assert_eq!(s.submesh_at(100.0, 100.0), Some(1));
        let back = center(far); // no window draw since Hide
        assert_ne!(back.pixels, front.pixels, "the loupe must see the exposed rear surface immediately");
        let c1 = cache();
        assert_ne!(c1.1, c0.1);
        assert_ne!(c1.0, c0.0, "a new picture owns the new revision");
        let moved = pick(103.0, 97.0, far);
        {
            let st = s.shared.lock();
            let seen = st.scene.as_ref().unwrap().seen.as_ref().unwrap();
            assert_eq!(moved.pixels, super::window_round(&seen.pixels, seen.size, (103.0, 97.0), side));
        }
        assert_eq!(cache(), c1, "moving the loupe must reuse the same window picture");
        control(&back);
        assert_eq!(center(far).pixels, back.pixels);
        assert_eq!(cache(), c1, "the later normal frame neither stale-reuses old pixels nor redraws the loupe");

        assert_eq!(s.undo().as_deref(), Some("Hide Submesh"));
        let returned = center(near); // undo, before a window frame
        assert_eq!(returned.pixels, front.pixels);
        assert_ne!(cache().1, c1.1);
        control(&returned);

        // The parent texture set's visibility must be reflected even though the
        // mesh's own checkbox is unchanged. Both hidden means no RGB hit at all.
        s.set_texture_set_hidden(0, true);
        assert_eq!(s.submeshes_hidden(), [false, false]);
        let parent = center(far);
        assert_eq!(parent.pixels, back.pixels);
        control(&parent);
        s.set_submesh_hidden(1, true);
        assert_eq!(s.submesh_at(100.0, 100.0), None);
        let empty = center(None);
        assert_ne!(empty.pixels, back.pixels);
        control(&empty);
        assert_eq!(s.undo().as_deref(), Some("Hide Submesh"));
        let revealed = center(far);
        assert_eq!(revealed.pixels, back.pixels);
        control(&revealed);
        assert_eq!(s.undo().as_deref(), Some("Hide Texture Set"));
        let all = center(near);
        assert_eq!(all.pixels, front.pixels);
        control(&all);
        assert_eq!(owner(), own);
        assert_eq!(s.model_pixels().unwrap().pixels, maps);
        assert_eq!(s.shared.lock().gpu.as_ref().unwrap().errors(), 0);
        eprintln!("NATIVE MODEL VISIBILITY LOUPE EXECUTED: exact cached window and raw hits through hide/undo");
    }

    /// How much of the selection lies on each half of the texture.
    fn selected_halves(s: &CanvasSession) -> (usize, usize) {
        let st = s.shared.lock();
        let Some(m) = st.selection.as_ref() else { return (0, 0) };
        let side = m.width as usize;
        let on = m.data.iter().enumerate().filter(|(_, c)| **c > 127).map(|(i, _)| i % side);
        on.fold((0, 0), |(l, r), x| if x < side / 2 { (l + 1, r) } else { (l, r + 1) })
    }

    #[test]
    fn native_refused_projected_selection_preserves_exact_feather_and_history_owner() {
        use crate::SelectionJoin::{Add, Remove};
        let s =
            CanvasSession::open_model(FRONT_AND_BACK.into(), "two.obj".into(), Vec::new(), "Two".into(), 128).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        s.select_shape(false, 80.0, 80.0, 120.0, 120.0, Add);
        let (near, far) = selected_halves(&s);
        assert!(near > 100 && far == 0);
        frame(&s, 200);
        s.select_feather(0.05);
        frame(&s, 200);
        s.set_selection_x_ray(true);
        let snapshot = || {
            let st = s.shared.lock();
            let c = st.canvas.as_ref().unwrap();
            let scene = st.scene.as_ref().unwrap();
            (
                st.selection.clone(),
                st.last_selection.clone(),
                st.selection_version,
                st.revision,
                (c.id(), c.steps_made(), c.undo_step(), c.redo_step()),
                (scene.current, scene.channel, scene.view.as_ref().unwrap().paint_through),
                st.feather_edge,
                st.doc.clone(),
            )
        };
        let (gpu, feather, room) = {
            let st = s.shared.lock();
            let (base, room) = st.feather_base.as_ref().unwrap();
            (st.gpu.as_ref().unwrap().clone(), base.clone(), (room.len(), room.capacity()))
        };
        let before = snapshot();
        assert!(before.0.is_some());
        assert_ne!(before.0.as_ref().unwrap(), feather.as_ref());
        // Real selection entry point, while the feather popover owns a
        // preview. Refuse the GPU work, not the user's existing mask.
        gpu.refuse_work(true);
        s.select_shape(false, 85.0, 85.0, 115.0, 115.0, Remove);
        gpu.refuse_work(false);
        assert_eq!(snapshot(), before, "refused mask never joins or settles anything");
        {
            let st = s.shared.lock();
            let (now, storage) = st.feather_base.as_ref().unwrap();
            assert!(std::sync::Arc::ptr_eq(now, &feather));
            assert_eq!((storage.len(), storage.capacity()), room);
        }
        // The same admitted X-Ray request now genuinely operates on the
        // model. It may retire the feather only when its coverage exists.
        s.select_shape(false, 85.0, 85.0, 115.0, 115.0, Remove);
        let after = snapshot();
        assert_ne!(after.0, before.0);
        assert!(after.3 > before.3);
        assert_eq!(after.5, before.5, "temporary X-Ray must still restore paint-through and channel");
        assert!(s.shared.lock().feather_base.is_none());
        assert_eq!(gpu.errors(), 0);
        eprintln!("NATIVE REFUSED PROJECTED SELECTION EXECUTED: feather, mask, channel and undo owner preserved");
    }

    #[test]
    fn a_selection_is_drawn_on_the_screen_and_x_ray_reaches_through_the_model() {
        use crate::SelectionJoin::Add;
        let s =
            CanvasSession::open_model(FRONT_AND_BACK.into(), "two.obj".into(), Vec::new(), "Two".into(), 128).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        // only the near surface takes it
        s.select_shape(false, 80.0, 80.0, 120.0, 120.0, Add);
        let (near, far) = selected_halves(&s);
        assert!(near > 100 && far == 0, "{near} {far}");
        // a stroke across the window stays inside it
        pen_across(&s, 20.0, 180.0, 100.0, 0.0);
        let (left, right) = painted_halves(&s);
        assert!(left > 10 && left <= near && right == 0, "{left} {right} of {near}");
        {
            let st = s.shared.lock();
            let selection = st.selection.as_ref().unwrap();
            let side = selection.width as usize;
            drop(st);
            let fresh = fresh(&s);
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
            canvas.render(gpu, &mut st.doc, None);
            let pixels = canvas.read_composite(gpu).unwrap();
            let selection = st.selection.as_ref().unwrap();
            let outside = pixels.chunks(4).zip(&selection.data).filter(|(p, c)| *p != fresh && **c == 0).count();
            assert_eq!(outside, 0, "{outside} texels painted outside, of {side} square");
        }
        // the selection shows on the model
        let plain = frame_pixels(&s, 200);
        {
            let mut guard = s.shared.lock();
            guard.scene_selection_look(Some(menrva_gpu::SelectionLook::Fill([1.0, 0.0, 0.0])));
        }
        let covered = frame_pixels(&s, 200);
        let at = |p: &[u8], x: usize, y: usize| p[(y * 200 + x) * 4..][..3].to_vec();
        assert_ne!(at(&plain, 100, 100), at(&covered, 100, 100));
        assert_eq!(at(&covered, 100, 100), [255, 0, 0]);
        assert_eq!(at(&plain, 60, 60), at(&covered, 60, 60));
        s.select_none();
        // with X-Ray, the surface behind as well
        s.set_selection_x_ray(true);
        s.select_shape(false, 80.0, 80.0, 120.0, 120.0, Add);
        let (near, far) = selected_halves(&s);
        assert!(near > 100 && far > 100, "{near} {far}");
        // tapped with Automatic, the texel under the touch is what the flood starts from
        s.select_none();
        s.select_by_colour(100.0, 100.0, 0.1, Add, false);
        let (near, far) = selected_halves(&s);
        assert!(near > 0 && far == 0, "{near} {far}");
    }

    #[test]
    fn a_finger_held_still_on_a_model_picks_and_set_to_paint_it_paints() {
        let s = CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Two".into(), 128).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        s.touch_down(1, PointerKind::Finger, vec![sample(60.0, 100.0, 0.0)]);
        let out = s.touch_tick(10_000.0);
        assert!(out.iter().any(|c| matches!(c, crate::TouchCommand::Pick { .. })), "{out:?}");
        s.touch_up(1, vec![sample(60.0, 100.0, 10_016.0)]);
        // set to paint, a finger paints and with the modify button held it turns the model
        s.set_touch_settings(crate::TouchSettings { model_finger_paint: true, ..Default::default() });
        s.touch_down(2, PointerKind::Finger, vec![sample(40.0, 100.0, 20_000.0)]);
        frame(&s, 200);
        s.touch_move(2, (1..20).map(|i| sample(40.0 + i as f32 * 6.0, 100.0, 20_000.0 + f64::from(i) * 8.0)).collect());
        frame(&s, 200);
        s.touch_up(2, vec![sample(160.0, 100.0, 20_200.0)]);
        frame(&s, 200);
        assert!(painted(&s) > 50);
        let orbit = |s: &CanvasSession| s.shared.lock().scene.as_ref().and_then(|c| c.view.as_ref()).map(|v| v.orbit);
        let kept = (painted(&s), orbit(&s));
        s.set_modify_held(true);
        s.touch_down(3, PointerKind::Finger, vec![sample(70.0, 100.0, 30_000.0)]);
        s.touch_move(3, vec![sample(130.0, 100.0, 30_016.0)]);
        s.touch_up(3, vec![sample(130.0, 100.0, 30_032.0)]);
        s.set_modify_held(false);
        frame(&s, 200);
        assert_eq!(painted(&s), kept.0);
        assert_ne!(orbit(&s), kept.1);
    }

    #[test]
    fn the_2d_texture_shows_and_paints_flat() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 128).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        assert!(!s.model_flat());
        s.set_model_flat(true);
        assert!(s.model_flat() && !s.shared.lock().scene_shown());
        // the texture fills the window: a stroke across it paints there as on any canvas
        s.stroke_begin(PointerKind::Stylus, vec![sample(20.0, 20.0, 0.0)]);
        s.stroke_add((1..20).map(|i| sample(20.0 + i as f32 * 8.0, 20.0, f64::from(i) * 8.0)).collect());
        s.stroke_end(vec![sample(180.0, 20.0, 170.0)]);
        let flat = painted(&s);
        assert!(flat > 100, "{flat}");
        // the model again: the turn still works and the paint stays
        s.set_model_flat(false);
        assert!(!s.model_flat() && s.shared.lock().scene_shown());
        s.turn_model(50.0, 0.0);
        frame(&s, 200);
        assert_eq!(painted(&s), flat);
    }

    #[test]
    fn actual_model_discrete_point_lights_are_durable_edits_with_exact_effective_list_owners() {
        use std::time::{Duration, Instant};
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Lights".into(), 64).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "menrva-point-light-autosave-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::sync::Arc<CanvasSession>, std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                self.0.stop_autosave();
                let _ = std::fs::remove_dir_all(&self.1);
            }
        }
        let _cleanup = Cleanup(s.clone(), dir.clone());
        let path = dir.to_string_lossy().into_owned();
        let saved = || -> super::SavedModel {
            let value: serde_json::Value =
                serde_json::from_slice(&std::fs::read(dir.join("artwork.json")).unwrap()).unwrap();
            serde_json::from_value(value["model"].clone()).unwrap()
        };
        s.save(path.clone()).unwrap();
        let original = s.edits();
        let initial = s.model_lights();
        assert_eq!(initial.len(), 2);
        assert_eq!(saved().lights.as_ref(), Some(&initial));
        let history = s.steps_ahead();
        s.set_model_lights(initial.clone());
        s.set_model_light(0, initial[0]);
        s.set_model_light(u32::MAX, initial[0]);
        s.delete_model_light(u32::MAX);
        assert!(!s.duplicate_model_light(u32::MAX));
        assert_eq!(s.edits(), original);
        s.clone().keep_saved_since(path.clone(), Duration::from_millis(20), Duration::from_millis(5), original);
        let wait = |expected: &[super::ModelLight], edits| {
            assert_eq!(s.model_lights().as_slice(), expected);
            assert_eq!(s.edits(), edits);
            let until = Instant::now() + Duration::from_secs(20);
            while s.edits_saved() != Some(edits) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(s.edits_saved(), Some(edits), "the actual autosaver must publish a point-light-only edit");
            assert_eq!(saved().lights.as_deref(), Some(expected));
            assert_eq!(s.steps_ahead(), history);
        };
        let mut generation = original;
        let front = super::ModelLight { x: 0.0, y: 0.0, z: 4.0, hue: 0.0, saturation: 0.0, intensity: 0.45 };
        let mut expected = vec![front];
        s.set_model_lights(expected.clone());
        generation += 1;
        wait(&expected, generation);

        // A directly set light must use the existing finite/range admission,
        // and a differently encoded request with the same admitted value is not an edit.
        let over = super::ModelLight { x: 10010.0, hue: -0.5, saturation: 2.0, intensity: 2.0, ..front };
        let admitted = super::ModelLight { x: 10000.0, hue: 0.0, saturation: 1.0, intensity: 1.0, ..front };
        s.set_model_light(0, over);
        expected[0] = admitted;
        generation += 1;
        s.set_model_light(0, over);
        wait(&expected, generation);

        let added = super::ModelLight { x: 0.8, y: 2.6, z: -0.6, hue: 0.0, saturation: 0.0, intensity: 0.35 };
        assert!(s.add_model_light());
        expected.push(added);
        generation += 1;
        wait(&expected, generation);

        // The real duplicate offset at x=10000 used to create x=10001, which
        // its saved file changed back to x=10000 on reopen. Keep exact custody.
        assert!(s.duplicate_model_light(0));
        expected.push(admitted);
        generation += 1;
        wait(&expected, generation);
        let opened = CanvasSession::open_to_read(path.clone()).unwrap();
        assert_eq!(opened.model_lights(), expected);
        drop(opened);

        assert!(s.add_model_light());
        expected.push(added);
        generation += 1;
        assert!(!s.add_model_light() && !s.duplicate_model_light(0));
        let mut extra = expected.clone();
        extra.push(front);
        s.set_model_lights(extra);
        wait(&expected, generation);

        s.delete_model_light(1);
        expected.remove(1);
        generation += 1;
        s.delete_model_light(u32::MAX);
        wait(&expected, generation);

        // This is also the whole-list route used by the studio's Cancel.
        s.set_model_lights(initial.clone());
        generation += 1;
        wait(&initial, generation);
        s.stop_autosave();
        assert_eq!(CanvasSession::open(path).unwrap().model_lights(), initial);
        eprintln!(
            "ACTUAL POINT LIGHT LIST AUTOSAVE EXECUTED: whole, single, add, duplicate, delete, restore, bounded no-ops"
        );
    }

    #[test]
    fn desktop_light_owner_receipt_checks_exact_source_and_list_before_each_mutation() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Owner".into(), 64).unwrap();
        let lights = [
            super::ModelLight { x: -3.0, y: 0.8, z: 0.5, hue: 0.1, saturation: 0.4, intensity: 0.5 },
            super::ModelLight { x: 0.0, y: 0.8, z: 0.5, hue: 0.4, saturation: 0.6, intensity: 0.6 },
            super::ModelLight { x: 3.0, y: 0.8, z: 0.5, hue: 0.8, saturation: 0.8, intensity: 0.7 },
        ];
        s.set_model_lights(lights.to_vec());
        let owner_at = |index| s.shared.lock().scene.as_ref().unwrap().light_owner(index).unwrap();
        let mut owner = owner_at(1);
        s.set_model_lights(lights.to_vec());
        s.set_model_light(1, lights[1]);
        assert!(s.desktop_model_light_owner_is_current(&owner));
        let before = owner.clone();
        let changed = super::ModelLight { hue: 0.25, ..lights[1] };
        assert!(s.desktop_set_model_light(&mut owner, changed));
        assert!(s.desktop_model_light_owner_is_current(&owner));
        assert!(!s.desktop_model_light_owner_is_current(&before));
        assert_eq!(s.model_lights(), [lights[0], changed, lights[2]]);
        assert!(s.desktop_set_model_light(&mut owner, changed), "same owner's no-op stays admitted");
        let exact = s.model_lights();
        // Changes which restore equal authored bytes must not revive the old
        // receipt. The numeric index now/then belonging to someone else is
        // neither a selection nor an authorization to mutate it.
        s.delete_model_light(0);
        s.set_model_lights(exact.clone());
        let revision = s.edits();
        assert!(!s.desktop_model_light_owner_is_current(&owner));
        assert!(!s.desktop_move_model_light(&mut owner, 12.0, 4.0));
        assert!(!s.desktop_set_model_light(&mut owner, lights[0]));
        assert_eq!(s.desktop_duplicate_model_light(&owner), None);
        assert!(!s.desktop_delete_model_light(&owner));
        assert_eq!((s.model_lights(), s.edits()), (exact.clone(), revision));
        let mut now = owner_at(1);
        let other = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Other".into(), 64).unwrap();
        other.set_model_lights(exact.clone());
        assert!(!other.desktop_model_light_owner_is_current(&now));
        assert!(!other.desktop_set_model_light(&mut now, lights[0]));
        assert_eq!(other.model_lights(), exact);
        assert_eq!(s.desktop_duplicate_model_light(&now), Some(true));
        assert!(!s.desktop_model_light_owner_is_current(&now));
        let full = owner_at(1);
        assert_eq!(s.desktop_duplicate_model_light(&full), Some(false));
        assert!(s.desktop_model_light_owner_is_current(&full));
        assert!(s.desktop_delete_model_light(&full));
        assert!(!s.desktop_model_light_owner_is_current(&full));

        // Counter exhaustion is fail-closed, never a wrapping acceptance of
        // an earlier revision. Legacy light APIs retain their behavior.
        s.shared.lock().scene.as_mut().unwrap().light_list_revision = Some(u64::MAX);
        let mut last = owner_at(0);
        let change = super::ModelLight { intensity: 0.1, ..s.model_lights()[0] };
        assert!(!s.desktop_set_model_light(&mut last, change));
        assert_eq!(s.model_lights()[0], change);
        assert!(!s.desktop_model_light_owner_is_current(&last));
        assert!(s.shared.lock().scene.as_ref().unwrap().light_owner(0).is_none());
        s.delete_model_light(0);
        assert!(s.shared.lock().scene.as_ref().unwrap().light_owner(0).is_none());
        eprintln!(
            "NATIVE DESKTOP LIGHT RECEIPT EXECUTED: own edits, no-op, ABA, exact model, structural actions, counter exhaustion"
        );
    }

    #[test]
    fn mobile_studio_light_grab_rejects_reindex_aba_and_closed_or_foreign_visits_without_mutation() {
        let s =
            CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Mobile light".into(), 64).unwrap();
        let lights = [
            super::ModelLight { x: -3.0, y: 0.8, z: 0.5, hue: 0.1, saturation: 0.4, intensity: 0.5 },
            super::ModelLight { x: 0.0, y: 0.8, z: 0.5, hue: 0.4, saturation: 0.6, intensity: 0.6 },
            super::ModelLight { x: 3.0, y: 0.8, z: 0.5, hue: 0.8, saturation: 0.8, intensity: 0.7 },
        ];
        s.set_model_lights(lights.to_vec());
        let grab_at = |index| s.shared.lock().scene.as_ref().unwrap().studio_light_grab(index);
        assert!(grab_at(1).is_none(), "no visit before opening");
        s.set_lighting_studio(true);
        let grab = grab_at(1).unwrap();
        let competing = grab_at(1).unwrap();
        let second = super::ModelLight { hue: 0.25, ..lights[1] };
        assert!(s.change_studio_light_grab(grab.clone(), second));
        assert!(s.change_studio_light_grab(grab.clone(), second), "same holder remains live on a no-op");
        assert!(!s.studio_light_grab_current(competing));
        assert_eq!(s.model_lights(), [lights[0], second, lights[2]]);
        let current = s.model_lights();
        let refuse = |session: &CanvasSession, old: &std::sync::Arc<super::StudioLightGrab>| {
            let before = (session.model_lights(), session.edits());
            assert!(!session.studio_light_grab_current(old.clone()));
            assert!(session.studio_light_grab_settings(old.clone()).is_none());
            assert!(!session.move_studio_light_grab(old.clone(), 10.0, -3.0));
            assert!(!session.change_studio_light_grab(old.clone(), lights[0]));
            assert_eq!(session.duplicate_studio_light_grab(old.clone()), None);
            assert!(!session.delete_studio_light_grab(old.clone()));
            assert_eq!((session.model_lights(), session.edits()), before);
        };
        s.delete_model_light(0);
        refuse(&s, &grab);
        s.set_model_lights(current.clone());
        refuse(&s, &grab);
        let before_close = grab_at(1).unwrap();
        s.set_lighting_studio(true);
        assert!(s.studio_light_grab_current(before_close.clone()), "repeated open keeps this visit");
        s.set_lighting_studio(false);
        refuse(&s, &before_close);
        s.set_lighting_studio(true);
        assert_eq!(s.model_lights(), current);
        refuse(&s, &before_close);
        let fresh = grab_at(1).unwrap();
        let other =
            CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Foreign".into(), 64).unwrap();
        other.set_model_lights(current.clone());
        other.set_lighting_studio(true);
        refuse(&other, &fresh);

        assert_eq!(s.duplicate_studio_light_grab(fresh.clone()), Some(true));
        refuse(&s, &fresh);
        let full = grab_at(1).unwrap();
        assert_eq!(s.duplicate_studio_light_grab(full.clone()), Some(false));
        assert!(s.studio_light_grab_current(full.clone()), "ordinary cap does not change the list");
        assert!(s.delete_studio_light_grab(full.clone()));
        refuse(&s, &full);
        eprintln!(
            "NATIVE MOBILE STUDIO GRAB EXECUTED: exact visit, owner edits, ABA, foreign model, structural actions"
        );
    }

    #[test]
    fn mobile_studio_light_grab_uses_the_hit_and_current_geometry_through_continued_moves() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Mobile hit".into(), 64).unwrap();
        s.set_model_lights(vec![
            super::ModelLight { x: 0.0, y: 0.7, z: 0.2, hue: 0.1, saturation: 0.8, intensity: 0.35 },
            super::ModelLight { x: -1.8, y: 1.2, z: -0.5, hue: 0.5, saturation: 0.7, intensity: 0.2 },
        ]);
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MOBILE STUDIO HIT GPU");
        }
        frame(&s, 200);
        s.set_lighting_studio(true);
        frame(&s, 200);
        let index = 0;
        let at = s.model_light_on_screen(index).unwrap();
        // Use the actual visible hit, including the existing nearest-cube policy.
        let hit = s.model_light_at(at[0], at[1]).unwrap();
        let grab = s.studio_light_grab_at(at[0], at[1]).unwrap();
        let original = s.model_lights();
        assert_eq!(s.studio_light_grab_settings(grab.clone()).unwrap().light, original[hit as usize]);
        assert!(s.move_studio_light_grab(grab.clone(), 8.0, -3.0));
        assert!(s.move_studio_light_grab(grab.clone(), 7.0, 3.0));
        let settings = s.studio_light_grab_settings(grab.clone()).unwrap();
        let screen = s.model_light_on_screen(hit).unwrap();
        assert_eq!([settings.x, settings.y, settings.reach].as_slice(), screen.as_slice());
        assert_eq!(settings.light, s.model_lights()[hit as usize]);
        assert_ne!(settings.light, original[hit as usize]);
        for (i, light) in original.iter().enumerate() {
            if i != hit as usize {
                assert_eq!(s.model_lights()[i], *light);
            }
        }
        assert!(s.studio_light_grab_current(grab.clone()));
        assert!(s.add_model_light());
        assert!(!s.studio_light_grab_current(grab.clone()));
        assert!(s.studio_light_grab_settings(grab).is_none());
        eprintln!("NATIVE MOBILE STUDIO HIT EXECUTED: same snapshot, continued exact light, structural retirement");
    }

    #[test]
    fn native_point_light_publication_keeps_exact_frame_rasters_and_only_converts_effective_sources() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Retained lights".into(), 64)
            .unwrap();
        let front = super::ModelLight { x: 0.0, y: 0.0, z: 4.0, hue: 0.0, saturation: 0.25, intensity: 0.8 };
        let side = super::ModelLight { x: -2.0, y: 2.0, z: 1.0, hue: 0.73, saturation: 0.9, intensity: 0.65 };
        let work = |session: &CanvasSession| session.shared.lock().scene.as_ref().unwrap().point_light_work;
        let exact = |session: &CanvasSession| {
            let st = session.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let bits =
                |l: menrva_gpu::Light| (l.place.map(f32::to_bits), l.color.map(f32::to_bits), l.intensity.to_bits());
            let old: Vec<_> = scene.lights.iter().map(|l| bits(l.to_gpu())).collect();
            let held: Vec<_> = scene.view.as_ref().unwrap().lights.iter().copied().map(bits).collect();
            assert_eq!(held, old);
            (held.len(), scene.view.as_ref().unwrap().lights.capacity())
        };
        // The model may already have nondefault settings before any renderer.
        s.set_model_lights(vec![front, side]);
        s.set_model_lights(vec![front, side]);
        assert_eq!(work(&s), (0, 0, 0));
        assert!(s.shared.lock().scene.as_ref().unwrap().view.is_none());
        assert!(s.set_model_texture(0, 0, [170u8, 100, 60, 255].repeat(64 * 64)));
        assert!(s.set_model_texture(0, 1, [95u8, 95, 95, 255].repeat(64 * 64)));
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE RETAINED POINT LIGHT GPU");
        }
        frame(&s, 200);
        assert_eq!(work(&s), (1, 2, 0));
        assert_eq!(exact(&s).0, 2);
        s.set_color(0.3, 0.5, 0.8);
        dab(&s);
        frame(&s, 200);
        assert!(s.info().can_undo);
        let paint = s.model_pixels().unwrap().pixels;
        assert_eq!(work(&s), (1, 2, 0));
        let owner = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let canvas = st.canvas.as_ref().unwrap();
            (
                scene.current,
                scene.channel,
                scene.tile_chosen,
                scene.look.clone(),
                scene.orbit(),
                st.doc.clone(),
                st.color,
                canvas.id(),
                (canvas.steps_made(), canvas.undo_step(), canvas.redo_step()),
            )
        };
        let before = owner();
        // Two real idle frames must do no point-light list work. The literal
        // former frame branch then converts and collects once on the same
        // renderer; compare the entire native RGBA picture, not a luminance
        // sample or a replacement software renderer.
        let compare = |session: &CanvasSession| {
            let prior = work(session);
            let (n, capacity) = exact(session);
            let actual = frame_pixels(session, 200);
            assert_eq!(frame_pixels(session, 200), actual);
            assert_eq!(work(session), prior);
            assert_eq!(exact(session), (n, capacity));
            session.shared.lock().scene.as_mut().unwrap().former_point_light_frame_list = true;
            assert_eq!(frame_pixels(session, 200), actual);
            session.shared.lock().scene.as_mut().unwrap().former_point_light_frame_list = false;
            assert_eq!(work(session), (prior.0 + 1, prior.1 + n, prior.2 + usize::from(n != 0)));
            assert_eq!(exact(session).0, n);
            actual
        };
        let edit = |change: &dyn Fn(), expected: usize| {
            let prior = work(&s);
            let revision = s.edits();
            change();
            // Before a new window frame, CPU-side capture inputs already
            // match the authored list; one actual edit produces one update.
            assert_eq!(work(&s), (prior.0 + 1, prior.1 + expected, prior.2));
            assert_eq!(exact(&s).0, expected);
            assert_eq!(s.edits(), revision + 1);
        };
        let lit = compare(&s);
        edit(&|| s.set_model_lights(Vec::new()), 0);
        let unlit = compare(&s);
        assert_ne!(lit, unlit, "the removed authored lights really changed the picture");
        let none = work(&s);
        let revision = s.edits();
        s.set_model_lights(Vec::new());
        s.set_model_light(u32::MAX, front);
        s.delete_model_light(u32::MAX);
        assert!(!s.duplicate_model_light(u32::MAX));
        assert_eq!((work(&s), s.edits()), (none, revision));
        edit(&|| assert!(s.add_model_light()), 1);
        edit(&|| s.set_model_light(0, front), 1);
        edit(&|| assert!(s.duplicate_model_light(0)), 2);
        edit(&|| assert!(s.add_model_light()), 3);
        edit(&|| assert!(s.add_model_light()), 4);
        let full = work(&s);
        let revision = s.edits();
        let all = s.model_lights();
        let mut over = all.clone();
        over.push(side);
        s.set_model_lights(over);
        s.set_model_light(0, all[0]);
        assert!(!s.add_model_light() && !s.duplicate_model_light(0));
        assert_eq!((work(&s), s.edits()), (full, revision));
        edit(&|| s.delete_model_light(1), 3);
        let normal = compare(&s);
        let before_studio = work(&s);
        s.set_lighting_studio(true);
        assert_eq!(work(&s), before_studio);
        assert_ne!(compare(&s), normal);
        let before_turn = work(&s);
        s.studio_turn(14.0, -6.0);
        assert_eq!(work(&s), before_turn, "orientation is not a list edit");
        let turned = compare(&s);
        let old = s.model_lights()[0];
        edit(&|| s.move_model_light(0, 20.0, 0.0), 3);
        assert_ne!(s.model_lights()[0], old);
        assert_ne!(compare(&s), turned);
        s.set_lighting_studio(false);
        let normal = compare(&s);
        let current = work(&s);
        assert_eq!(owner(), before);
        assert_eq!(s.model_pixels().unwrap().pixels, paint);

        // Recreating the real GPU view must not carry default lights or an
        // old converted-list receipt across the new owner.
        {
            let mut st = s.shared.lock();
            let scene = st.scene.as_mut().unwrap();
            scene.orbit = scene.view.as_ref().map(|view| view.orbit);
            scene.view = None;
        }
        assert_eq!(frame_pixels(&s, 200), normal);
        assert_eq!(work(&s), (current.0 + 1, current.1 + 3, current.2));
        assert_eq!(compare(&s), normal);
        assert_eq!(owner(), before);
        assert_eq!(s.model_pixels().unwrap().pixels, paint);

        // The actual saved asset restores authored list custody before the
        // first draw of its own new renderer, even without a live list edit.
        let dir = std::env::temp_dir().join(format!(
            "menrva-retained-point-lights-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let path = dir.to_string_lossy().into_owned();
        let kept = s.model_lights();
        s.save(path.clone()).unwrap();
        let reopened = CanvasSession::open(path).unwrap();
        assert_eq!(reopened.model_lights(), kept);
        assert_eq!(work(&reopened), (0, 0, 0));
        {
            let mut st = reopened.shared.lock();
            st.window_size = (200, 200);
            st.gpu = s.shared.lock().gpu.clone();
            st.ensure_canvas();
        }
        frame(&reopened, 200);
        assert_eq!(work(&reopened), (1, 3, 0));
        let _ = compare(&reopened);
        assert_eq!(reopened.model_pixels().unwrap().pixels, paint);
        assert_eq!(owner(), before);
        assert_eq!(s.model_lights(), kept);
        eprintln!(
            "NATIVE RETAINED POINT LIGHTS EXECUTED: full normal/Studio RGBA, exact converted bits, effective edits and recreation, zero idle list conversions"
        );
    }

    #[test]
    fn actual_model_discrete_point_light_pictures_use_current_lists_without_waiting_for_a_window_frame() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Lights".into(), 64).unwrap();
        assert!(s.set_model_texture(0, 0, [170u8, 100, 60, 255].repeat(64 * 64)));
        assert!(s.set_model_texture(0, 1, [95u8, 95, 95, 255].repeat(64 * 64)));
        s.set_model_lights(Vec::new());
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE DISCRETE POINT LIGHT PICTURE GPU");
        }
        frame(&s, 200);
        s.choose_channel_tile(1);
        frame(&s, 200);
        s.set_color(1.0, 1.0, 1.0);
        dab(&s);
        assert!(s.info().can_undo);
        let paint = s.model_pixels().unwrap().pixels;
        frame(&s, 200);
        let owner = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let canvas = st.canvas.as_ref().unwrap();
            assert!(st.frame_thread.is_none() && st.lapse_wanted.is_none());
            (
                scene.current,
                scene.channel,
                scene.tile_chosen,
                scene.look.clone(),
                scene.orbit().unwrap(),
                st.doc.clone(),
                st.color,
                canvas.id(),
                (canvas.steps_made(), canvas.undo_step(), canvas.redo_step()),
                scene.light_turn,
                scene.environment_name.clone(),
                scene.exposure,
            )
        };
        let before = owner();
        let exact_view = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let want: Vec<_> = scene.lights.iter().map(|l| l.to_gpu()).collect();
            let actual = scene.view.as_ref().unwrap().lights.clone();
            assert_eq!(actual, want, "the retained renderer must have the newly authored list before a window frame");
            actual
        };
        let side = 13;
        let capture = || {
            let p = s.pick(100.0, 100.0, side).unwrap();
            assert!(p.rgb.is_some() && !p.from_layer);
            assert_eq!(owner(), before);
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let seen = scene.seen.as_ref().unwrap();
            assert_eq!((seen.revision, seen.size), (st.revision, (200, 200)));
            (p, seen.pixels.as_ptr() as usize, seen.revision)
        };
        let control = |p: &crate::pick::Pick| {
            frame(&s, 200);
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap();
            let scene = st.scene.as_mut().unwrap();
            let [r, g, b] = crate::SURROUND;
            let pixels = scene
                .view
                .as_mut()
                .unwrap()
                .picture(gpu, 200, 200, [f64::from(r), f64::from(g), f64::from(b), 1.0])
                .unwrap();
            assert_eq!(scene.seen.as_ref().unwrap().pixels, pixels);
            assert_eq!(p.pixels, super::window_round(&pixels, (200, 200), (100.0, 100.0), side));
        };
        let baseline = capture();
        assert!(exact_view().is_empty());
        let edits = s.edits();
        let front = super::ModelLight { x: 0.0, y: 0.0, z: 4.0, hue: 0.0, saturation: 0.0, intensity: 0.6 };
        s.set_model_lights(vec![front]);
        assert_eq!(s.edits(), edits + 1);
        assert_eq!(exact_view(), [menrva_gpu::Light { place: [0.0, 0.0, 4.0], color: [1.0; 3], intensity: 0.6 }]);
        let white = capture();
        assert_ne!(white.0.pixels, baseline.0.pixels);
        assert_eq!(white.0.rgb, baseline.0.rgb);
        assert_ne!(white.2, baseline.2);
        control(&white.0);

        let red = super::ModelLight { hue: 0.0, saturation: 1.0, intensity: 0.8, ..front };
        s.set_model_light(0, red);
        assert_eq!(s.edits(), edits + 2);
        assert_eq!(
            exact_view(),
            [menrva_gpu::Light { place: [0.0, 0.0, 4.0], color: [1.0, 0.0, 0.0], intensity: 0.8 }]
        );
        // Save the new light without any loupe or window frame in between.
        let dir = std::env::temp_dir().join(format!(
            "menrva-point-light-picture-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let path = dir.to_string_lossy().into_owned();
        s.save(path.clone()).unwrap();
        assert_eq!(s.edits_saved(), Some(s.edits()));
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("artwork.json")).unwrap()).unwrap();
        let saved: super::SavedModel = serde_json::from_value(value["model"].clone()).unwrap();
        assert_eq!(saved.lights, Some(vec![red]));
        let n = super::THUMBNAIL_SIDE;
        let actual = crate::project::read_png(&dir.join("thumbnail.png"), n, n).unwrap();
        frame(&s, 200);
        let want = {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap();
            let [r, g, b] = crate::SURROUND;
            let pixels = st
                .scene
                .as_mut()
                .unwrap()
                .view
                .as_mut()
                .unwrap()
                .picture(gpu, n, n, [f64::from(r), f64::from(g), f64::from(b), 1.0])
                .unwrap();
            crate::project::thumbnail(&pixels, n, n, n).2
        };
        assert_eq!(actual, want);
        assert_eq!(CanvasSession::open(path).unwrap().model_lights(), [red]);
        let tinted = capture();
        assert_ne!(tinted.0.pixels, white.0.pixels);
        assert_eq!(tinted.0.rgb, baseline.0.rgb);
        assert_ne!(tinted.2, white.2);
        control(&tinted.0);

        // The other discrete list actions must also publish their list before a
        // window frame. A light behind the surface need not change that surface's pixels.
        assert!(s.add_model_light());
        assert_eq!(exact_view().len(), 2);
        assert_eq!(s.edits(), edits + 3);
        let added = capture();
        assert_ne!(added.2, tinted.2);
        control(&added.0);
        assert!(s.duplicate_model_light(0));
        let copied = exact_view();
        assert_eq!(copied.len(), 3);
        assert_eq!(copied[2], menrva_gpu::Light { place: [1.0, 0.0, 4.0], color: [1.0, 0.0, 0.0], intensity: 0.8 });
        assert_eq!(s.edits(), edits + 4);
        let duplicated = capture();
        assert_ne!(duplicated.2, added.2);
        control(&duplicated.0);
        s.delete_model_light(0);
        assert_eq!(exact_view().as_slice(), &copied[1..]);
        assert_eq!(s.edits(), edits + 5);
        let deleted = capture();
        assert_ne!(deleted.2, duplicated.2);
        control(&deleted.0);
        let current = s.model_lights();
        s.set_model_lights(current.clone());
        s.set_model_light(0, current[0]);
        s.delete_model_light(u32::MAX);
        assert!(!s.duplicate_model_light(u32::MAX));
        let again = capture();
        assert_eq!((again.1, again.2, s.edits()), (deleted.1, deleted.2, edits + 5));
        assert_eq!(again.0.pixels, deleted.0.pixels);
        assert_eq!(s.model_pixels().unwrap().pixels, paint);
        assert_eq!(owner(), before);
        eprintln!(
            "ACTUAL DISCRETE POINT LIGHT PICTURES NATIVE EXECUTED: exact lists, loupe, saved picture, no paint change"
        );
    }

    #[test]
    fn actual_studio_turn_admission_preserves_generated_quaternion_components_and_normalizes_legacy() {
        let bits = |q: [f32; 4]| q.map(f32::to_bits);
        let mut former_changes = 0;
        for i in 0..2048 {
            let yaw = i as f32 * std::f32::consts::TAU / 2048.0 - std::f32::consts::PI;
            for j in 0..=32 {
                let pitch = super::STUDIO_LOWEST + (super::STUDIO_HIGHEST - super::STUDIO_LOWEST) * j as f32 / 32.0;
                let rotation = super::Orbit::rotation_of(yaw, pitch);
                assert_eq!(super::unit_turn(rotation).map(bits), Some(bits(rotation)));
                let length = rotation.iter().map(|v| v * v).sum::<f32>().sqrt();
                let former = rotation.map(|v| v / length);
                former_changes += usize::from(bits(former) != bits(rotation));
                if j == 0 || j == 32 {
                    let orbit = super::Orbit { target: [0.0; 3], rotation, distance: 22.0, fov: 0.7 };
                    let (_, recovered) = super::yaw_pitch(&orbit);
                    assert!((recovered - pitch).abs() <= super::STUDIO_PITCH_ROUNDOFF);
                }
            }
        }
        assert!(former_changes > 0, "the old saved-turn normalization really changed generated components");
        let unit = super::unit_turn([1.0, 2.0, 3.0, 4.0]).unwrap();
        assert_eq!(super::unit_turn(unit).map(bits), Some(bits(unit)));
        assert_eq!(super::unit_turn([0.0, 0.0, 0.0, 2.0]), Some([0.0, 0.0, 0.0, 1.0]));
        for invalid in [[0.0; 4], [0.0, 0.0, 0.0, 1e-5], [f32::NAN; 4], [f32::INFINITY; 4]] {
            assert_eq!(super::unit_turn(invalid), None);
        }
    }

    #[test]
    fn actual_model_studio_move_turn_cancel_are_finite_current_and_persist_exact_owners() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Light Turn".into(), 64).unwrap();
        let front = super::ModelLight { x: 0.0, y: 0.0, z: 4.0, hue: 0.0, saturation: 0.0, intensity: 0.6 };
        s.set_model_lights(vec![front]);
        assert!(s.set_model_texture(0, 0, [170u8, 100, 60, 255].repeat(64 * 64)));
        assert!(s.set_model_texture(0, 1, [95u8, 95, 95, 255].repeat(64 * 64)));
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MODEL LIGHT MOVE TURN GPU");
        }
        frame(&s, 200);
        s.choose_channel_tile(1);
        frame(&s, 200);
        s.set_color(1.0, 1.0, 1.0);
        dab(&s);
        assert!(s.info().can_undo);
        let paint = s.model_pixels().unwrap().pixels;
        frame(&s, 200);
        let owner = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let canvas = st.canvas.as_ref().unwrap();
            assert!(st.frame_thread.is_none() && st.lapse_wanted.is_none());
            (
                scene.current,
                scene.channel,
                scene.tile_chosen,
                scene.look.clone(),
                scene.orbit().unwrap(),
                st.doc.clone(),
                st.color,
                canvas.id(),
                (canvas.steps_made(), canvas.undo_step(), canvas.redo_step()),
                scene.exposure,
                scene.environment_name.clone(),
            )
        };
        let before = owner();
        let state = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let view = scene.view.as_ref().unwrap();
            (
                scene.light_turn,
                scene.light_turn_kept,
                scene.studio,
                scene.lights.clone(),
                view.light_turn,
                view.lights.clone(),
                st.revision,
                scene.studio_open,
            )
        };
        let bits = |turn: Option<[f32; 4]>| turn.map(|q| q.map(f32::to_bits));
        let assert_current = || {
            let now = state();
            assert_eq!(now.4.map(f32::to_bits), now.0.unwrap_or([0.0, 0.0, 0.0, 1.0]).map(f32::to_bits));
            assert_eq!(now.5, now.3.iter().map(|light| light.to_gpu()).collect::<Vec<_>>());
            assert_eq!(owner(), before);
            now
        };

        s.set_lighting_studio(true);
        let first = state();
        assert_eq!(first.0, None);
        s.studio_turn(0.0, 0.0);
        s.studio_turn(f32::NAN, 12.0);
        s.studio_turn(0.0, f32::INFINITY);
        s.move_model_light(0, 0.0, 0.0);
        s.move_model_light(0, f32::INFINITY, 0.0);
        s.move_model_light(u32::MAX, 12.0, 4.0);
        assert_eq!(state(), first);

        // The default studio's right axis is +X. A move beyond the already
        // admitted X limit cannot adopt its camera turn or manufacture an edit.
        s.set_model_light(0, super::ModelLight { x: 10000.0, ..front });
        let at_bound = state();
        s.move_model_light(0, 20.0, 0.0);
        assert_eq!(state(), at_bound);
        s.set_model_light(0, front);
        let before_cancel = state();
        s.studio_turn(10.0, 4.0);
        let to_cancel = assert_current();
        assert!(to_cancel.0.is_some());
        assert_eq!(to_cancel.6, before_cancel.6 + 1);
        s.put_back_light_turn();
        let cancelled = assert_current();
        assert_eq!((cancelled.0, cancelled.2), (None, None));
        assert_eq!(cancelled.6, to_cancel.6 + 1);
        s.put_back_light_turn();
        assert_eq!(state(), cancelled);
        s.set_lighting_studio(false);
        frame(&s, 200);

        let side = 13;
        let capture = || {
            let p = s.pick(100.0, 100.0, side).unwrap();
            assert!(p.rgb.is_some() && !p.from_layer);
            assert_eq!(owner(), before);
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let seen = scene.seen.as_ref().unwrap();
            assert_eq!((seen.revision, seen.size), (st.revision, (200, 200)));
            (p, seen.revision)
        };
        let control = |p: &crate::pick::Pick| {
            frame(&s, 200);
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap();
            let scene = st.scene.as_mut().unwrap();
            let [r, g, b] = crate::SURROUND;
            let pixels = scene
                .view
                .as_mut()
                .unwrap()
                .picture(gpu, 200, 200, [f64::from(r), f64::from(g), f64::from(b), 1.0])
                .unwrap();
            assert_eq!(scene.seen.as_ref().unwrap().pixels, pixels);
            assert_eq!(p.pixels, super::window_round(&pixels, (200, 200), (100.0, 100.0), side));
        };
        let baseline = capture();
        s.set_lighting_studio(true);
        s.studio_turn(32.0, 18.0);
        let turned = assert_current();
        assert_eq!(turned.6, baseline.1 + 1);
        assert_eq!(bits(turned.0), bits(turned.2.map(|orbit| orbit.rotation)));
        s.set_lighting_studio(false);
        let lit = capture(); // new point-light orientation, before an ordinary window draw
        assert_ne!(lit.0.pixels, baseline.0.pixels);
        assert_eq!(lit.0.rgb, baseline.0.rgb);
        control(&lit.0);

        s.set_lighting_studio(true);
        s.studio_turn(0.0, 100000.0);
        let at_top = assert_current();
        assert!((super::yaw_pitch(&at_top.2.unwrap()).1 - super::STUDIO_HIGHEST).abs() <= super::STUDIO_PITCH_ROUNDOFF);
        s.studio_turn(0.0, 100000.0);
        assert_eq!(state(), at_top, "another outward drag at the pitch stop is not an edit");
        s.put_back_light_turn();
        let restored = assert_current();
        assert_eq!(bits(restored.0), bits(turned.0));
        assert_eq!(restored.6, at_top.6 + 1);
        assert_eq!(restored.2, None);
        s.set_lighting_studio(false);
        let again = capture();
        assert_eq!(again.0.pixels, lit.0.pixels);
        assert_ne!(again.1, lit.1);
        control(&again.0);

        // The original drag geometry: position on the actual studio camera
        // follows the requested onscreen displacement at its own depth.
        s.set_lighting_studio(true);
        let from = s.model_light_on_screen(0).unwrap();
        let before_move = state();
        s.move_model_light(0, 12.0, -7.0);
        let moved = assert_current();
        let to = s.model_light_on_screen(0).unwrap();
        assert!((to[0] - from[0] - 12.0).abs() < 0.03 && (to[1] - from[1] + 7.0).abs() < 0.03);
        assert_ne!(moved.3, before_move.3);
        assert_eq!(moved.6, before_move.6 + 1);
        assert_eq!(bits(moved.0), bits(turned.0));
        s.set_lighting_studio(false);

        let dir = std::env::temp_dir().join(format!(
            "menrva-light-turn-move-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let path = dir.to_string_lossy().into_owned();
        let persisted = || {
            let now = assert_current();
            s.save(path.clone()).unwrap(); // before a loupe or normal frame
            assert_eq!(s.edits_saved(), Some(s.edits()));
            let value: serde_json::Value =
                serde_json::from_slice(&std::fs::read(dir.join("artwork.json")).unwrap()).unwrap();
            let saved: super::SavedModel = serde_json::from_value(value["model"].clone()).unwrap();
            assert_eq!(bits(saved.light_turn), bits(now.0));
            assert_eq!(saved.lights.as_ref(), Some(&now.3));
            let reopened = CanvasSession::open_to_read(path.clone()).unwrap();
            let st = reopened.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            assert_eq!(bits(scene.light_turn), bits(now.0));
            assert_eq!(scene.lights, now.3);
            assert_eq!(owner(), before);
        };
        persisted();
        let n = super::THUMBNAIL_SIDE;
        let saved_picture = crate::project::read_png(&dir.join("thumbnail.png"), n, n).unwrap();
        frame(&s, 200);
        let want = {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap();
            let [r, g, b] = crate::SURROUND;
            let pixels = st
                .scene
                .as_mut()
                .unwrap()
                .view
                .as_mut()
                .unwrap()
                .picture(gpu, n, n, [f64::from(r), f64::from(g), f64::from(b), 1.0])
                .unwrap();
            crate::project::thumbnail(&pixels, n, n, n).2
        };
        assert_eq!(saved_picture, want);
        let moved_picture = capture();
        assert_eq!(moved_picture.0.rgb, baseline.0.rgb);
        assert_ne!(moved_picture.1, again.1);
        control(&moved_picture.0);

        // A very large but finite motion stays within the same saved position
        // bounds as direct light editing, with no nonfinite coordinate published.
        s.set_lighting_studio(true);
        let before_large = state();
        s.move_model_light(0, 1_000_000.0, -1_000_000.0);
        let bounded = assert_current();
        let light = bounded.3[0];
        let position = [light.x, light.y, light.z];
        assert!(position.into_iter().all(|v| v.is_finite() && v.abs() <= 10000.0));
        assert!(position.into_iter().any(|v| v.abs() == 10000.0));
        assert_eq!(bounded.6, before_large.6 + 1);
        s.set_lighting_studio(false);
        persisted();
        assert_eq!(s.model_pixels().unwrap().pixels, paint);
        assert_eq!(owner(), before);
        eprintln!(
            "ACTUAL MODEL LIGHT MOVE TURN NATIVE EXECUTED: finite bounds, exact no-ops, cancel, cache, view and save/reopen"
        );
    }

    #[test]
    fn native_studio_geometry_borrows_authored_positions_and_pairs_settings_in_one_snapshot() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Lights".into(), 64).unwrap();
        let lights = vec![
            super::ModelLight { x: -0.0, y: 0.7, z: 0.2, hue: 0.1, saturation: 0.8, intensity: 0.35 },
            super::ModelLight { x: -0.0, y: 0.7, z: 0.2, hue: 0.65, saturation: 0.9, intensity: 0.6 },
            super::ModelLight { x: -1.8, y: 1.2, z: -0.5, hue: 0.5, saturation: 0.7, intensity: 0.2 },
            super::ModelLight { x: 0.0, y: 0.0, z: 10000.0, hue: 0.9, saturation: 0.9, intensity: 0.0 },
        ];
        s.set_model_lights(lights.clone());
        assert!(s.model_light_on_screen(0).is_none());
        assert!(s.desktop_model_light_on_screen(0).is_none());
        assert!(s.model_light_at(100.0, 100.0).is_none());
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE BORROWED STUDIO LIGHT GEOMETRY GPU");
        }
        frame(&s, 200);
        s.set_lighting_studio(true);
        frame(&s, 200);
        let paint = s.model_pixels().unwrap().pixels;
        let orbit = {
            let st = s.shared.lock();
            st.scene.as_ref().unwrap().studio_orbit().unwrap()
        };
        let first_picture = frame_pixels(&s, 200);
        let owner = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let canvas = st.canvas.as_ref().unwrap();
            (
                st.doc.clone(),
                st.revision,
                st.color,
                scene.current,
                scene.channel,
                scene.look.clone(),
                scene.orbit().unwrap(),
                scene.studio,
                scene.lights.clone(),
                scene.view.as_ref().unwrap().lights.clone(),
                canvas.id(),
                (canvas.steps_made(), canvas.undo_step(), canvas.redo_step()),
            )
        };
        for (case, (w, h, yaw, pitch)) in
            [(200u32, 200u32, 0.0, 0.0), (320, 173, 0.4, 0.15), (173, 320, -0.8, 0.5), (1, 1, 0.2, -0.2)]
                .into_iter()
                .enumerate()
        {
            let actual_orbit = super::Orbit { rotation: super::Orbit::rotation_of(yaw, pitch), ..orbit };
            let old = {
                let mut st = s.shared.lock();
                st.window_size = (w, h);
                let scene = st.scene.as_mut().unwrap();
                scene.studio = Some(actual_orbit);
                let view = scene.view.as_ref().unwrap();
                // Literal former all-light conversion and geometry read, independent
                // of the new borrowed helper's place extraction.
                let former: Vec<_> = scene.lights.iter().map(|l| l.to_gpu()).collect();
                let borrowed = scene.lights_view(view);
                assert_eq!(borrowed.lights.as_ptr(), scene.lights.as_ptr());
                assert_eq!(borrowed.lights.len(), former.len());
                former
                    .iter()
                    .enumerate()
                    .map(|(i, light)| {
                        let authored = scene.lights[i];
                        assert_eq!(
                            light.place.map(f32::to_bits),
                            [authored.x, authored.y, authored.z].map(f32::to_bits)
                        );
                        let at = view.place_on_screen(&actual_orbit, light.place, w, h);
                        assert_eq!(
                            borrowed.light_on_screen(&actual_orbit, i, w, h).map(|v| v.map(f32::to_bits)),
                            at.map(|v| v.map(f32::to_bits))
                        );
                        (authored, at)
                    })
                    .collect::<Vec<_>>()
            };
            let before = owner();
            let mut probes = vec![[w as f32 / 2.0, h as f32 / 2.0], [-1e6, -1e6], [f32::NAN, 0.0]];
            for (i, (light, at)) in old.iter().enumerate() {
                let exact = at.map(|at| (light, at.map(f32::to_bits)));
                let actual = s.desktop_model_light_on_screen(i as u32);
                assert_eq!(actual.as_ref().map(|(l, at)| (l, at.map(f32::to_bits))), exact);
                assert_eq!(
                    s.model_light_on_screen(i as u32).map(|v| v.into_iter().map(f32::to_bits).collect::<Vec<_>>()),
                    at.map(|v| v.map(f32::to_bits).to_vec())
                );
                if let Some([x, y, r]) = at {
                    probes.extend([[*x, *y], [*x + 2.0, *y - 2.0], [*x + *r + super::LIGHT_SLACK, *y]]);
                }
            }
            assert!(s.model_light_on_screen(u32::MAX).is_none());
            assert!(s.desktop_model_light_on_screen(u32::MAX).is_none());
            if case == 0 {
                assert_eq!(old[0].1, old[1].1, "coincident but differently coloured lights");
                assert!(old[3].1.is_none(), "actual light behind camera is not a hit");
                let [x, y, _] = old[0].1.unwrap();
                assert_eq!(s.model_light_at(x, y), Some(0), "the old first tied light still wins");
            }
            for [x, y] in probes {
                // Identical former hit distance, cutoff, ordered minimum and tie.
                let expected = old
                    .iter()
                    .enumerate()
                    .filter_map(|(i, (_, at))| {
                        let [lx, ly, reach] = (*at)?;
                        let d = ((lx - x).powi(2) + (ly - y).powi(2)).sqrt();
                        (d <= reach + super::LIGHT_SLACK).then_some((i, d))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(i, _)| i as u32);
                assert_eq!(s.model_light_at(x, y), expected);
            }
            assert_eq!(owner(), before);
        }
        {
            let mut st = s.shared.lock();
            st.window_size = (200, 200);
            st.scene.as_mut().unwrap().studio = Some(orbit);
        }
        assert_eq!(
            frame_pixels(&s, 200),
            first_picture,
            "read-only light queries did not change the actual studio raster"
        );
        assert_eq!(s.model_lights(), lights);
        assert_eq!(s.model_pixels().unwrap().pixels, paint);
        assert_eq!(s.shared.lock().gpu.as_ref().unwrap().errors(), 0);
        eprintln!(
            "NATIVE BORROWED STUDIO GEOMETRY EXECUTED: exact former projection, ties, behind/invalid, source/position and pixels"
        );
    }

    #[test]
    fn the_studio_adds_moves_and_keeps_lights() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
        // two white lights to begin with; four at most
        assert_eq!(s.model_lights().len(), 2);
        assert!(s.model_lights().iter().all(|l| l.saturation == 0.0));
        assert!(s.add_model_light());
        assert!(s.duplicate_model_light(0));
        assert!(!s.add_model_light() && !s.duplicate_model_light(1));
        assert_eq!(s.model_lights().len(), 4);
        let copy = s.model_lights()[3];
        assert_eq!((copy.y, copy.intensity), (s.model_lights()[0].y, s.model_lights()[0].intensity));
        s.delete_model_light(3);
        s.delete_model_light(9);
        assert_eq!(s.model_lights().len(), 3);
        let red = super::ModelLight { hue: 0.0, saturation: 1.0, intensity: 2.0, ..s.model_lights()[2] };
        s.set_model_light(2, red);
        assert_eq!(s.model_lights()[2].intensity, 1.0);
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        s.set_lighting_studio(true);
        frame(&s, 200);
        // the new light, picked where its cube shows, dragged across the screen
        let at = s.model_light_on_screen(2).unwrap();
        assert_eq!(s.model_light_at(at[0] + 2.0, at[1] - 2.0), Some(2));
        assert_eq!(s.model_light_at(at[0] + 150.0, at[1] + 150.0), None);
        s.move_model_light(2, 20.0, 0.0);
        let moved = s.model_light_on_screen(2).unwrap();
        assert!((moved[0] - at[0] - 20.0).abs() < 0.5 && (moved[1] - at[1]).abs() < 0.5, "{at:?} -> {moved:?}");
        // the camera goes round and nearer; the light goes with the view
        s.studio_turn(40.0, 0.0);
        s.studio_zoom(1.5);
        frame(&s, 200);
        assert_ne!(s.model_light_on_screen(2).unwrap(), moved);
        s.set_lighting_studio(false);
        frame(&s, 200);
        // its one mesh, hidden and kept so
        let info = s.model_info().unwrap();
        assert_eq!(info.submeshes, [super::SubmeshInfo { name: "Mesh 1".into(), texture_set: 0 }]);
        assert!(s.submesh_thumbnail(0, 32).unwrap().rgba.chunks(4).any(|p| p[3] == 255));
        s.set_submesh_hidden(0, true);
        assert_eq!(s.submeshes_hidden(), [true]);
        frame(&s, 200);
        // kept with the model
        let dir = std::env::temp_dir().join(format!("procraft-lights-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        s.save(dir.to_string_lossy().into_owned()).unwrap();
        let again = CanvasSession::open(dir.to_string_lossy().into_owned()).unwrap();
        assert_eq!(again.model_lights(), s.model_lights());
        assert_eq!(again.submeshes_hidden(), [true]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_turntable_pulls_back_half_way_and_exports_as_gif_and_png() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        let turntable = super::Turntable { swing: false, seconds: 1.0, zoom: 1.0, ease: 1.0, environment: false };
        let covered = |t: super::Turntable, i: u32| {
            let p = s.model_turntable_picture(i, 8, t, 100, 100, false).unwrap();
            let s = crate::SURROUND.map(|c| (c * 255.0).round() as i32);
            p.rgba.chunks(4).filter(|px| (0..3).any(|k| (i32::from(px[k]) - s[k]).abs() > 12)).count()
        };
        let (near, far) = (covered(turntable, 0), covered(turntable, 4));
        assert!(far * 2 < near, "pulled back: {near} -> {far}");
        let still = super::Turntable { zoom: 0.0, ..turntable };
        let (a, b) = (covered(still, 0), covered(still, 4));
        assert!(a.abs_diff(b) * 10 < a, "no pull: {a} vs {b}");
        let dir = std::env::temp_dir();
        let gif = dir.join(format!("procraft-turn-{}.gif", std::process::id()));
        s.export_model_gif(gif.to_string_lossy().into_owned(), turntable, 40, 30, 8.0).unwrap();
        assert!(std::fs::read(&gif).unwrap().starts_with(b"GIF89a"));
        let png = dir.join(format!("procraft-turn-{}.png", std::process::id()));
        s.export_model_apng(png.to_string_lossy().into_owned(), turntable, 40, 30, 8.0).unwrap();
        assert!(std::fs::read(&png).unwrap().get(1..4) == Some(b"PNG".as_slice()));
        let _ = (std::fs::remove_file(&gif), std::fs::remove_file(&png));
    }

    #[test]
    fn roughness_and_metalness_are_painted_in_their_own_layers() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        dab(&s);
        let colour = painted(&s);
        assert!(colour > 20, "{colour}");
        // roughness: the same layers, the dab on the colour laid down there too
        assert_eq!(s.model_channel(), 0);
        s.set_model_channel(1);
        assert_eq!(s.model_channel(), 1);
        assert!(painted(&s).abs_diff(colour) * 10 < colour, "{} {colour}", painted(&s));
        s.stroke_begin(PointerKind::Stylus, vec![sample(70.0, 100.0, 0.0)]);
        s.stroke_end(vec![sample(130.0, 100.0, 50.0)]);
        frame(&s, 200);
        let rough = painted(&s);
        assert!(rough > colour, "{rough}");
        // a layer added here is a layer of the colour too
        let added = s.add_layer();
        assert!(added != 0);
        s.set_model_channel(0);
        assert_eq!(painted(&s), colour);
        assert!(s.layers().iter().any(|l| l.id == added));
        // exports take every channel whichever is painted on: the colour and roughness as
        // painted, the metalness painted with the brush's (none, as the plain one)
        s.set_model_channel(2);
        assert_eq!(painted(&s), 0);
        let dir = std::env::temp_dir().join(format!("procraft-channels-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let pngs = s.export_model_textures(dir.join("t").to_string_lossy().into_owned()).unwrap();
        let names: Vec<String> =
            pngs.iter().filter_map(|p| std::path::Path::new(p).file_name()?.to_str().map(str::to_owned)).collect();
        let set = super::file_stem(&s.model_info().unwrap().texture_sets[0], "Material");
        assert_eq!(names, ["Color", "Roughness", "Metallic"].map(|c| format!("{set}-{c}.png")));
        let read = |p: &str| {
            let mut reader =
                png::Decoder::new(std::io::BufReader::new(std::fs::File::open(p).unwrap())).read_info().unwrap();
            let mut px = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut px).unwrap();
            px.chunks(4).map(|p| (p[0], p[3])).collect::<Vec<_>>()
        };
        let plain = (255, 255);
        assert!(read(&pngs[0]).iter().any(|&p| p != plain));
        assert!(read(&pngs[1]).iter().any(|&p| p != plain));
        assert!(read(&pngs[2]).iter().all(|&p| p == (0, 255)));
        // kept with the model, saved while painting metalness
        s.set_model_channel(1);
        s.save(dir.join("a").to_string_lossy().into_owned()).unwrap();
        assert_eq!(s.model_channel(), 1);
        assert_eq!(painted(&s), rough);
        assert!(dir.join("a").join("sets").join("0").join("c1").exists());
        let again = CanvasSession::open(dir.join("a").to_string_lossy().into_owned()).unwrap();
        assert!(shown(&again));
        assert_eq!(again.model_channel(), 0);
        assert_eq!(painted(&again), colour);
        again.set_model_channel(1);
        assert_eq!(painted(&again), rough);
        frame(&again, 200);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The current channel's texels as painted: each one's grey (unpremultiplied) and alpha.
    fn channel_texels(s: &CanvasSession) -> Vec<(u8, u8)> {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        canvas.render(gpu, &mut st.doc, None);
        let px = canvas.read_composite(gpu).unwrap();
        px.chunks(4)
            .map(|p| (if p[3] == 0 { 0 } else { (u16::from(p[0]) * 255 / u16::from(p[3])) as u8 }, p[3]))
            .collect()
    }

    /// The grey most of the current channel's painted texels have (the middle of a dab).
    fn covered_grey(s: &CanvasSession) -> Option<u8> {
        let fresh = fresh(s)[0];
        let mut counts = [0usize; 256];
        for (v, a) in channel_texels(s) {
            if a == 255 && v != fresh {
                counts[usize::from(v)] += 1;
            }
        }
        let (grey, &n) = counts.iter().enumerate().max_by_key(|&(_, n)| *n)?;
        (n > 0).then_some(grey as u8)
    }

    /// Sets the paint brush's material controls as the studio does.
    fn materials(s: &CanvasSession, roughness: f32, metallic: f32) {
        s.studio_begin();
        s.set_studio_setting("roughness_amount".into(), roughness);
        s.set_studio_setting("metallic_amount".into(), metallic);
        s.studio_end(true);
    }

    #[test]
    fn native_refused_color_checkpoint_retries_unchanged_and_disjoint_accumulated_paint() {
        let require_software = std::env::var_os("PROCRAFT_REQUIRE_SOFTWARE_VULKAN").is_some();
        let Ok(gpu) = Gpu::headless() else {
            assert!(!require_software, "CI software Vulkan device is unavailable");
            return eprintln!("SKIPPED NATIVE MODEL COLOR PROJECTION PROOF");
        };
        if require_software {
            let info = gpu.adapter.get_info();
            assert_eq!(info.backend, wgpu::Backend::Vulkan);
            assert_eq!(info.device_type, wgpu::DeviceType::Cpu);
        }
        let setup = |whole: bool, former: bool| {
            let s =
                CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Two".into(), 128).unwrap();
            {
                let mut st = s.shared.lock();
                st.window_size = (200, 200);
                st.gpu = Some(gpu.clone());
                st.ensure_canvas();
            }
            s.set_model_channel(1);
            s.set_model_channel(2);
            s.set_model_channel(0);
            frame(&s, 200);
            assert_eq!(s.submesh_at(55.0, 82.0), Some(0));
            assert_eq!(s.submesh_at(136.0, 116.0), Some(1));
            {
                let mut st = s.shared.lock();
                st.color = [0.15, 0.25, 0.9];
                st.strokes = 20;
                let (set, index) = st.brush_ref(st.tool);
                let b = &mut st.library[set].brushes[index];
                b.set_setting("roughness_amount", 0.2);
                b.set_setting("metallic_amount", 0.8);
                let sc = st.scene.as_mut().unwrap();
                sc.former_unproved_color_carry = former;
                sc.former_unproved_material_preview = former;
                sc.view.as_mut().unwrap().carry_whole_each_time(whole);
            }
            s
        };
        let paint = |s: &CanvasSession| {
            let st = s.shared.lock();
            let sc = st.scene.as_ref().unwrap();
            let mut pixels =
                [st.canvas.as_ref().unwrap().read_layer(&gpu, st.doc.current()).unwrap(), Vec::new(), Vec::new()];
            for (k, set) in sc.channels[sc.current].iter().enumerate() {
                let set = set.as_ref().unwrap();
                pixels[k + 1] = set.canvas.as_ref().unwrap().read_layer(&gpu, set.doc.current()).unwrap();
            }
            pixels
        };
        let steps = |s: &CanvasSession| {
            let st = s.shared.lock();
            let sc = st.scene.as_ref().unwrap();
            let pair = &sc.channels[sc.current];
            [
                st.canvas.as_ref().unwrap().steps_made(),
                pair[0].as_ref().unwrap().canvas.as_ref().unwrap().steps_made(),
                pair[1].as_ref().unwrap().canvas.as_ref().unwrap().steps_made(),
            ]
        };
        // Tile bounds are conservative. Check the actual projected alpha in
        // each mesh's half of TWO_MESHES as well as comparing every raw byte.
        fn covered_halves<T: Copy + Into<f32>>(pixels: &[T]) -> [bool; 2] {
            assert_eq!(pixels.len(), 128 * 128 * 4);
            let mut hit = [false; 2];
            for (i, p) in pixels.as_chunks::<4>().0.iter().enumerate() {
                let alpha = p[3].into();
                assert!(alpha.is_finite());
                if alpha > 0.0 {
                    hit[(i % 128) / 64] = true;
                }
            }
            hit
        }
        let projection = |s: &CanvasSession| {
            let st = s.shared.lock();
            let c = st.canvas.as_ref().unwrap();
            if c.stroke_format() == wgpu::TextureFormat::Rgba8Unorm {
                let (w, h) = c.size();
                let pixels = menrva_gpu::read_texture(&gpu, c.stroke_view().texture(), w, h).unwrap();
                let hit = covered_halves(&pixels);
                (pixels, hit)
            } else {
                let pixels = c.stroke_floats(&gpu).unwrap();
                let hit = covered_halves(&pixels[0]);
                (pixels.into_iter().flatten().flat_map(|v| v.to_bits().to_le_bytes()).collect(), hit)
            }
        };
        let settle_preview = |s: &CanvasSession, former: bool, advance: Option<(u64, u64)>| {
            if !former {
                super::settle_model_preview_for_test(s, &gpu, advance);
                return;
            }
            // Always exercise the former eager retry before checking its
            // receipt. Require the same screen progress as the proved path.
            let mut owner = None;
            for _ in 0..12 {
                gpu.wait().unwrap();
                let mut guard = s.shared.lock();
                assert!(!s.shared.input_waiting());
                let st = &mut *guard;
                st.carry_stroke();
                let sc = st.scene.as_mut().unwrap();
                assert!(sc.stroking && !sc.ending);
                assert!(sc.former_unproved_color_carry && sc.former_unproved_material_preview);
                let canvas = st.canvas.as_deref().unwrap();
                let screen = &sc.screen.as_ref().unwrap().1;
                assert!(canvas.has_stroke() && screen.has_stroke());
                let source = (st.strokes, canvas.id(), screen.id(), sc.current, sc.channel, st.doc.current());
                assert_eq!(*owner.get_or_insert(source), source, "former retry must keep its stroke owner");
                let advanced = advance.is_none_or(|(id, before)| {
                    assert_eq!(screen.id(), id);
                    screen.composites() > before
                });
                if advanced
                    && !screen.stroke_stamps_queued()
                    && !screen.wants_frame()
                    && !screen.lays_over_frames()
                    && screen.waiting_to_composite().is_empty()
                    && sc.carried_at == Some(screen.composites())
                    && sc.pending_color.is_none()
                    && sc.material_preview.is_none()
                    && !sc.color_recovering
                    && sc.view.as_mut().unwrap().carried_matches_landing(sc.current, st.window_size)
                {
                    return;
                }
            }
            panic!("native Color retry did not produce its current receipt");
        };
        let run = |whole: bool, former: bool, refuse_first: bool, second: bool| {
            let s = setup(whole, former);
            let initial = paint(&s);
            let before = steps(&s);
            let at = {
                let mut st = s.shared.lock();
                st.scene_stroke_begin(PointerKind::Stylus, &[sample(55.0, 82.0, 0.0)]);
                st.scene_stroke_add(&[sample(64.0, 82.0, 50.0)], false);
                st.scene.as_mut().unwrap().refuse_color_projection = refuse_first;
                st.carry_stroke();
                st.scene.as_mut().unwrap().refuse_color_projection = false;
                st.scene.as_ref().unwrap().screen.as_ref().unwrap().1.composites()
            };
            if refuse_first {
                assert_eq!(paint(&s), initial);
                assert_eq!(steps(&s), before);
            }
            // No new dab at all. The former checkpoint treats this
            // unchanged screen as empty fresh work; the corrected one
            // must recover from the entire already rendered screen.
            {
                let st = s.shared.lock();
                let screen = &st.scene.as_ref().unwrap().screen.as_ref().unwrap().1;
                assert_eq!(screen.composited_since(at), Some(Vec::new()));
                assert!(screen.waiting_to_composite().is_empty());
            }
            settle_preview(&s, former, None);
            {
                let st = s.shared.lock();
                let sc = st.scene.as_ref().unwrap();
                assert_eq!(sc.screen.as_ref().unwrap().1.composites(), at);
                assert_eq!(sc.carried_at, Some(at));
            }
            let (first, hit) = projection(&s);
            assert!(!hit[1], "the first dab must spare the right mesh");
            if !former {
                assert!(hit[0], "the unchanged screen must project onto the left mesh");
            }
            let first_right = s
                .shared
                .lock()
                .scene
                .as_ref()
                .unwrap()
                .view
                .as_ref()
                .unwrap()
                .carried_parts()
                .iter()
                .map(|r| r.x1)
                .max()
                .unwrap_or(0);
            if second {
                let advance = {
                    let mut st = s.shared.lock();
                    // Streamline holds the newest sample and the curve needs
                    // a point ahead. Let the x=136 segment emit before lift.
                    st.scene_stroke_add(
                        &[sample(136.0, 116.0, 100.0), sample(150.0, 116.0, 150.0), sample(151.0, 116.0, 200.0)],
                        false,
                    );
                    let screen = &st.scene.as_ref().unwrap().screen.as_ref().unwrap().1;
                    assert!(screen.stroke_stamps_queued());
                    let before = (screen.id(), screen.composites());
                    st.carry_stroke();
                    before
                };
                settle_preview(&s, former, Some(advance));
                let st = s.shared.lock();
                assert!(
                    st.scene
                        .as_ref()
                        .unwrap()
                        .view
                        .as_ref()
                        .unwrap()
                        .carried_parts()
                        .iter()
                        .any(|r| r.x1 > first_right),
                    "the second screen dab adds actual disjoint UV reach (whole={whole}, former={former}, first_right={first_right}, bounds={:?})",
                    st.scene.as_ref().unwrap().bounds
                );
            }
            let (accumulated, hit) = projection(&s);
            assert_eq!(hit[1], second, "right mesh coverage (whole={whole}, former={former})");
            if !former {
                assert!(hit[0], "the accumulated projection keeps the left mesh");
            }
            {
                let mut st = s.shared.lock();
                st.scene_stroke_add(&[], true);
                assert!(!st.scene.as_ref().unwrap().stroking && st.stroke.is_none());
            }
            let after = paint(&s);
            if !former {
                for k in 0..3 {
                    assert_ne!(after[k], initial[k], "actual channel {k} changed");
                    assert_eq!(steps(&s)[k], before[k] + 1);
                }
                assert_model_history_move(&s, true, true);
                assert_eq!(paint(&s), initial);
                assert_model_history_move(&s, false, true);
                assert_eq!(paint(&s), after);
            }
            (initial, first, accumulated, after)
        };
        for second in [false, true] {
            let clean = run(true, false, false, second);
            let old = run(false, true, true, second);
            assert_eq!(old.0, clean.0);
            assert_ne!(old.1, clean.1, "actual old unchanged-screen retry lost the first Color projection");
            let current = run(false, false, true, second);
            assert_eq!(
                current, clean,
                "recovered projection, accumulated Color and all raw linked maps equal whole carry"
            );
        }

        // A sustained refusal at the actual lift cannot leave a partial
        // linked step, or an open unproved stroke for unrelated commands.
        let final_refusal = setup(false, false);
        let initial = paint(&final_refusal);
        let before = steps(&final_refusal);
        {
            let mut st = final_refusal.shared.lock();
            st.scene_stroke_begin(PointerKind::Stylus, &[sample(55.0, 82.0, 0.0)]);
            st.scene.as_mut().unwrap().refuse_color_projection = true;
            st.scene_stroke_add(&[sample(70.0, 82.0, 50.0)], true);
            st.scene.as_mut().unwrap().refuse_color_projection = false;
            assert!(!st.scene.as_ref().unwrap().stroking && st.stroke.is_none());
            assert!(!st.canvas.as_ref().unwrap().has_stroke());
        }
        assert_eq!(paint(&final_refusal), initial);
        assert_eq!(steps(&final_refusal), before);
        assert!(final_refusal.take_failure().is_some());
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_cancelled_model_projection_cannot_clear_next_linked_stroke() {
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE CANCELLED SHARED MODEL STROKE");
        };
        // Every scenario uses the same native device and actual
        // three-channel Canvas/StrokeCarry path, not a simulated clear.
        let setup = |former: bool| {
            let s =
                CanvasSession::open_model(TWO_MESHES.into(), "two.obj".into(), Vec::new(), "Two".into(), 128).unwrap();
            {
                let mut st = s.shared.lock();
                st.window_size = (200, 200);
                st.gpu = Some(gpu.clone());
                st.ensure_canvas();
                st.scene.as_mut().unwrap().former_deferred_drawn_cancel = former;
            }
            s.set_model_channel(1);
            s.set_model_channel(2);
            s.set_model_channel(0);
            frame(&s, 200);
            s
        };
        let owners = |st: &crate::State| {
            let scene = st.scene.as_ref().unwrap();
            assert_eq!(scene.channel, 0);
            let pair = &scene.channels[scene.current];
            [
                (st.canvas.as_ref().unwrap().id(), st.doc.current()),
                (pair[0].as_ref().unwrap().canvas.as_ref().unwrap().id(), pair[0].as_ref().unwrap().doc.current()),
                (pair[1].as_ref().unwrap().canvas.as_ref().unwrap().id(), pair[1].as_ref().unwrap().doc.current()),
            ]
        };
        let pixels = |st: &crate::State| {
            let scene = st.scene.as_ref().unwrap();
            let gpu = st.gpu.as_ref().unwrap();
            let pair = &scene.channels[scene.current];
            let mut result =
                [st.canvas.as_ref().unwrap().read_layer(gpu, st.doc.current()).unwrap(), Vec::new(), Vec::new()];
            for (i, set) in pair.iter().enumerate() {
                let set = set.as_ref().unwrap();
                result[i + 1] = set.canvas.as_ref().unwrap().read_layer(gpu, set.doc.current()).unwrap();
            }
            result
        };
        let histories = |st: &crate::State| {
            let scene = st.scene.as_ref().unwrap();
            let pair = &scene.channels[scene.current];
            let c = [
                st.canvas.as_ref().unwrap().as_ref(),
                pair[0].as_ref().unwrap().canvas.as_ref().unwrap().as_ref(),
                pair[1].as_ref().unwrap().canvas.as_ref().unwrap().as_ref(),
            ];
            c.map(|c| (c.steps_made(), c.undo_step(), c.redo_step(), c.strokes_ended()))
        };
        let brush = |st: &mut crate::State, color: [f32; 3], rough: f32, metal: f32| {
            st.color = color;
            let (set, index) = st.brush_ref(st.tool);
            let b = &mut st.library[set].brushes[index];
            b.set_setting("roughness_amount", rough);
            b.set_setting("metallic_amount", metal);
        };
        let has_projection = |c: &menrva_gpu::Canvas| {
            if c.stroke_format() == wgpu::TextureFormat::Rgba8Unorm {
                let (w, h) = c.size();
                menrva_gpu::read_texture(&gpu, c.stroke_view().texture(), w, h)
                    .unwrap()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[3] > 0)
            } else {
                c.stroke_floats(&gpu).unwrap().iter().any(|v| v.as_chunks::<4>().0.iter().any(|p| p[3] > 0.0))
            }
        };
        let run = |cancel_first: bool, former: bool, intervening_frame: bool| {
            let s = setup(former);
            let (initial, before, owner) = {
                let st = s.shared.lock();
                (pixels(&st), histories(&st), owners(&st))
            };
            if cancel_first {
                {
                    let mut st = s.shared.lock();
                    brush(&mut st, [0.9, 0.1, 0.1], 0.2, 0.8);
                    st.scene_stroke_begin(PointerKind::Stylus, &[sample(55.0, 82.0, 0.0)]);
                    st.scene_stroke_add(&[sample(70.0, 82.0, 50.0)], false);
                    // Actual nonempty A hits the externally shared Color
                    // and material stroke textures before it is canceled.
                    st.carry_stroke();
                    gpu.wait().unwrap();
                    for _ in 0..12 {
                        let scene = st.scene.as_ref().unwrap();
                        if scene.pending_color.is_none() && scene.material_preview.is_none() {
                            break;
                        }
                        gpu.wait().unwrap();
                        st.carry_stroke();
                    }
                    let scene = st.scene.as_ref().unwrap();
                    assert!(
                        scene.pending_color.is_none() && scene.material_preview.is_none() && scene.carried_at.is_some()
                    );
                    assert!(scene.stroking && scene.material_paint.is_some());
                    assert!(has_projection(st.canvas.as_ref().unwrap()));
                    let pair = &scene.channels[scene.current];
                    for set in pair.iter().flatten() {
                        assert!(set.canvas.as_ref().unwrap().has_stroke());
                        assert!(has_projection(set.canvas.as_ref().unwrap()));
                    }
                    assert_eq!(histories(&st), before);
                    st.scene_stroke_cancel();
                    assert_eq!(histories(&st), before);
                    assert_eq!(pixels(&st), initial, "A never reaches the raw artwork layers");
                    assert_eq!(owners(&st), owner);
                    // These are the production owners; only the exact
                    // test-only former route can retain a deferred clear.
                    if !former {
                        assert!(!has_projection(st.canvas.as_ref().unwrap()));
                        let scene = st.scene.as_ref().unwrap();
                        for set in scene.channels[scene.current].iter().flatten() {
                            assert!(!has_projection(set.canvas.as_ref().unwrap()));
                        }
                    }
                }
                if intervening_frame {
                    frame(&s, 200);
                }
            }
            {
                let mut st = s.shared.lock();
                // Fix B's existing brush seed identically across the
                // clean and canceled-A scenarios; no A metadata is reused.
                st.strokes = 100;
                brush(&mut st, [0.1, 0.2, 0.9], 0.73, 0.37);
                // Neither this direct begin nor the lift runs a separate
                // scene frame: lift itself carries and commits B.
                st.scene_stroke_begin(PointerKind::Stylus, &[sample(136.0, 116.0, 1000.0)]);
                st.scene_stroke_add(&[sample(150.0, 116.0, 1080.0)], true);
                assert!(!st.scene.as_ref().unwrap().stroking && st.stroke.is_none());
            }
            let (after, ended) = {
                let st = s.shared.lock();
                assert_eq!(owners(&st), owner);
                (pixels(&st), histories(&st))
            };
            if !former {
                for (i, p) in after.iter().enumerate() {
                    assert_ne!(p, &initial[i], "B changes real channel {i}");
                    assert_eq!(ended[i].0, before[i].0 + 1);
                    assert_eq!(ended[i].3, before[i].3 + 1);
                }
                {
                    let st = s.shared.lock();
                    let scene = st.scene.as_ref().unwrap();
                    let joints = &scene.joint_steps[&scene.current];
                    assert_eq!(joints.len(), 1);
                    assert!(joints[0].steps.iter().all(Option::is_some));
                }
                assert_model_history_move(&s, true, true);
                assert_eq!(pixels(&s.shared.lock()), initial, "one linked undo removes only B");
                assert_model_history_move(&s, false, true);
                assert_eq!(pixels(&s.shared.lock()), after, "one linked redo restores exact B bytes");
            }
            (initial, after)
        };
        let (initial, clean) = run(false, false, false);
        let (same, old) = run(true, true, false);
        assert_eq!(same, initial);
        assert_ne!(old, clean, "actual former deferred clear erases B after external projection");
        let (same, immediate) = run(true, false, false);
        assert_eq!(same, initial);
        assert_eq!(immediate, clean, "cancel A and immediately lift B: exact all three channels");
        let (same, with_frame) = run(true, false, true);
        assert_eq!(same, initial);
        assert_eq!(with_frame, clean, "an intervening frame cannot change B");
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_linked_material_source_refusal_preserves_both_proved_owners_and_exact_retry() {
        use menrva_engine::brush::{MaterialSource, Source};
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE LINKED MATERIAL SOURCE CUSTODY");
        };
        let setup = || {
            let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
            {
                let mut st = s.shared.lock();
                st.window_size = (200, 200);
                st.gpu = Some(gpu.clone());
                st.ensure_canvas();
            }
            s.set_model_channel(1);
            s.set_model_channel(2);
            s.set_model_channel(0);
            frame(&s, 200);
            {
                let mut st = s.shared.lock();
                st.strokes = 100;
                st.color = [0.15, 0.25, 0.9];
                let (set, index) = st.brush_ref(st.tool);
                let b = &mut st.library[set].brushes[index];
                b.set_setting("roughness_amount", 0.2);
                b.set_setting("metallic_amount", 0.8);
            }
            s
        };
        let install = |s: &CanvasSession, changed: bool| {
            let n = menrva_engine::textures::TEXTURE_SIZE;
            let material = |k| {
                let a: Vec<u8> = (0..n * n)
                    .map(|i| {
                        let p = if k == 0 { i % n } else { i / n };
                        if p < n / 2 { 0 } else { 255 }
                    })
                    .collect();
                let old = Source::new(a.clone()).unwrap();
                let new = if changed {
                    let mut b = Source::new(a.iter().map(|v| 255 - *v).collect()).unwrap();
                    // Deliberate test-only hash/stand-in key collision;
                    // the actual immutable pixel owner is different.
                    b.id = old.id;
                    b
                } else {
                    old
                };
                MaterialSource { image: None, source: Some(new) }
            };
            let mut st = s.shared.lock();
            let (set, index) = st.brush_ref(st.tool);
            let b = &mut st.library[set].brushes[index];
            b.roughness = material(0);
            b.metallic = material(1);
        };
        let cache = |s: &CanvasSession| {
            let st = s.shared.lock();
            let sc = st.scene.as_ref().unwrap();
            (
                sc.material_source_serial,
                sc.material_sources.each_ref().map(|s| s.as_ref().map(|s| (s.receipt, s.view.clone()))),
            )
        };
        let capture = |s: &CanvasSession| {
            let st = s.shared.lock();
            let sc = st.scene.as_ref().unwrap();
            let pair = &sc.channels[sc.current];
            let c = [
                st.canvas.as_ref().unwrap().as_ref(),
                pair[0].as_ref().unwrap().canvas.as_ref().unwrap().as_ref(),
                pair[1].as_ref().unwrap().canvas.as_ref().unwrap().as_ref(),
            ];
            let layers =
                [st.doc.current(), pair[0].as_ref().unwrap().doc.current(), pair[1].as_ref().unwrap().doc.current()];
            let raw = std::array::from_fn::<_, 3, _>(|k| c[k].read_layer(&gpu, layers[k]).unwrap());
            let histories = c.map(|c| (c.id(), c.steps_made(), c.undo_step(), c.redo_step(), c.strokes_ended()));
            (raw, histories, st.strokes, st.info.strokes)
        };
        let begin = |s: &CanvasSession, refuse: Option<usize>| {
            let mut st = s.shared.lock();
            st.scene.as_mut().unwrap().refuse_material_source = refuse;
            st.scene_stroke_begin(PointerKind::Stylus, &[sample(65.0, 80.0, 1000.0)]);
            st.scene.as_mut().unwrap().refuse_material_source = None;
        };
        let cancel = |s: &CanvasSession| {
            let mut st = s.shared.lock();
            st.scene_stroke_cancel();
            st.strokes = 100;
        };
        let warm = |s: &CanvasSession| {
            install(s, false);
            begin(s, None);
            let a = cache(s);
            assert!(a.1.iter().all(Option::is_some));
            cancel(s);
            // Same immutable owners are a warm hit, not another upload.
            begin(s, None);
            assert_eq!(cache(s), a);
            cancel(s);
            a
        };
        let finish = |s: &CanvasSession| {
            let mut st = s.shared.lock();
            st.scene_stroke_add(&[sample(95.0, 100.0, 1050.0), sample(140.0, 120.0, 1100.0)], true);
        };
        let clean = setup();
        let a = warm(&clean);
        install(&clean, true);
        begin(&clean, None);
        let b = cache(&clean);
        assert_eq!(b.0, a.0 + 2);
        for k in 0..2 {
            let a = a.1[k].as_ref().unwrap();
            let b = b.1[k].as_ref().unwrap();
            assert_eq!(a.0.key, b.0.key);
            assert_ne!(a.0.serial, b.0.serial);
            assert_ne!(a.1, b.1);
        }
        finish(&clean);
        let expected = capture(&clean).0;

        let old = setup();
        warm(&old);
        begin(&old, None);
        finish(&old);
        let old_pixels = capture(&old).0;
        assert_eq!(old_pixels[0], expected[0]);
        assert_ne!(old_pixels[1], expected[1]);
        assert_ne!(old_pixels[2], expected[2]);

        for role in 0..2 {
            let s = setup();
            let a = warm(&s);
            install(&s, true);
            let before = capture(&s);
            begin(&s, Some(role));
            {
                let st = s.shared.lock();
                let sc = st.scene.as_ref().unwrap();
                assert!(!sc.stroking && sc.material_paint.is_none() && st.stroke.is_none());
                assert!(!st.canvas.as_ref().unwrap().has_stroke());
                for set in sc.channels[sc.current].iter().flatten() {
                    assert!(!set.canvas.as_ref().unwrap().has_stroke());
                }
            }
            assert_eq!(cache(&s), a, "failed second source must not publish an earlier candidate either");
            finish(&s);
            assert_eq!(capture(&s), before, "failed source role {role} accepts zero paint or history");
            assert!(s.take_failure().is_some());
            begin(&s, None);
            finish(&s);
            assert_eq!(capture(&s).0, expected);
            assert_model_history_move(&s, true, true);
            assert_eq!(capture(&s).0, before.0);
            assert_model_history_move(&s, false, true);
            assert_eq!(capture(&s).0, expected);
        }

        let absent = setup();
        let a = warm(&absent);
        let before = capture(&absent);
        {
            let mut st = absent.shared.lock();
            let (set, index) = st.brush_ref(st.tool);
            st.library[set].brushes[index].metallic = MaterialSource { source: None, image: Some(u32::MAX) };
        }
        begin(&absent, None);
        assert_eq!(cache(&absent), a);
        assert_eq!(capture(&absent), before);
        assert!(absent.take_failure().is_some());

        // A changed retained cache receipt while an exact stroke is
        // open cannot be treated as not having an explicit source.
        let stale = setup();
        warm(&stale);
        install(&stale, true);
        let before = capture(&stale);
        begin(&stale, None);
        {
            let mut st = stale.shared.lock();
            let sc = st.scene.as_mut().unwrap();
            assert!(sc.stroking);
            sc.material_sources.swap(0, 1);
        }
        finish(&stale);
        assert_eq!(capture(&stale).0, before.0);
        assert_eq!(capture(&stale).1, before.1);
        assert!(stale.take_failure().is_some());
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_linked_material_begin_requires_every_requested_role_before_opening_color() {
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE LINKED MATERIAL BEGIN ADMISSION");
        };
        let setup = |roughness: f32, metallic: f32| {
            let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
            {
                let mut st = s.shared.lock();
                st.window_size = (200, 200);
                st.gpu = Some(gpu.clone());
                st.ensure_canvas();
            }
            frame(&s, 200);
            {
                let mut st = s.shared.lock();
                st.strokes = 100;
                st.color = [0.15, 0.25, 0.9];
                assert_eq!(st.doc.current(), super::base_layer());
                let (set, index) = st.brush_ref(st.tool);
                let b = &mut st.library[set].brushes[index];
                b.set_setting("roughness_amount", roughness);
                b.set_setting("metallic_amount", metallic);
                b.roughness = Default::default();
                b.metallic = Default::default();
            }
            s
        };
        let capture = |s: &CanvasSession| {
            let st = s.shared.lock();
            let sc = st.scene.as_ref().unwrap();
            let mut pixels =
                [Some(st.canvas.as_ref().unwrap().read_layer(&gpu, st.doc.current()).unwrap()), None, None];
            let state =
                |c: &menrva_gpu::Canvas| (c.id(), c.steps_made(), c.undo_step(), c.redo_step(), c.strokes_ended());
            let mut histories = [Some(state(st.canvas.as_ref().unwrap())), None, None];
            if let Some(pair) = sc.channels.get(sc.current) {
                for (k, set) in pair.iter().enumerate() {
                    if let Some(set) = set {
                        let c = set.canvas.as_ref().unwrap();
                        pixels[k + 1] = Some(c.read_layer(&gpu, set.doc.current()).unwrap());
                        histories[k + 1] = Some(state(c));
                    }
                }
            }
            (pixels, histories, st.strokes, st.info.strokes)
        };
        let begin = |s: &CanvasSession, refuse: Option<usize>| {
            let mut st = s.shared.lock();
            st.scene.as_mut().unwrap().refuse_material_begin = refuse;
            st.scene_stroke_begin(PointerKind::Stylus, &[sample(90.0, 100.0, 0.0)]);
            st.scene.as_mut().unwrap().refuse_material_begin = None;
        };
        let finish = |s: &CanvasSession| {
            let mut st = s.shared.lock();
            st.scene_stroke_add(&[sample(110.0, 100.0, 50.0)], true);
        };
        let clean = setup(0.2, 0.8);
        let initial = capture(&clean);
        assert!(initial.0[1..].iter().all(Option::is_none));
        begin(&clean, None);
        {
            let st = clean.shared.lock();
            let sc = st.scene.as_ref().unwrap();
            let paint = sc.material_paint.unwrap();
            assert!(sc.stroking);
            assert!(paint.iter().all(|p| p.owner.is_some()));
            for (p, set) in paint.iter().zip(&sc.channels[sc.current]) {
                let c = set.as_ref().unwrap().canvas.as_ref().unwrap();
                assert_eq!(p.owner, Some(c.id()));
                assert!(c.has_stroke());
            }
        }
        finish(&clean);
        let expected = capture(&clean);
        assert!(expected.0.iter().all(Option::is_some));
        for k in 0..2 {
            let s = setup(0.2, 0.8);
            let before = capture(&s);
            // The test toggles the actual GPU Canvas constructor's
            // refused allocation, for precisely this new requested role.
            begin(&s, Some(k));
            {
                let st = s.shared.lock();
                let sc = st.scene.as_ref().unwrap();
                assert!(st.stroke.is_none() && !sc.stroking && sc.material_paint.is_none());
                assert!(!st.canvas.as_ref().unwrap().has_stroke());
                assert!(sc.screen.as_ref().is_none_or(|(_, c)| !c.has_stroke()));
                assert!(sc.channels.get(sc.current).is_none_or(|p| p.iter().all(Option::is_none)));
                assert!(sc.strokes[1].is_none(), "no retained candidate shared resource");
            }
            finish(&s);
            assert_eq!(capture(&s), before, "failed role {k} admits no stroke, new map, raw write or history");
            assert!(s.take_failure().is_some());
            begin(&s, None);
            finish(&s);
            let after = capture(&s);
            assert_eq!(after.0, expected.0, "fresh retry after allocation refusal {k}");
            assert_eq!(after.2, before.2.wrapping_add(1));
            assert_eq!(after.3, before.3.saturating_add(1));
            {
                let st = s.shared.lock();
                let sc = st.scene.as_ref().unwrap();
                let joints = &sc.joint_steps[&sc.current];
                assert_eq!(joints.len(), 1);
                assert!(joints[0].steps.iter().all(Option::is_some));
            }
            assert_model_history_move(&s, true, true);
            let undone = capture(&s).0;
            assert_eq!(undone[0], before.0[0]);
            assert_eq!(undone[1], Some(vec![255; 64 * 64 * 4]));
            assert_eq!(undone[2], Some([0, 0, 0, 255].repeat(64 * 64)));
            assert_model_history_move(&s, false, true);
            assert_eq!(capture(&s).0, expected.0);
        }

        // A required role's actual initial default fill can also be
        // refused after allocation. Even the already proved first
        // local candidate must not be published when the second fails.
        for role in 0..2 {
            let s = setup(0.2, 0.8);
            let before = capture(&s);
            s.shared.lock().scene.as_mut().unwrap().refuse_material_fill = Some(role);
            begin(&s, None);
            {
                let mut st = s.shared.lock();
                let sc = st.scene.as_mut().unwrap();
                sc.refuse_material_fill = None;
                assert!(!sc.stroking && sc.material_paint.is_none());
                assert!(sc.channels[sc.current].iter().all(Option::is_none));
                assert!(sc.strokes[1].is_none());
                assert!(st.stroke.is_none() && !st.canvas.as_ref().unwrap().has_stroke());
            }
            finish(&s);
            assert_eq!(capture(&s), before, "refused actual default fill of role {role} admits no paint or history");
            assert!(s.take_failure().is_some());
            begin(&s, None);
            finish(&s);
            assert_eq!(capture(&s).0, expected.0);
            assert_model_history_move(&s, true, true);
            let undone = capture(&s).0;
            assert_eq!(undone[0], before.0[0]);
            assert_eq!(undone[1], Some(vec![255; 64 * 64 * 4]));
            assert_eq!(undone[2], Some([0, 0, 0, 255].repeat(64 * 64)));
            assert_model_history_move(&s, false, true);
            assert_eq!(capture(&s).0, expected.0);
        }

        // The first role can also be an existing real owner, not a new
        // candidate. A refused second allocation leaves it exactly as
        // it was, including the canvas identity and its old history.
        let existing = setup(0.2, 0.8);
        existing.set_model_channel(1);
        existing.set_model_channel(0);
        let before = capture(&existing);
        assert!(before.0[1].is_some() && before.0[2].is_none());
        begin(&existing, Some(1));
        {
            let st = existing.shared.lock();
            let sc = st.scene.as_ref().unwrap();
            assert!(!sc.stroking && sc.material_paint.is_none());
            let rough = sc.channels[sc.current][0].as_ref().unwrap().canvas.as_ref().unwrap();
            assert!(!rough.has_stroke());
        }
        assert_eq!(capture(&existing), before);
        assert!(existing.take_failure().is_some());
        begin(&existing, None);
        finish(&existing);
        assert_eq!(capture(&existing).0, expected.0);

        // Both exact, never-made model defaults are a legitimate
        // omission, not a requested-role failure. No shared target or
        // material Canvas is needed for that Color-only stroke.
        let default = setup(1.0, 0.0);
        let before = capture(&default);
        begin(&default, Some(0));
        {
            let st = default.shared.lock();
            let sc = st.scene.as_ref().unwrap();
            assert!(sc.stroking && sc.material_paint.unwrap().iter().all(|p| p.owner.is_none()));
            assert!(sc.strokes[1].is_none());
        }
        finish(&default);
        let after = capture(&default);
        assert_ne!(after.0[0], before.0[0]);
        assert!(after.0[1..].iter().all(Option::is_none));
        assert!(default.take_failure().is_none());

        let one = setup(1.0, 0.8);
        begin(&one, Some(0));
        {
            let st = one.shared.lock();
            let sc = st.scene.as_ref().unwrap();
            let p = sc.material_paint.unwrap();
            assert!(sc.stroking && p[0].owner.is_none() && p[1].owner.is_some());
        }
        finish(&one);
        let after = capture(&one);
        assert!(after.0[1].is_none() && after.0[2].is_some());
        assert!(one.take_failure().is_none());
        {
            let st = one.shared.lock();
            let sc = st.scene.as_ref().unwrap();
            let j = &sc.joint_steps[&sc.current];
            assert_eq!(j.len(), 1);
            assert!(j[0].steps[0].is_some() && j[0].steps[1].is_none() && j[0].steps[2].is_some());
        }
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_material_preview_keeps_each_shared_role_owed_until_its_proof() {
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE PROJECTED MATERIAL PREVIEW PROOF");
        };
        let setup = |former: bool| {
            let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
            {
                let mut st = s.shared.lock();
                st.window_size = (200, 200);
                st.gpu = Some(gpu.clone());
                st.ensure_canvas();
            }
            s.set_model_channel(1);
            s.set_model_channel(2);
            s.set_model_channel(0);
            materials(&s, 0.2, 0.8);
            frame(&s, 200);
            {
                let mut st = s.shared.lock();
                st.strokes = 100;
                st.color = [0.15, 0.25, 0.9];
                st.scene.as_mut().unwrap().former_unproved_material_preview = former;
            }
            s
        };
        let capture = |s: &CanvasSession| {
            let st = s.shared.lock();
            let sc = st.scene.as_ref().unwrap();
            let pair = &sc.channels[sc.current];
            let c = [
                st.canvas.as_ref().unwrap().as_ref(),
                pair[0].as_ref().unwrap().canvas.as_ref().unwrap().as_ref(),
                pair[1].as_ref().unwrap().canvas.as_ref().unwrap().as_ref(),
            ];
            let layers =
                [st.doc.current(), pair[0].as_ref().unwrap().doc.current(), pair[1].as_ref().unwrap().doc.current()];
            let raw = std::array::from_fn::<_, 3, _>(|k| c[k].read_layer(&gpu, layers[k]).unwrap());
            let preview = [c[1].read_composite(&gpu).unwrap(), c[2].read_composite(&gpu).unwrap()];
            let history = c.map(|c| (c.id(), c.steps_made(), c.undo_step(), c.redo_step(), c.strokes_ended()));
            (raw, preview, history)
        };
        let settle = |s: &CanvasSession| {
            for _ in 0..12 {
                gpu.wait().unwrap();
                let mut st = s.shared.lock();
                st.carry_stroke();
                let sc = st.scene.as_ref().unwrap();
                if sc.carried_at.is_some() && sc.pending_color.is_none() && sc.material_preview.is_none() {
                    return;
                }
            }
            panic!("native role preview did not settle");
        };
        let begin = |s: &CanvasSession| {
            let mut st = s.shared.lock();
            st.scene_stroke_begin(PointerKind::Stylus, &[sample(65.0, 80.0, 0.0)]);
            st.scene_stroke_add(&[sample(75.0, 80.0, 35.0)], false);
            st.carry_stroke();
            drop(st);
            settle(s);
        };
        let extend = |s: &CanvasSession| {
            let mut st = s.shared.lock();
            st.scene_stroke_add(&[sample(132.0, 114.0, 100.0), sample(145.0, 122.0, 150.0)], false);
            st.carry_stroke();
        };
        let finish = |s: &CanvasSession| {
            let mut st = s.shared.lock();
            st.scene_stroke_add(&[], true);
            let sc = st.scene.as_ref().unwrap();
            assert!(!sc.stroking && sc.material_preview.is_none());
        };
        let clean = setup(false);
        let initial = capture(&clean);
        begin(&clean);
        let warm = capture(&clean);
        assert_eq!((warm.0.clone(), warm.2), (initial.0.clone(), initial.2));
        assert_ne!(warm.1[0], warm.1[1]);
        extend(&clean);
        settle(&clean);
        let expected = capture(&clean);
        assert_ne!(expected.1[0], warm.1[0]);
        assert_ne!(expected.1[1], warm.1[1]);
        assert_eq!((expected.0.clone(), expected.2), (initial.0.clone(), initial.2));
        finish(&clean);
        let finished = capture(&clean).0;

        for role in 0..2 {
            let old = setup(true);
            begin(&old);
            assert_eq!(capture(&old).1, warm.1);
            old.shared.lock().scene.as_mut().unwrap().refuse_preview_material = Some(role);
            extend(&old);
            settle(&old);
            assert_ne!(capture(&old).1[role], expected.1[role], "actual former reused role {role} preview is wrong");
            old.shared.lock().scene.as_mut().unwrap().refuse_preview_material = None;
            old.shared.lock().scene_stroke_cancel();

            let s = setup(false);
            let before = capture(&s);
            begin(&s);
            let prior = capture(&s);
            assert_eq!(prior.1, warm.1);
            s.shared.lock().scene.as_mut().unwrap().refuse_preview_material = Some(role);
            extend(&s);
            let mut refused = false;
            for _ in 0..12 {
                gpu.wait().unwrap();
                let mut st = s.shared.lock();
                st.carry_stroke();
                refused = st
                    .scene
                    .as_ref()
                    .unwrap()
                    .material_preview
                    .as_ref()
                    .is_some_and(|p| p.next == role && p.recovering && p.pending.is_none());
                if refused {
                    break;
                }
            }
            assert!(refused, "actual refused producer retains exactly its own role obligation");
            let failed = capture(&s);
            assert_eq!(failed.1[role], prior.1[role], "no speculative cross-role composite");
            assert_eq!((failed.0, failed.2), (before.0.clone(), before.2));
            // No new input or Color projection. Retry this same proven
            // Color checkpoint rather than treating it as empty fresh.
            let at = s.shared.lock().scene.as_ref().unwrap().carried_at;
            s.shared.lock().scene.as_mut().unwrap().refuse_preview_material = None;
            settle(&s);
            assert_eq!(s.shared.lock().scene.as_ref().unwrap().carried_at, at);
            let recovered = capture(&s);
            assert_eq!(recovered.1, expected.1);
            assert_eq!((recovered.0, recovered.2), (before.0.clone(), before.2));
            finish(&s);
            assert_eq!(capture(&s).0, finished);
            assert_model_history_move(&s, true, true);
            assert_eq!(capture(&s).0, before.0);
            assert_model_history_move(&s, false, true);
            assert_eq!(capture(&s).0, finished);
        }

        // The pending role has a real submitted producer, deliberately
        // not polled by this fixture. No preview can consume it until
        // proof, and pen lift/cancel may retire it without waiting.
        let held = setup(false);
        begin(&held);
        held.shared.lock().scene.as_mut().unwrap().defer_preview_material_poll = true;
        extend(&held);
        for _ in 0..12 {
            gpu.wait().unwrap();
            let mut st = held.shared.lock();
            st.carry_stroke();
            if st.scene.as_ref().unwrap().material_preview.as_ref().is_some_and(|p| p.pending.is_some()) {
                break;
            }
        }
        {
            let st = held.shared.lock();
            let p = st.scene.as_ref().unwrap().material_preview.as_ref().unwrap();
            assert_eq!(p.next, 0);
            assert!(p.pending.is_some());
        }
        assert_eq!(capture(&held).1, warm.1, "even a completed but unclaimed real producer is not a preview receipt");
        finish(&held);
        assert_eq!(capture(&held).0, finished, "final full role proofs supersede a held preview");

        // New actual screen stamps can queue behind an unclaimed role. The
        // first role's completion isn't a receipt for the next input batch.
        let queued = setup(false);
        let before = capture(&queued);
        {
            let mut st = queued.shared.lock();
            st.scene_stroke_begin(PointerKind::Stylus, &[sample(65.0, 80.0, 0.0)]);
            st.scene_stroke_add(&[sample(75.0, 80.0, 35.0)], false);
            st.scene.as_mut().unwrap().defer_preview_material_poll = true;
            st.carry_stroke();
        }
        for _ in 0..12 {
            gpu.wait().unwrap();
            let mut st = queued.shared.lock();
            st.carry_stroke();
            if st.scene.as_ref().unwrap().material_preview.as_ref().is_some_and(|p| p.pending.is_some()) {
                break;
            }
        }
        let advance = {
            let mut st = queued.shared.lock();
            assert!(st.scene.as_ref().unwrap().material_preview.as_ref().unwrap().pending.is_some());
            st.scene_stroke_add(&[sample(132.0, 114.0, 100.0), sample(145.0, 122.0, 150.0)], false);
            let sc = st.scene.as_ref().unwrap();
            let screen = &sc.screen.as_ref().unwrap().1;
            assert!(screen.stroke_stamps_queued());
            assert_eq!(sc.carried_at, Some(screen.composites()));
            (screen.id(), screen.composites())
        };
        queued.shared.lock().scene.as_mut().unwrap().defer_preview_material_poll = false;
        for _ in 0..12 {
            gpu.wait().unwrap();
            let mut guard = queued.shared.lock();
            let st = &mut *guard;
            let status = super::carry_material_preview(
                &gpu,
                st.scene.as_mut().unwrap(),
                st.canvas.as_deref().unwrap(),
                st.doc.current(),
                st.window_size,
                None,
            );
            match status {
                super::MaterialPreviewStatus::Done => break,
                super::MaterialPreviewStatus::Waiting(true) => {}
                _ => panic!("old role must complete at its original landing"),
            }
        }
        {
            let st = queued.shared.lock();
            let sc = st.scene.as_ref().unwrap();
            let screen = &sc.screen.as_ref().unwrap().1;
            assert_eq!((screen.id(), screen.composites()), advance);
            assert_eq!(sc.carried_at, Some(advance.1));
            assert!(sc.pending_color.is_none() && sc.material_preview.is_none());
            assert!(screen.stroke_stamps_queued(), "old complete receipt has not consumed the next input");
        }
        let first = capture(&queued);
        assert_eq!(first.1, warm.1);
        assert_eq!((first.0, first.2), (before.0.clone(), before.2));
        super::settle_model_preview_for_test(&queued, &gpu, Some(advance));
        let proved = capture(&queued);
        assert_eq!((proved.0, proved.2), (before.0, before.2));
        assert_eq!(proved.1, expected.1);
        finish(&queued);
        assert_eq!(capture(&queued).0, finished);

        // A different real camera landing cannot combine a pending
        // old Roughness producer with a new Metallic orientation.
        let turned = setup(false);
        begin(&turned);
        extend(&turned);
        settle(&turned);
        {
            let mut st = turned.shared.lock();
            assert!(st.scene_turn(23.0, 9.0));
            st.carry_stroke();
        }
        settle(&turned);
        let wanted_turn = capture(&turned).1;
        finish(&turned);
        let wanted_turn_final = capture(&turned).0;

        let superseded = setup(false);
        begin(&superseded);
        superseded.shared.lock().scene.as_mut().unwrap().defer_preview_material_poll = true;
        extend(&superseded);
        for _ in 0..12 {
            gpu.wait().unwrap();
            let mut st = superseded.shared.lock();
            st.carry_stroke();
            if st.scene.as_ref().unwrap().material_preview.as_ref().is_some_and(|p| p.pending.is_some()) {
                break;
            }
        }
        {
            let mut guard = superseded.shared.lock();
            let st = &mut *guard;
            assert!(st.scene.as_ref().unwrap().material_preview.as_ref().unwrap().pending.is_some());
            assert!(st.scene_turn(23.0, 9.0));
            let (layer, size) = (st.doc.current(), st.window_size);
            assert!(matches!(
                super::carry_material_preview(
                    &gpu,
                    st.scene.as_mut().unwrap(),
                    st.canvas.as_ref().unwrap(),
                    layer,
                    size,
                    None
                ),
                super::MaterialPreviewStatus::NewLanding
            ));
            let sc = st.scene.as_mut().unwrap();
            assert!(sc.material_preview.is_none() && sc.carried_at.is_none() && sc.color_recovering);
            sc.defer_preview_material_poll = false;
            st.carry_stroke();
        }
        settle(&superseded);
        assert_eq!(capture(&superseded).1, wanted_turn);
        finish(&superseded);
        assert_eq!(capture(&superseded).0, wanted_turn_final);

        let canceled = setup(false);
        let before = capture(&canceled);
        begin(&canceled);
        canceled.shared.lock().scene.as_mut().unwrap().defer_preview_material_poll = true;
        extend(&canceled);
        for _ in 0..12 {
            gpu.wait().unwrap();
            let mut st = canceled.shared.lock();
            st.carry_stroke();
            if st.scene.as_ref().unwrap().material_preview.as_ref().is_some_and(|p| p.pending.is_some()) {
                break;
            }
        }
        {
            let mut st = canceled.shared.lock();
            assert!(st.scene.as_ref().unwrap().material_preview.as_ref().unwrap().pending.is_some());
            st.scene_stroke_cancel();
            assert!(st.scene.as_ref().unwrap().material_preview.is_none());
        }
        let after = capture(&canceled);
        assert_eq!((after.0, after.2), (before.0, before.2));
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_refused_final_material_role_cannot_publish_any_linked_channel() {
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE FINAL PROJECTED MATERIAL PROOF");
        };
        let setup = |former: bool| {
            let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
            {
                let mut st = s.shared.lock();
                st.window_size = (200, 200);
                st.gpu = Some(gpu.clone());
                st.ensure_canvas();
            }
            s.set_model_channel(1);
            s.set_model_channel(2);
            s.set_model_channel(0);
            materials(&s, 0.2, 0.8);
            frame(&s, 200);
            {
                let mut st = s.shared.lock();
                st.color = [0.15, 0.25, 0.9];
                st.scene.as_mut().unwrap().former_unproved_material_final = former;
            }
            s
        };
        let pixels = |s: &CanvasSession| {
            let st = s.shared.lock();
            let sc = st.scene.as_ref().unwrap();
            let mut out =
                [st.canvas.as_ref().unwrap().read_layer(&gpu, st.doc.current()).unwrap(), Vec::new(), Vec::new()];
            for (k, set) in sc.channels[sc.current].iter().enumerate() {
                let set = set.as_ref().unwrap();
                out[k + 1] = set.canvas.as_ref().unwrap().read_layer(&gpu, set.doc.current()).unwrap();
            }
            out
        };
        let history = |s: &CanvasSession| {
            let st = s.shared.lock();
            let sc = st.scene.as_ref().unwrap();
            let pair = &sc.channels[sc.current];
            [
                st.canvas.as_ref().unwrap().as_ref(),
                pair[0].as_ref().unwrap().canvas.as_ref().unwrap().as_ref(),
                pair[1].as_ref().unwrap().canvas.as_ref().unwrap().as_ref(),
            ]
            .map(|c| (c.id(), c.steps_made(), c.undo_step(), c.redo_step(), c.strokes_ended()))
        };
        let begin = |s: &CanvasSession| {
            {
                let mut st = s.shared.lock();
                st.strokes = 100;
                st.scene_stroke_begin(PointerKind::Stylus, &[sample(90.0, 100.0, 0.0)]);
                st.scene_stroke_add(&[sample(103.0, 100.0, 35.0)], false);
                st.carry_stroke();
            }
            // Warm the exact former shared material target with actual
            // nonempty projection. The last role shown there is Metallic.
            for _ in 0..6 {
                gpu.wait().unwrap();
                let mut st = s.shared.lock();
                st.carry_stroke();
                let sc = st.scene.as_ref().unwrap();
                if sc.carried_at.is_some() && sc.pending_color.is_none() && sc.material_preview.is_none() {
                    let shared = sc.strokes[1].as_ref().unwrap();
                    for set in sc.channels[sc.current].iter().flatten() {
                        let c = set.canvas.as_ref().unwrap();
                        assert!(c.admits_final_drawn_target(set.doc.current(), shared));
                    }
                    let c = sc.channels[sc.current][1].as_ref().unwrap().canvas.as_ref().unwrap();
                    let has_coverage = if c.stroke_format() == wgpu::TextureFormat::Rgba8Unorm {
                        let (w, h) = c.size();
                        menrva_gpu::read_texture(&gpu, shared.texture(), w, h)
                            .unwrap()
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .any(|p| p[3] > 0)
                    } else {
                        c.stroke_floats(&gpu).unwrap().iter().any(|v| v.as_chunks::<4>().0.iter().any(|p| p[3] > 0.0))
                    };
                    assert!(has_coverage, "real shared preview is warm, not an empty synthetic target");
                    return;
                }
            }
            panic!("native Color preview did not settle");
        };
        let finish = |s: &CanvasSession, refuse: Option<usize>| {
            let mut st = s.shared.lock();
            st.scene.as_mut().unwrap().refuse_final_material = refuse;
            st.scene_stroke_add(&[sample(110.0, 100.0, 50.0)], true);
            let sc = st.scene.as_mut().unwrap();
            sc.refuse_final_material = None;
            assert!(!sc.stroking && sc.material_paint.is_none());
            assert!(st.stroke.is_none() && !st.canvas.as_ref().unwrap().has_stroke());
            let sc = st.scene.as_ref().unwrap();
            let shared = sc.strokes[1].as_ref().unwrap();
            for set in sc.channels[sc.current].iter().flatten() {
                let c = set.canvas.as_ref().unwrap();
                assert!(!c.has_stroke());
                assert_eq!(c.stroke_view().texture(), shared.texture(), "no retained temporary final target");
            }
        };
        let clean = setup(false);
        let initial = pixels(&clean);
        let before = history(&clean);
        begin(&clean);
        assert_eq!(pixels(&clean), initial);
        finish(&clean, None);
        let expected = pixels(&clean);
        for k in 0..3 {
            assert_ne!(expected[k], initial[k]);
            let after = history(&clean)[k];
            assert_eq!((after.0, after.1, after.4), (before[k].0, before[k].1 + 1, before[k].4 + 1));
        }
        clean.set_model_channel(1);
        assert_eq!(covered_grey(&clean), Some(51));
        clean.set_model_channel(2);
        assert_eq!(covered_grey(&clean), Some(204));
        clean.set_model_channel(0);
        let old_clean = setup(true);
        begin(&old_clean);
        finish(&old_clean, None);
        assert_eq!(pixels(&old_clean), expected, "both proved roles retain the former successful exact bytes");

        for role in 0..2 {
            let old = setup(true);
            let old_history = history(&old);
            begin(&old);
            finish(&old, Some(role));
            assert_ne!(pixels(&old), expected, "actual former refusal contaminates role {role}");
            assert_ne!(pixels(&old), initial, "old route partially published");
            assert!(history(&old).iter().zip(old_history).any(|(a, b)| a.1 > b.1));

            let s = setup(false);
            let before = history(&s);
            begin(&s);
            assert_eq!(pixels(&s), initial);
            finish(&s, Some(role));
            assert_eq!(pixels(&s), initial, "refusal of role {role} keeps no linked channel");
            assert_eq!(history(&s), before, "no partial history or ended stroke");
            assert!(s.take_failure().is_some());
            {
                let st = s.shared.lock();
                let sc = st.scene.as_ref().unwrap();
                assert!(sc.joint_steps.get(&sc.current).is_none_or(Vec::is_empty));
            }
            // Exact same stroke from its same seed after the failed
            // projection; never reuse the other role's existing bytes.
            begin(&s);
            finish(&s, None);
            assert_eq!(pixels(&s), expected, "retry after refusal of role {role}");
            let after = history(&s);
            for k in 0..3 {
                assert_eq!((after[k].0, after[k].1, after[k].4), (before[k].0, before[k].1 + 1, before[k].4 + 1));
            }
            {
                let st = s.shared.lock();
                let sc = st.scene.as_ref().unwrap();
                let joints = &sc.joint_steps[&sc.current];
                assert_eq!(joints.len(), 1);
                assert!(joints[0].steps.iter().all(Option::is_some));
            }
            assert_model_history_move(&s, true, true);
            assert_eq!(pixels(&s), initial);
            assert_model_history_move(&s, false, true);
            assert_eq!(pixels(&s), expected);
        }
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn a_stroke_on_the_colour_lays_down_the_brushs_roughness_and_metalness() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        materials(&s, 0.2, 0.8);
        frame(&s, 200);
        dab(&s);
        let colour = painted(&s);
        assert!(colour > 20, "{colour}");
        // each the brush's amount where the stroke covers, nothing elsewhere
        s.set_model_channel(1);
        assert_eq!(covered_grey(&s), Some(51));
        assert!(painted(&s).abs_diff(colour) * 10 < colour, "{} {colour}", painted(&s));
        s.set_model_channel(2);
        assert_eq!(covered_grey(&s), Some(204));
        // a stroke on a channel paints that channel alone, with the channel's own colour
        s.set_color(1.0, 1.0, 1.0);
        s.stroke_begin(PointerKind::Stylus, vec![sample(60.0, 60.0, 0.0)]);
        s.stroke_end(vec![sample(140.0, 60.0, 50.0)]);
        frame(&s, 200);
        let metal = painted(&s);
        assert!(metal > colour);
        s.set_model_channel(1);
        assert!(painted(&s).abs_diff(colour) * 10 < colour);
        s.set_model_channel(0);
        assert_eq!(painted(&s), colour);
    }

    #[test]
    fn the_brushs_material_source_shapes_what_it_lays_down() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        let size = crate::studio::source_size() as usize;
        s.studio_begin();
        // the metalness through a mid grey, the roughness through black
        assert!(s.set_studio_source(crate::studio::SourceKind::Metallic, vec![128; size * size]));
        assert!(s.set_studio_source(crate::studio::SourceKind::Roughness, vec![0; size * size]));
        s.set_studio_setting("metallic_amount".into(), 1.0);
        s.set_studio_setting("roughness_amount".into(), 1.0);
        s.studio_end(true);
        frame(&s, 200);
        dab(&s);
        s.set_model_channel(2);
        let grey = covered_grey(&s).unwrap();
        assert!(grey.abs_diff(128) <= 2, "{grey}");
        s.set_model_channel(1);
        assert_eq!(covered_grey(&s), Some(0));
    }

    #[test]
    fn native_refused_projected_grain_never_adopts_previous_pattern() {
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE PROJECTED GRAIN PROOF");
        };
        const SIDE: u32 = 64;
        let setup = || {
            let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), SIDE).unwrap();
            {
                let mut st = s.shared.lock();
                st.window_size = (200, 200);
                st.gpu = Some(gpu.clone());
                st.ensure_canvas();
            }
            s.set_model_channel(1);
            s.set_model_channel(2);
            s.set_model_channel(0);
            frame(&s, 200);
            s
        };
        let pattern = |vertical: bool| {
            let n = crate::studio::source_size() as usize;
            (0..n * n)
                .map(|i| {
                    let along = if vertical { i % n } else { i / n };
                    if (along / (n / 8)).is_multiple_of(2) { 0 } else { 255 }
                })
                .collect::<Vec<_>>()
        };
        let install = |s: &CanvasSession, vertical: bool| {
            s.studio_begin();
            let kind = crate::studio::SourceKind::Grain;
            let bytes = pattern(vertical);
            if s.studio_source_picture(kind) != bytes {
                assert!(s.set_studio_source(kind, bytes));
            }
            s.set_studio_setting("grain_behavior".into(), 1.0);
            s.set_studio_setting("grain_depth".into(), 1.0);
            s.set_studio_setting("grain_scale".into(), 0.5);
            s.set_studio_setting("roughness_amount".into(), 0.4);
            s.set_studio_setting("metallic_amount".into(), 0.6);
            s.studio_end(true);
            s.set_color(0.15, 0.25, 0.9);
        };
        let warm = |s: &CanvasSession| {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let zoom = super::View::fit((st.doc.width(), st.doc.height()), st.window_size).zoom();
            let (brush, style, _) = st.stroke_brush_scaled(st.tool, st.doc.current(), zoom);
            super::stroke_grain(&gpu, st.scene.as_mut().unwrap(), &brush, style.grain_scale).unwrap().unwrap()
        };
        let read_grain = |view: &wgpu::TextureView| {
            let row = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
            let texture = view.texture();
            assert_eq!(texture.format(), wgpu::TextureFormat::R8Unorm);
            assert_eq!((texture.width(), texture.height()), (SIDE, SIDE));
            let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("actual projected grain receipt"),
                size: u64::from(row * SIDE),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut e = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("actual projected grain pixels"),
            });
            e.copy_texture_to_buffer(
                texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row),
                        rows_per_image: Some(SIDE),
                    },
                },
                wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: 1 },
            );
            gpu.queue.submit([e.finish()]);
            let (tx, rx) = std::sync::mpsc::channel();
            buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            menrva_gpu::poll(&gpu.device, wgpu::PollType::wait_indefinitely()).unwrap();
            rx.try_recv().unwrap().unwrap();
            let mapped = buffer.slice(..).get_mapped_range().unwrap();
            let result =
                mapped.chunks_exact(row as usize).flat_map(|r| r[..SIDE as usize].iter().copied()).collect::<Vec<_>>();
            drop(mapped);
            buffer.unmap();
            result
        };
        let pixels = |s: &CanvasSession| {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let pair = &scene.channels[scene.current];
            let mut result =
                [st.canvas.as_ref().unwrap().read_layer(&gpu, st.doc.current()).unwrap(), Vec::new(), Vec::new()];
            for (k, set) in pair.iter().enumerate() {
                let set = set.as_ref().unwrap();
                result[k + 1] = set.canvas.as_ref().unwrap().read_layer(&gpu, set.doc.current()).unwrap();
            }
            result
        };
        let history = |s: &CanvasSession| {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let pair = &scene.channels[scene.current];
            let c = [
                st.canvas.as_ref().unwrap().as_ref(),
                pair[0].as_ref().unwrap().canvas.as_ref().unwrap().as_ref(),
                pair[1].as_ref().unwrap().canvas.as_ref().unwrap().as_ref(),
            ];
            (c.map(|c| (c.steps_made(), c.undo_step(), c.redo_step(), c.strokes_ended())), st.strokes, st.info.strokes)
        };
        let begin = |s: &CanvasSession| {
            let mut st = s.shared.lock();
            st.strokes = 100;
            st.scene_stroke_begin(PointerKind::Stylus, &[sample(60.0, 60.0, 1000.0)]);
        };
        let finish = |s: &CanvasSession| {
            let mut st = s.shared.lock();
            let at = |i: u32| 60.0 + 80.0 * i as f32 / 20.0;
            let path: Vec<_> = (1..20).map(|i| sample(at(i), at(i), 1000.0 + f64::from(i) * 8.0)).collect();
            st.scene_stroke_add(&path, false);
            st.scene_stroke_add(&[sample(140.0, 140.0, 1170.0)], true);
        };

        let clean = setup();
        install(&clean, false);
        let clean_grain = warm(&clean);
        let expected_b = read_grain(&clean_grain);
        assert!(expected_b.iter().any(|&p| p < 64) && expected_b.iter().any(|&p| p > 192));
        let initial = pixels(&clean);
        begin(&clean);
        finish(&clean);
        let expected = pixels(&clean);
        let changes = |before: &[u8], after: &[u8]| {
            before.as_chunks::<4>().0.iter().zip(after.as_chunks::<4>().0.iter()).filter(|(a, b)| a != b).count()
        };
        let counts = std::array::from_fn::<_, 3, _>(|k| changes(&initial[k], &expected[k]));
        assert!(
            counts[0] > 0 && counts[1] > counts[0] && counts[2] > counts[0],
            "fixed grain restricts actual Color, not its linked roughness/metalness coverage: {counts:?}"
        );

        let s = setup();
        install(&s, true);
        let retained = warm(&s);
        let a = read_grain(&retained);
        assert_ne!(a, expected_b, "actual vertical and horizontal projected grains differ");
        assert_eq!(pixels(&s), initial);
        install(&s, false);
        {
            let mut st = s.shared.lock();
            st.strokes = 100;
            st.scene.as_mut().unwrap().refuse_projected_grain = true;
        }
        let before = history(&s);
        begin(&s);
        {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            assert!(st.stroke.is_none() && !scene.stroking && scene.material_paint.is_none());
            assert!(!st.canvas.as_ref().unwrap().has_stroke());
        }
        finish(&s);
        assert_eq!(history(&s), before, "refused B grain accepts no stroke, undo or material step");
        assert_eq!(pixels(&s), initial);
        assert_eq!(read_grain(&retained), a, "the actual reused grain texture still contains A");

        s.shared.lock().scene.as_mut().unwrap().refuse_projected_grain = false;
        begin(&s);
        assert!(s.shared.lock().scene.as_ref().unwrap().stroking);
        assert_eq!(read_grain(&retained), expected_b, "same retained native view now holds exact proved B");
        finish(&s);
        assert_eq!(pixels(&s), expected, "no A-pattern contamination in any actual channel");
        let ended = history(&s);
        for k in 0..3 {
            assert_eq!((ended.0[k].0, ended.0[k].3), (before.0[k].0 + 1, before.0[k].3 + 1));
        }
        assert_eq!((ended.1, ended.2), (before.1.wrapping_add(1), before.2.saturating_add(1)));
        assert_model_history_move(&s, true, true);
        assert_eq!(pixels(&s), initial);
        assert_model_history_move(&s, false, true);
        assert_eq!(pixels(&s), expected);
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn a_grain_fixed_to_the_canvas_shows_in_the_colour_read_along_the_models_axes() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        // stripes down the grain image, eight to a tile, fully deep and fixed to the canvas
        let n = crate::studio::source_size() as usize;
        let stripes: Vec<u8> =
            (0..n * n).map(|i| if ((i % n) / (n / 8)).is_multiple_of(2) { 0 } else { 255 }).collect();
        s.studio_begin();
        assert!(s.set_studio_source(crate::studio::SourceKind::Grain, stripes));
        s.set_studio_setting("grain_behavior".into(), 1.0);
        s.set_studio_setting("grain_depth".into(), 1.0);
        s.set_studio_setting("grain_scale".into(), 0.5);
        s.set_studio_setting("roughness_amount".into(), 0.4);
        s.studio_end(true);
        frame(&s, 200);
        s.stroke_begin(PointerKind::Stylus, vec![sample(60.0, 100.0, 0.0)]);
        s.stroke_add((1..20).map(|i| sample(60.0 + i as f32 * 4.0, 100.0, f64::from(i) * 8.0)).collect());
        s.stroke_end(vec![sample(140.0, 100.0, 170.0)]);
        frame(&s, 200);
        // the colour has gaps where the grain is dark; the roughness takes the whole stroke
        let colour = painted(&s);
        s.set_model_channel(1);
        let rough = painted(&s);
        s.set_model_channel(0);
        assert!(rough > 100, "{rough}");
        assert!(colour > 20 && colour * 10 < rough * 8, "colour {colour}, roughness {rough}");
        // undone together
        s.undo();
        assert_eq!(painted(&s), 0);
    }

    #[test]
    fn undo_and_redo_take_a_strokes_channels_together() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        materials(&s, 0.4, 0.6);
        frame(&s, 200);
        dab(&s);
        let colour = painted(&s);
        let all = |s: &CanvasSession| {
            let counts: Vec<usize> = (0..3)
                .map(|c| {
                    s.set_model_channel(c);
                    painted(s)
                })
                .collect();
            s.set_model_channel(0);
            counts
        };
        let painted_all = all(&s);
        assert!(painted_all.iter().all(|&n| n > 20), "{painted_all:?}");
        s.undo();
        assert_eq!(all(&s), [0, 0, 0]);
        s.redo();
        assert_eq!(all(&s), painted_all);
        // undone from the roughness, the colour and metalness go too
        s.set_model_channel(1);
        s.undo();
        assert_eq!(painted(&s), 0);
        assert_eq!(all(&s), [0, 0, 0]);
        // an eraser on the colour takes all three away
        s.redo();
        assert_eq!(all(&s), painted_all);
        let cover = |s: &CanvasSession| {
            let sums: Vec<u32> = (0..3)
                .map(|c| {
                    s.set_model_channel(c);
                    channel_texels(s).iter().map(|t| u32::from(t.1)).sum()
                })
                .collect();
            s.set_model_channel(0);
            sums
        };
        let before = cover(&s);
        s.stroke_begin(PointerKind::StylusEraser, vec![sample(80.0, 100.0, 0.0)]);
        s.stroke_end(vec![sample(120.0, 100.0, 50.0)]);
        frame(&s, 200);
        let after = cover(&s);
        assert!(after.iter().zip(&before).all(|(a, b)| a * 10 < b * 9), "{after:?} {before:?}");
        assert_eq!(colour, painted_all[0]);
    }

    #[test]
    fn an_obj_takes_its_material_file_and_images_from_the_files_picked_with_it() {
        let obj = format!("mtllib Cube Parts.mtl\nusemtl body\n{CUBE}");
        let file = |name: &str, bytes: &[u8]| ModelFile { name: name.into(), bytes: bytes.to_vec() };
        let mtl = b"newmtl body\nKd 1 0 0\nmap_Kd -bm 1 textures/Body.png\nmap_Pr rough.png\n";
        let files = vec![
            file("other.mtl", b"newmtl body\nKd 0 0 1\n"),
            file("cube parts.MTL", mtl),
            file("body.png", b"colour"),
            file("rough.png", b"rough"),
            file("unused.png", b"unused"),
        ];
        let s = CanvasSession::open_model(obj.clone().into(), "cube.obj".into(), files, "Cube".into(), 64).unwrap();
        // the one it names, whatever the case; its maps found by their names alone
        let found: Vec<(u32, Vec<u8>)> = s.model_texture_files().into_iter().map(|f| (f.channel, f.bytes)).collect();
        assert_eq!(found, [(0, b"colour".to_vec()), (1, b"rough".to_vec())]);
        // given once
        assert!(s.model_texture_files().is_empty());
        // without the one it names, the only one picked
        let only = vec![file("whatever.mtl", mtl), file("rough.png", b"rough")];
        let s = CanvasSession::open_model(obj.into(), "cube.obj".into(), only, "Cube".into(), 64).unwrap();
        assert_eq!(s.model_texture_files().len(), 1);
    }

    #[test]
    fn environment_compass_metrics_are_finite_relative_six_plane_values() {
        use super::ModelEnvironmentCompass;
        let values = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.], [0.; 3], [0.5; 3], [1.; 3]];
        let report = ModelEnvironmentCompass::from_axes(Some("Known".into()), true, 0.0, values).unwrap();
        assert_eq!(report.linear_rgb, values);
        assert_eq!(report.exposure, 0.0);
        for (got, want) in report.relative_y.into_iter().zip([0.2126, 0.7152, 0.0722, 0., 0.5, 1.]) {
            assert!((got - want).abs() < 1e-12);
        }
        let expected = [(0.2126 - 0.7152) / (0.2126 + 0.7152), 1., -1. / 3.];
        for (got, want) in report.opposite_contrast.into_iter().zip(expected) {
            assert!((got.unwrap() - want).abs() < 1e-12);
        }
        assert_eq!(report.six_plane_fill_ratio, Some(0.0));

        let black = ModelEnvironmentCompass::from_axes(None, false, 5.0, [[0.; 3]; 6]).unwrap();
        assert_eq!(black.opposite_contrast, [None; 3]);
        assert_eq!(black.six_plane_fill_ratio, None);
        let bright = ModelEnvironmentCompass::from_axes(None, false, 5.0, [[f32::MAX; 3]; 6]).unwrap();
        assert!(bright.relative_y.iter().all(|y| y.is_finite() && *y > 0.0));
        assert_eq!(bright.opposite_contrast, [Some(0.); 3]);
        assert_eq!(bright.six_plane_fill_ratio, Some(1.));
        for invalid in [f32::NAN, f32::INFINITY, -0.001] {
            assert!(ModelEnvironmentCompass::from_axes(None, false, 1.0, [[invalid; 3]; 6]).is_none());
            assert!(ModelEnvironmentCompass::from_axes(None, false, invalid, [[1.; 3]; 6]).is_none());
        }
    }

    #[test]
    fn actual_model_exposure_alone_is_a_durable_edit_and_effective_noops_are_not() {
        use std::time::{Duration, Instant};
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Exposure".into(), 64).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "menrva-exposure-autosave-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::sync::Arc<CanvasSession>, std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                self.0.stop_autosave();
                let _ = std::fs::remove_dir_all(&self.1);
            }
        }
        let _cleanup = Cleanup(s.clone(), dir.clone());
        let path = dir.to_string_lossy().into_owned();
        let saved = || -> super::SavedModel {
            let value: serde_json::Value =
                serde_json::from_slice(&std::fs::read(dir.join("artwork.json")).unwrap()).unwrap();
            serde_json::from_value(value["model"].clone()).unwrap()
        };
        s.save(path.clone()).unwrap();
        let original = s.edits();
        assert_eq!((s.edits_saved(), s.model_exposure(), saved().exposure), (Some(original), 1.0, None));
        for invalid_or_same in [1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            s.set_model_exposure(invalid_or_same);
            assert_eq!((s.edits(), s.model_exposure()), (original, 1.0));
        }
        let history = s.steps_ahead();
        // The actual worker starts from an already durable, matching receipt.
        // Exposure only: no paint, window frame, camera move or explicit second save.
        s.clone().keep_saved_since(path.clone(), Duration::from_millis(20), Duration::from_millis(5), original);
        let wait = |value, edits| {
            let until = Instant::now() + Duration::from_secs(20);
            while s.edits_saved() != Some(edits) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(s.edits_saved(), Some(edits), "exposure-only edit was not acknowledged by the actual autosaver");
            assert_eq!(saved().exposure, value);
            assert_eq!(s.steps_ahead(), history, "an exposure setting is not a paint undo step");
        };

        s.set_model_exposure(0.25);
        assert_eq!(s.edits(), original + 1);
        s.set_model_exposure(0.25);
        assert_eq!(s.edits(), original + 1);
        wait(Some(0.25), original + 1);
        let reopen = CanvasSession::open_to_read(path.clone()).unwrap();
        assert_eq!(reopen.model_exposure(), 0.25);
        drop(reopen);

        s.set_model_exposure(50.0);
        assert_eq!((s.edits(), s.model_exposure()), (original + 2, super::MOST_EXPOSURE));
        s.set_model_exposure(6.0);
        assert_eq!(s.edits(), original + 2, "same clamped exposure must not be another edit");
        wait(Some(super::MOST_EXPOSURE), original + 2);

        s.set_model_exposure(-1.0);
        assert_eq!((s.edits(), s.model_exposure()), (original + 3, 0.0));
        s.set_model_exposure(-2.0);
        assert_eq!(s.edits(), original + 3);
        wait(Some(0.0), original + 3);

        s.set_model_exposure(1.0);
        assert_eq!(s.edits(), original + 4);
        wait(None, original + 4); // default remains omitted in the existing saved format
        s.stop_autosave();
        assert_eq!(CanvasSession::open(path).unwrap().model_exposure(), 1.0);
        eprintln!(
            "ACTUAL MODEL EXPOSURE AUTOSAVE EXECUTED: four exposure-only publications, clamping and no-op receipts"
        );
    }

    #[test]
    fn actual_model_exposure_updates_picture_and_loupe_before_frame_and_retires_old_cache_after_frame() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Exposure".into(), 64).unwrap();
        assert!(s.set_model_texture(0, 0, [182u8, 120, 65, 255].repeat(64 * 64)));
        assert!(s.set_model_texture(0, 1, [95u8, 95, 95, 255].repeat(64 * 64)));
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MODEL EXPOSURE PICTURE GPU");
        }
        frame(&s, 200);
        s.choose_channel_tile(1);
        frame(&s, 200);
        s.set_color(1.0, 1.0, 1.0);
        dab(&s);
        assert!(s.info().can_undo);
        assert_eq!(s.submesh_at(100.0, 100.0), Some(0));
        let paint = s.model_pixels().unwrap().pixels;
        frame(&s, 200);
        let owner = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let canvas = st.canvas.as_ref().unwrap();
            assert!(st.frame_thread.is_none() && st.lapse_wanted.is_none());
            (
                scene.current,
                scene.channel,
                scene.tile_chosen,
                scene.look.clone(),
                scene.orbit().unwrap(),
                st.doc.clone(),
                st.color,
                canvas.id(),
                (canvas.steps_made(), canvas.undo_step(), canvas.redo_step()),
                scene.lights.clone(),
                scene.environment_name.clone(),
            )
        };
        let before = owner();
        let side = 13;
        let capture = || {
            let p = s.pick(100.0, 100.0, side).unwrap();
            assert!(p.rgb.is_some() && !p.from_layer);
            assert_eq!(owner(), before);
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let seen = scene.seen.as_ref().unwrap();
            assert_eq!((seen.revision, seen.size, seen.orbit), (st.revision, (200, 200), scene.orbit().unwrap()));
            (p, seen.pixels.as_ptr() as usize, seen.revision)
        };
        let control = |p: &crate::pick::Pick| {
            frame(&s, 200);
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap();
            let scene = st.scene.as_mut().unwrap();
            let [r, g, b] = crate::SURROUND;
            let pixels = scene
                .view
                .as_mut()
                .unwrap()
                .picture(gpu, 200, 200, [f64::from(r), f64::from(g), f64::from(b), 1.0])
                .unwrap();
            assert_eq!(scene.seen.as_ref().unwrap().pixels, pixels);
            assert_eq!(p.pixels, super::window_round(&pixels, (200, 200), (100.0, 100.0), side));
        };
        let centre = ((side as usize / 2) * side as usize + side as usize / 2) * 4;
        let initial = capture();
        assert!(initial.0.pixels[centre..centre + 3].iter().any(|c| *c > 0));
        let edits = s.edits();

        s.set_model_exposure(0.0);
        assert_eq!(s.edits(), edits + 1);
        let dark = capture(); // no intervening frame; GPU's original shader gets the new exposure
        assert_eq!(&dark.0.pixels[centre..centre + 4], &[0, 0, 0, 255]);
        assert_eq!(dark.0.rgb, initial.0.rgb);
        assert_ne!(dark.2, initial.2);
        control(&dark.0);
        for same in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            s.set_model_exposure(same);
        }
        let repeated = capture();
        assert_eq!((repeated.1, repeated.2, s.edits()), (dark.1, dark.2, edits + 1));
        assert_eq!(repeated.0.pixels, dark.0.pixels);

        s.set_model_exposure(0.5);
        frame(&s, 200); // even if a normal frame arrived first, the old loupe cannot be reused
        let half = capture();
        assert_ne!(half.0.pixels, dark.0.pixels);
        assert_ne!(half.2, dark.2);
        assert_eq!(half.0.rgb, initial.0.rgb);
        control(&half.0);

        // A different exposure saved immediately without a loupe or window frame.
        // Both the saved metadata and the picture must represent the same view.
        s.set_model_exposure(1.5);
        let dir = std::env::temp_dir().join(format!(
            "menrva-exposure-picture-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let path = dir.to_string_lossy().into_owned();
        s.save(path.clone()).unwrap();
        assert_eq!(s.edits_saved(), Some(s.edits()));
        assert_eq!(s.edits(), edits + 3);
        assert_eq!(owner(), before);
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("artwork.json")).unwrap()).unwrap();
        let saved: super::SavedModel = serde_json::from_value(value["model"].clone()).unwrap();
        assert_eq!(saved.exposure, Some(1.5));
        let n = super::THUMBNAIL_SIDE;
        let actual = crate::project::read_png(&dir.join("thumbnail.png"), n, n).unwrap();
        frame(&s, 200);
        let want = {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap();
            let [r, g, b] = crate::SURROUND;
            let pixels = st
                .scene
                .as_mut()
                .unwrap()
                .view
                .as_mut()
                .unwrap()
                .picture(gpu, n, n, [f64::from(r), f64::from(g), f64::from(b), 1.0])
                .unwrap();
            crate::project::thumbnail(&pixels, n, n, n).2
        };
        assert_eq!(actual, want);
        assert_eq!(CanvasSession::open(path).unwrap().model_exposure(), 1.5);
        assert_eq!(s.model_pixels().unwrap().pixels, paint);
        assert_eq!(owner(), before);
        eprintln!(
            "ACTUAL MODEL EXPOSURE PICTURE EXECUTED: before/after frame, cache, immediate save, separate paint RGB"
        );
    }

    #[test]
    fn saved_model_environment_and_paint_preferences_count_only_actual_metadata_changes() {
        use menrva_engine::environment::{Equirect, write_hdr};
        let hdr = || write_hdr(&Equirect::uniform([0.25; 3]));
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Settings".into(), 64).unwrap();
        let start = s.edits();
        let history = s.steps_ahead();
        assert!(s.set_model_environment("studio".into(), hdr()));
        assert_eq!(s.edits(), start + 1);
        assert!(s.set_model_environment("studio".into(), hdr()));
        assert!(!s.set_model_environment("bad".into(), b"not HDR".to_vec()));
        assert_eq!(s.edits(), start + 1);
        s.set_model_environment_shown(false);
        s.set_model_environment_shown(false);
        assert_eq!(s.edits(), start + 2);
        s.set_paint_through(true);
        s.set_paint_through(true);
        assert_eq!(s.edits(), start + 3);
        assert!(s.set_model_environment("coast".into(), hdr()));
        assert_eq!(s.edits(), start + 4);
        assert_eq!(s.steps_ahead(), history);
        if !shown(&s) {
            return eprintln!("SKIPPED native model settings disk roundtrip GPU; CPU revision controls passed");
        }
        frame(&s, 200);
        let dir = std::env::temp_dir().join(format!(
            "menrva-model-settings-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let path = dir.to_string_lossy().into_owned();
        s.save(path.clone()).unwrap();
        assert_eq!(s.edits_saved(), Some(s.edits()));
        s.set_model_environment_shown(true);
        s.set_paint_through(false);
        assert_ne!(s.edits_saved(), Some(s.edits()));
        s.save(path.clone()).unwrap();
        assert_eq!(s.edits_saved(), Some(s.edits()));
        let again = CanvasSession::open(path).unwrap();
        assert_eq!(again.model_environment().as_deref(), Some("coast"));
        assert!(again.model_environment_shown());
        assert!(!again.paint_through());
        let kept = again.edits();
        assert!(again.set_model_environment("coast".into(), hdr()));
        again.set_model_environment_shown(true);
        again.set_paint_through(false);
        assert_eq!(again.edits(), kept, "saved settings rehydration is not an edit");
    }

    #[test]
    fn native_selected_environment_refusal_retains_previous_view_and_exact_requested_source() {
        use super::ModelEnvironmentCompassUnavailable as Error;
        use menrva_engine::environment::{Equirect, irradiance, read_hdr, write_hdr};
        let Some(s) = surface_picture_session() else {
            return eprintln!("SKIPPED NATIVE SELECTED ENVIRONMENT CUSTODY GPU");
        };
        let hdr = |rgb| write_hdr(&Equirect::uniform(rgb));
        let first = hdr([0.85, 0.18, 0.12]);
        let second = hdr([0.12, 0.25, 0.85]);
        let second_source = read_hdr(&second).unwrap();
        let last = hdr([0.15, 0.8, 0.3]);
        let last_source = read_hdr(&last).unwrap();
        let name = "same authored environment name".to_owned();
        assert!(s.set_model_environment(name.clone(), first));
        frame(&s, 200);
        let baseline = s.model_picture(false).unwrap().2;
        let first_report = s.model_environment_compass().unwrap();
        let history = s.steps_ahead();
        let raw = s.model_pixels().unwrap().pixels;
        let axes = [[1., 0., 0.], [-1., 0., 0.], [0., 1., 0.], [0., -1., 0.], [0., 0., 1.], [0., 0., -1.]];
        let raw_view = || {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let [r, g, b] = crate::SURROUND;
            let clear = [f64::from(r), f64::from(g), f64::from(b), 1.0];
            st.scene
                .as_mut()
                .unwrap()
                .view
                .as_mut()
                .unwrap()
                .picture(st.gpu.as_ref().unwrap(), 200, 200, clear)
                .unwrap()
        };
        let work = || s.shared.lock().scene.as_ref().unwrap().environment_prefilter_work;
        assert_eq!(raw_view(), baseline);
        assert_eq!(first_report.environment_name.as_deref(), Some(name.as_str()));

        // Same label does not authorize the old cube as the new source.
        assert!(s.set_model_environment(name.clone(), second.clone()));
        assert_eq!(s.model_environment_compass(), Err(Error::AwaitingEnvironment));
        s.shared.lock().scene.as_mut().unwrap().refuse_environment_prefilter = true;
        let before = work();
        frame(&s, 200);
        {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            assert!(scene.lit, "keep the actual previously applied environment");
            assert_eq!(scene.environment.as_ref(), Some(&second_source));
            assert!(scene.environment_retry);
        }
        assert_eq!(work(), before + 1);
        assert_eq!(raw_view(), baseline, "same installed lighting and viewed pixels");
        assert_eq!(s.model_environment_compass(), Err(Error::AwaitingEnvironment));
        assert!(s.model_picture(false).is_err());
        assert!(s.submesh_thumbnail(0, 96).is_none());
        assert!(s.pick(100.0, 100.0, 13).is_none());
        assert_eq!(s.steps_ahead(), history);
        assert_eq!(s.model_pixels().unwrap().pixels, raw);

        s.shared.lock().scene.as_mut().unwrap().refuse_environment_prefilter = false;
        frame(&s, 200);
        let recovered = s.model_picture(false).unwrap().2;
        let second_report = s.model_environment_compass().unwrap();
        assert_eq!(second_report.environment_name.as_deref(), Some(name.as_str()));
        assert_eq!(second_report.linear_rgb, axes.map(|axis| irradiance(&second_source.irradiance_sh(), axis)));
        assert_ne!(second_report.linear_rgb, first_report.linear_rgb);
        assert_ne!(recovered, baseline);
        assert_eq!(raw_view(), recovered);
        assert_eq!(work(), before + 2);
        assert!(s.shared.lock().scene.as_ref().unwrap().environment.is_none());
        frame(&s, 200);
        assert_eq!(work(), before + 2, "no prefilter for the already proved selection");

        // A distinct pending request can replace a refused one under
        // the same label. Its exact bytes, not an earlier name/source,
        // determine the new report and actual rendered lighting.
        assert!(s.set_model_environment(name.clone(), hdr([0.9, 0.8, 0.15])));
        s.shared.lock().scene.as_mut().unwrap().refuse_environment_prefilter = true;
        frame(&s, 200);
        assert_eq!(raw_view(), recovered);
        assert!(s.set_model_environment(name.clone(), last));
        {
            let mut st = s.shared.lock();
            let scene = st.scene.as_mut().unwrap();
            assert_eq!(scene.environment.as_ref(), Some(&last_source));
            assert!(!scene.environment_retry);
            scene.refuse_environment_prefilter = false;
        }
        frame(&s, 200);
        let final_report = s.model_environment_compass().unwrap();
        assert_eq!(final_report.environment_name.as_deref(), Some(name.as_str()));
        assert_eq!(final_report.linear_rgb, axes.map(|axis| irradiance(&last_source.irradiance_sh(), axis)));
        assert_ne!(s.model_picture(false).unwrap().2, recovered);
        assert_eq!(s.steps_ahead(), history);
        assert_eq!(s.model_pixels().unwrap().pixels, raw);
        eprintln!(
            "NATIVE SELECTED ENVIRONMENT CUSTODY EXECUTED: retained old view, refusal/retry, same-name replacement"
        );
    }

    #[test]
    fn actual_model_environment_compass_reads_applied_source_and_camera_without_editing_art() {
        use super::ModelEnvironmentCompassUnavailable as Error;
        use menrva_engine::environment::{Equirect, irradiance, read_hdr, write_hdr};
        use std::f32::consts::PI;
        let no_model = CanvasSession::new(16, 16);
        assert_eq!(no_model.model_environment_compass(), Err(Error::NoModel));

        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Compass".into(), 64).unwrap();
        assert_eq!(s.model_environment_compass(), Err(Error::AwaitingView));
        let (width, height) = (32, 16);
        let pixels = (0..width * height)
            .map(|i| {
                let theta = (i / width) as f32 + 0.5;
                let theta = theta / height as f32 * PI;
                let phi = ((i % width) as f32 + 0.5) / width as f32 * (2.0 * PI) - PI;
                let [x, y, z] = [theta.sin() * phi.sin(), theta.cos(), -theta.sin() * phi.cos()];
                [0.4 + 0.3 * x, 0.5 + 0.2 * y, 0.6 + 0.25 * z]
            })
            .collect();
        let hdr = write_hdr(&Equirect { width, height, pixels });
        let source = read_hdr(&hdr).unwrap().at_most(1024).irradiance_sh();
        let name = "asymmetric".to_owned();
        assert!(s.set_model_environment(name.clone(), hdr));
        assert_eq!(s.model_environment_compass(), Err(Error::AwaitingEnvironment));
        assert!(s.set_model_texture(0, 0, [44u8, 55, 66, 255].repeat(64 * 64)));
        assert!(s.set_model_texture(0, 1, [93u8, 93, 93, 255].repeat(64 * 64)));
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE ENVIRONMENT COMPASS GPU (pending source receipt passed)");
        }
        assert_eq!(s.model_environment_compass(), Err(Error::AwaitingEnvironment));
        frame(&s, 200);
        s.set_model_channel(1);
        let first_pixels = s.model_pixels().unwrap().pixels;
        let owner = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let canvas = st.canvas.as_ref().unwrap();
            (
                st.revision,
                scene.current,
                scene.channel,
                st.color,
                st.doc.layer_panel_choices(),
                canvas.id(),
                canvas.steps_made(),
                canvas.undo_step(),
                canvas.redo_step(),
                scene.lights.clone(),
                scene.light_turn,
                scene.studio,
            )
        };
        let report = || {
            let before = owner();
            let r = s.model_environment_compass().unwrap();
            assert_eq!(owner(), before, "read-only study never mutates a model owner");
            r
        };
        let first = report();
        assert_eq!(first.environment_name.as_deref(), Some(name.as_str()));
        assert!(!first.studio_axes);
        let axes = [[1., 0., 0.], [-1., 0., 0.], [0., 1., 0.], [0., -1., 0.], [0., 0., 1.], [0., 0., -1.]];
        assert_eq!(first.linear_rgb, axes.map(|n| irradiance(&source, n)));
        // For a continuous linear directional environment the cosine
        // convolution simply attenuates its first-order slope by 2/3.
        // The actual finite HDR sampling and RGBE quantization account for
        // the small difference from these independent analytic values.
        let analytic = axes.map(|[x, y, z]| [0.4 + 0.2 * x, 0.5 + (0.4 / 3.0) * y, 0.6 + (0.5 / 3.0) * z]);
        for (actual, expected) in first.linear_rgb.iter().flatten().zip(analytic.iter().flatten()) {
            assert!((actual - expected).abs() < 0.02, "relative axis {actual}, want {expected}");
        }
        assert!(first.opposite_contrast.into_iter().all(|v| v.unwrap() > 0.0));
        let min = first.relative_y.iter().copied().fold(f64::INFINITY, f64::min);
        let max = first.relative_y.iter().copied().fold(0.0, f64::max);
        assert_eq!(first.six_plane_fill_ratio, Some(min / max));

        // Exposure and point lights are separate; the source is not
        // recomputed for a display setting or an unrelated model turn.
        s.set_model_exposure(0.0);
        s.set_model_lights(Vec::new());
        s.turn_model(-25.0, 0.0);
        let unexposed = report();
        assert_eq!(unexposed.exposure, 0.);
        assert_eq!(unexposed.linear_rgb, first.linear_rgb);
        assert_eq!(unexposed.opposite_contrast, first.opposite_contrast);
        s.set_model_exposure(1.5);
        assert_eq!(report().exposure, 1.5);

        // Force a known orientation at the authoritative scene, before
        // another frame can copy it into the view. A +90 degree yaw of the
        // shader's lighting turn maps camera +X to environment +Z, camera
        // +Z to environment -X (inverse basis). Studio uses its own orbit.
        s.shared.lock().scene.as_mut().unwrap().light_turn = Some(super::Orbit::rotation_of(PI / 2.0, 0.0));
        let turned = report();
        for (i, prior) in [4, 5, 2, 3, 1, 0].into_iter().enumerate() {
            for (actual, expected) in turned.linear_rgb[i].iter().zip(first.linear_rgb[prior]) {
                assert!((actual - expected).abs() < 2e-6);
            }
        }
        s.set_lighting_studio(true);
        let studio = report();
        assert!(studio.studio_axes);
        assert_eq!(studio.linear_rgb, turned.linear_rgb);
        s.studio_turn(32.0, 18.0);
        let moved = report();
        assert!(moved.studio_axes);
        assert_ne!(moved.linear_rgb, studio.linear_rgb);
        s.put_back_light_turn();
        assert_eq!(report().linear_rgb, turned.linear_rgb);
        s.set_lighting_studio(false);
        assert!(!report().studio_axes);

        // Same name, different bytes: never label an old applied panorama
        // as the replacement while the GPU has not received it.
        assert!(s.set_model_environment(name.clone(), write_hdr(&Equirect::uniform([0.; 3]))));
        assert_eq!(s.model_environment(), Some(name.clone()));
        assert_eq!(s.model_environment_compass(), Err(Error::AwaitingEnvironment));
        frame(&s, 200);
        let black = report();
        assert_eq!(black.environment_name, Some(name.clone()));
        assert_eq!(black.linear_rgb, [[0.; 3]; 6]);
        assert_eq!(black.opposite_contrast, [None; 3]);
        assert_eq!(black.six_plane_fill_ratio, None);
        assert!(!s.set_model_environment("invalid".into(), b"not an HDR".to_vec()));
        assert_eq!(report(), black);
        assert_eq!(s.model_pixels().unwrap().pixels, first_pixels);

        let dir = std::env::temp_dir().join(format!(
            "menrva-environment-compass-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("saved").to_string_lossy().into_owned();
        s.save(path.clone()).unwrap();
        let again = CanvasSession::open(path).unwrap();
        assert_eq!(again.model_environment(), Some(name));
        assert_eq!(again.model_environment_compass(), Err(Error::EnvironmentNotApplied));
        eprintln!(
            "ACTUAL ENVIRONMENT COMPASS NATIVE EXECUTED: source custody, camera axes, pending, exposure, saved name"
        );
    }

    #[test]
    fn obj_diffuse_table_preserves_alpha_and_exact_white_axes() {
        let mut picture =
            image::RgbaImage::from_fn(256, 256, |v, a| image::Rgba([v as u8, (255 - v) as u8, v as u8, a as u8]));
        super::tint_obj_diffuse(&mut picture, [1.0, 0.25, 0.0]);
        for (v, a, p) in picture.enumerate_pixels() {
            assert_eq!(p[0], ((v * a + 127) / 255) as u8);
            assert!(u32::from(p[1]) <= a);
            assert_eq!(p[2], 0);
            assert_eq!(p[3], a as u8);
            if v == 0 {
                assert_eq!(p[1], (0.25 * a as f32).round() as u8, "white source projects to the exact Kd");
            }
        }
        let mut sample = image::RgbaImage::from_raw(1, 1, vec![100, 150, 200, 128]).unwrap();
        super::tint_obj_diffuse(&mut sample, [0.5, 0.25, 0.8]);
        assert_eq!(sample.into_raw(), [23, 17, 80, 128]);
    }

    #[test]
    fn obj_diffuse_map_native_import_save_export_and_reopen_bakes_only_admitted_source_once() {
        use menrva_engine::profile::Profile;
        let obj = format!(
            "mtllib cube.mtl\nusemtl Tint\n{}",
            CUBE.replacen("f 5/1", "usemtl White\nf 5/1", 1)
                .replacen("f 4/1", "usemtl Solid\nf 4/1", 1)
                .replacen("f 1/1 2/2", "usemtl Options\nf 1/1 2/2", 1)
                .replacen("f 2/1", "usemtl OtherProfile\nf 2/1", 1)
                .replacen("f 1/1 5/2", "usemtl Missing\nf 1/1 5/2", 1)
        );
        let mtl = b"newmtl Tint\nKd .5 .25 .8\nmap_Kd common.png\nmap_Pr rough.png\nmap_Pm metal.png\n\
                    map_tangentSpaceNormal normal.png\nmap_ao ao.png\n\
                    newmtl White\nKd 1 1 1\nmap_Kd common.png\n\
                    newmtl Solid\nKd .5 .25 .8\n\
                    newmtl Options\nKd .5 .25 .8\nmap_Kd -mm 0 1 common.png\n\
                    newmtl OtherProfile\nKd .5 .25 .8\nmap_Kd p3.png\n\
                    newmtl Missing\nKd .5 .25 .8\nmap_Kd not-found.png\n";
        let png = |rgba: &[u8], icc: Option<&[u8]>| {
            let mut out = Vec::new();
            let mut info = png::Info::with_size(64, 64);
            info.color_type = png::ColorType::Rgba;
            info.bit_depth = png::BitDepth::Eight;
            info.icc_profile = icc.map(std::borrow::Cow::Borrowed);
            let mut writer = png::Encoder::with_info(&mut out, info).unwrap().write_header().unwrap();
            writer.write_image_data(rgba).unwrap();
            writer.finish().unwrap();
            out
        };
        let repeat = |sample: [u8; 16]| sample.repeat(64 * 64 / 4);
        let source = repeat([200, 100, 50, 255, 100, 150, 200, 128, 255, 255, 255, 255, 255, 200, 100, 0]);
        // Independent numeric controls: IEC sRGB decode, multiply, encode, then alpha.
        // Encoded-space multiplication would give [100,25,40] rather than [99,19,38].
        let toned = repeat([99, 19, 38, 255, 23, 17, 80, 128, 128, 64, 204, 255, 0, 0, 0, 0]);
        let legacy = repeat([200, 100, 50, 255, 50, 75, 100, 128, 255, 255, 255, 255, 0, 0, 0, 0]);
        let backing = [128u8, 64, 204, 255].repeat(64 * 64);
        let exported_tint = repeat([99, 19, 38, 255, 87, 49, 182, 255, 128, 64, 204, 255, 128, 64, 204, 255]);
        let rough = [73u8, 73, 73, 255].repeat(64 * 64);
        let metal = [192u8, 192, 192, 255].repeat(64 * 64);
        let normal = [130u8, 123, 250, 255].repeat(64 * 64);
        let ao = [161u8, 161, 161, 255].repeat(64 * 64);
        let file = |name: &str, bytes| ModelFile { name: name.into(), bytes };
        let plain_png = png(&source, None);
        let p3 = menrva_engine::icc::icc(Profile::DisplayP3);
        let files = vec![
            file("cube.mtl", mtl.to_vec()),
            file("common.png", plain_png.clone()),
            file("p3.png", png(&source, Some(&p3))),
            file("rough.png", png(&rough, None)),
            file("metal.png", png(&metal, None)),
            file("normal.png", png(&normal, None)),
            file("ao.png", png(&ao, None)),
        ];
        let open = || {
            CanvasSession::open_model(obj.as_bytes().to_vec(), "cube.obj".into(), files.clone(), "Tint".into(), 64)
                .unwrap()
        };
        // The public raw-source API is still exactly the author's PNG data.
        let raw_file_owner = open();
        let original = raw_file_owner.model_texture_files();
        assert_eq!(original.iter().find(|f| f.texture_set == 0 && f.channel == 0).unwrap().bytes, plain_png);
        assert!(raw_file_owner.model_texture_files().is_empty());
        // A package's custom/wider destination profile must not be interpreted as plain sRGB.
        let ordinary = open();
        let admitted = ordinary.texture_files(|set, channel| set == 0 && channel == 0);
        assert_eq!(admitted.len(), 1);
        assert_eq!(admitted[0].1, Some([0.5, 0.25, 0.8]));
        let wider = open();
        wider.shared.lock().doc.profile = Profile::DisplayP3;
        let not_admitted = wider.texture_files(|set, channel| set == 0 && channel == 0);
        assert_eq!(not_admitted.len(), 1);
        assert_eq!(not_admitted[0].1, None);

        let s = open();
        assert_eq!(
            s.model_info().unwrap().texture_sets,
            ["Tint", "White", "Solid", "Options", "OtherProfile", "Missing"]
        );
        assert_eq!(s.load_model_textures(), 8);
        assert_eq!(s.load_model_textures(), 0, "OBJ source files were consumed once");
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE OBJ DIFFUSE TINT GPU");
        }
        frame(&s, 200);
        let pictures = |s: &CanvasSession| s.shared.lock().channel_pictures().unwrap();
        let raw = pictures(&s);
        for (part, want) in [&toned, &legacy, &backing, &legacy, &legacy, &backing].into_iter().enumerate() {
            assert_eq!(raw[part][0].as_ref(), Some(want), "exact base pixels for part {part}");
        }
        assert_eq!(raw[0][1].as_ref(), Some(&rough));
        assert_eq!(raw[0][2].as_ref(), Some(&metal));
        let first = s.model_pixels().unwrap();
        assert_eq!(first.pixels[0][0], exported_tint);
        assert_eq!(first.maps[0][0].as_deref(), Some(&normal));
        assert_eq!(first.maps[0][1].as_deref(), Some(&ao));

        // A subsequent actual flat texture fill is the chosen paint, never tinted by Kd.
        s.set_model_flat(true);
        let layer = s.add_layer();
        assert_ne!(layer, 0);
        s.set_color(37.0 / 255.0, 201.0 / 255.0, 109.0 / 255.0);
        assert!(s.fill_layer(layer));
        let paint = [37u8, 201, 109, 255].repeat(64 * 64);
        assert_eq!(s.model_pixels().unwrap().pixels[0][0], paint);
        assert!(s.undo().is_some());
        assert_eq!(s.model_pixels().unwrap().pixels, first.pixels);
        s.set_model_flat(false);

        let dir = std::env::temp_dir().join(format!(
            "menrva-obj-map-tint-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let saved = dir.join("saved").to_string_lossy().into_owned();
        s.save(saved.clone()).unwrap();
        let reopened = CanvasSession::open(saved).unwrap();
        assert_eq!(reopened.load_model_textures(), 0, "saved OBJ has its own retained paint, not new source maps");
        assert!(shown(&reopened));
        frame(&reopened, 200);
        assert_eq!(pictures(&reopened)[0][0].as_ref(), Some(&toned));
        assert_eq!(reopened.model_pixels().unwrap().pixels, first.pixels);

        let path = dir.join("to-open.zip");
        reopened.export_model_obj(path.to_string_lossy().into_owned()).unwrap();
        let exported = CanvasSession::open_model(
            std::fs::read(&path).unwrap(),
            "again.zip".into(),
            Vec::new(),
            "Again".into(),
            64,
        )
        .unwrap();
        // Our exported MTL uses white Kd and already tinted flattened PNGs.
        assert_eq!(exported.load_model_textures(), 20);
        assert!(shown(&exported));
        frame(&exported, 200);
        let actual = exported.model_pixels().unwrap();
        assert_eq!(actual.pixels, first.pixels);
        assert_eq!(actual.maps, first.maps);
        // Direct native pixel replacement has never been an original-source operation.
        assert!(reopened.set_model_texture(0, 0, paint.clone()));
        assert_eq!(reopened.model_pixels().unwrap().pixels[0][0], paint);
        eprintln!(
            "NATIVE OBJ DIFFUSE TINT EXECUTED: actual imported alpha, scalar maps, paint, save and export exact pixels"
        );
    }

    /// Pre-fix preparation path, kept here only to compare the routes whose exact
    /// bytes should not change (including the formerly contaminated controls).
    fn legacy_model_texture(
        source: &image::RgbaImage,
        side: u32,
        component: i32,
        tint: Option<[f32; 3]>,
    ) -> image::RgbaImage {
        let mut image = if source.dimensions() == (side, side) {
            source.clone()
        } else {
            image::imageops::resize(source, side, side, image::imageops::FilterType::Triangle)
        };
        if let Some(tint) = tint {
            super::tint_obj_diffuse(&mut image, tint);
        } else {
            for px in image.pixels_mut() {
                let a = u16::from(px[3]);
                if let Some(value) = usize::try_from(component).ok().and_then(|c| px.0.get(c).copied()) {
                    px.0 = [value, value, value, 255];
                } else {
                    for c in &mut px.0[..3] {
                        *c = ((u16::from(*c) * a + 127) / 255) as u8;
                    }
                }
            }
        }
        image
    }

    #[test]
    fn resized_model_colour_associates_before_triangle_without_changing_other_routes() {
        let blue = image::RgbaImage::from_raw(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 0]).unwrap();
        let green = image::RgbaImage::from_raw(2, 1, vec![255, 0, 0, 255, 0, 255, 0, 0]).unwrap();
        let plain = [255, 0, 0, 255, 191, 0, 0, 191, 64, 0, 0, 64, 0, 0, 0, 0].repeat(4);
        let tinted = [128, 0, 0, 255, 96, 0, 0, 191, 32, 0, 0, 64, 0, 0, 0, 0].repeat(4);
        let tint = Some([0.5, 0.25, 0.8]);
        for source in [&blue, &green] {
            let resized = super::prepare_model_texture(source.clone(), 4, 0, -1, None);
            assert_eq!(resized.as_raw(), &plain);
            let resized_tint = super::prepare_model_texture(source.clone(), 4, 0, -1, tint);
            assert_eq!(resized_tint.as_raw(), &tinted);
            assert_ne!(legacy_model_texture(source, 4, -1, None).as_raw(), &plain);
            assert_ne!(legacy_model_texture(source, 4, -1, tint).as_raw(), &tinted);
            // Neither the colour alpha-before-resize path nor the OBJ tint
            // belongs to scalar maps. Normal vectors are independent RGB data.
            for channel in [1, 2, 4] {
                for component in [-1, 0, 1, 2, 3] {
                    assert_eq!(
                        super::prepare_model_texture(source.clone(), 4, channel, component, None),
                        legacy_model_texture(source, 4, component, None)
                    );
                }
            }
            assert_eq!(
                super::prepare_model_texture(source.clone(), 4, 3, -1, None),
                image::imageops::resize(source, 4, 4, image::imageops::FilterType::Triangle)
            );
        }

        let opaque = image::RgbaImage::from_raw(2, 1, vec![15, 180, 211, 255, 231, 44, 76, 255]).unwrap();
        let sized = image::RgbaImage::from_raw(
            2,
            2,
            vec![201, 21, 131, 73, 71, 82, 93, 0, 90, 120, 200, 255, 13, 177, 64, 128],
        )
        .unwrap();
        for (source, side) in [(&opaque, 4), (&sized, 2)] {
            for tint in [None, tint] {
                assert_eq!(
                    super::prepare_model_texture(source.clone(), side, 0, -1, tint),
                    legacy_model_texture(source, side, -1, tint)
                );
            }
        }

        // The hidden colour must contribute nothing when the two pixels are
        // downsampled into one. Coverage still incorporates both source pixels.
        assert_eq!(super::prepare_model_texture(blue, 1, 0, -1, None).into_raw(), [128, 0, 0, 128]);
        let half = image::RgbaImage::from_raw(2, 1, vec![200, 40, 100, 128, 0, 200, 200, 64]).unwrap();
        let expected = [100, 20, 50, 128, 75, 28, 50, 112, 25, 43, 50, 80, 0, 50, 50, 64].repeat(4);
        assert_eq!(super::prepare_model_texture(half, 4, 0, -1, None).into_raw(), expected);
        let clear = image::RgbaImage::from_raw(2, 1, vec![255, 5, 31, 0, 16, 255, 99, 0]).unwrap();
        for tint in [None, tint] {
            assert_eq!(super::prepare_model_texture(clear.clone(), 4, 0, -1, tint).into_raw(), [0; 64]);
        }
        let low = image::RgbaImage::from_raw(2, 1, vec![10, 150, 250, 1, 243, 19, 166, 254]).unwrap();
        for tint in [None, tint] {
            let actual = super::prepare_model_texture(low.clone(), 7, 0, -1, tint);
            assert!(actual.pixels().all(|p| p.0[..3].iter().all(|&c| c <= p[3])));
            assert!(actual.pixels().any(|p| p[3] == 1));
            assert!(actual.pixels().any(|p| p[3] == 254));
        }
    }

    #[test]
    fn actual_model_alpha_resize_source_import_and_saved_planes_never_spread_clear_colour() {
        let obj = format!(
            "mtllib cube.mtl\nusemtl Blue\n{}",
            CUBE.replacen("f 5/1", "usemtl Green\nf 5/1", 1)
                .replacen("f 4/1", "usemtl Tint\nf 4/1", 1)
                .replacen("f 1/1 2/2", "usemtl Opaque\nf 1/1 2/2", 1)
                .replacen("f 2/1", "usemtl Unsupported\nf 2/1", 1)
        );
        let mtl = b"newmtl Blue\nKd 1 1 1\nmap_Kd blue.png\nmap_Pr scalar.png\nmap_Pm scalar.png\n\
                    map_tangentSpaceNormal scalar.png\nmap_ao scalar.png\n\
                    newmtl Green\nKd 1 1 1\nmap_Kd green.png\n\
                    newmtl Tint\nKd .5 .25 .8\nmap_Kd blue.png\n\
                    newmtl Opaque\nKd .5 .25 .8\nmap_Kd opaque.png\n\
                    newmtl Unsupported\nKd .5 .25 .8\nmap_Kd -mm 0 1 blue.png\n";
        let png = |rgba: &[u8]| {
            let mut bytes = Vec::new();
            let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(rgba).unwrap();
            writer.finish().unwrap();
            bytes
        };
        let file = |name: &str, bytes| ModelFile { name: name.into(), bytes };
        let scalar = [40, 40, 40, 255, 220, 220, 220, 0];
        let opaque = [15, 180, 211, 255, 231, 44, 76, 255];
        let files = vec![
            file("cube.mtl", mtl.to_vec()),
            file("blue.png", png(&[255, 0, 0, 255, 0, 0, 255, 0])),
            file("green.png", png(&[255, 0, 0, 255, 0, 255, 0, 0])),
            file("scalar.png", png(&scalar)),
            file("opaque.png", png(&opaque)),
        ];
        let s = CanvasSession::open_model(obj.into_bytes(), "cube.obj".into(), files, "Alpha".into(), 64).unwrap();
        assert_eq!(s.model_info().unwrap().texture_sets, ["Blue", "Green", "Tint", "Opaque", "Unsupported"]);
        assert_eq!(s.load_model_textures(), 9);
        assert_eq!(s.load_model_textures(), 0);

        // An independent integer reference: 2 source columns expanded to 64.
        // Their centre-to-centre coverage is (95-2*x)/64, clamped to [0,1].
        let colour = |r: u16| {
            (0..64i32)
                .flat_map(|x| {
                    let w = (95 - 2 * x).clamp(0, 64) as u16;
                    [((r * w + 32) / 64) as u8, 0, 0, ((255 * w + 32) / 64) as u8]
                })
                .collect::<Vec<u8>>()
                .repeat(64)
        };
        let plain = colour(255);
        let tinted = colour(128);
        let opaque = legacy_model_texture(
            &image::RgbaImage::from_raw(2, 1, opaque.to_vec()).unwrap(),
            64,
            -1,
            Some([0.5, 0.25, 0.8]),
        )
        .into_raw();
        let scalar_source = image::RgbaImage::from_raw(2, 1, scalar.to_vec()).unwrap();
        let normal = image::imageops::resize(&scalar_source, 64, 64, image::imageops::FilterType::Triangle).into_raw();
        let scalar = legacy_model_texture(&scalar_source, 64, -1, None).into_raw();
        // Check exact imported data before any GPU or save can transform it.
        {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let base = super::base_layer();
            let pending = |list: &super::Pixels, expected: &[u8]| {
                let (_, pixels) = list.iter().find(|(id, _)| *id == base).unwrap();
                let super::Opened::ModelPixels(raw) = pixels else { panic!("new source pixels must be unpacked") };
                assert_eq!(raw.as_slice(), expected);
            };
            pending(&st.pending_pixels, &plain);
            for (part, expected) in [(1, &plain), (2, &tinted), (3, &opaque), (4, &plain)] {
                pending(&scene.sets[part].as_ref().unwrap().pending, expected);
            }
            for channel in 0..2 {
                pending(&scene.channels[0][channel].as_ref().unwrap().pending, &scalar);
            }
            assert_eq!(scene.surface_maps[0][0].as_deref(), Some(&normal));
            assert_eq!(scene.surface_maps[0][1].as_deref(), Some(&scalar));
        }
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MODEL ALPHA RESIZE GPU (actual imported pending planes passed)");
        }
        frame(&s, 200);
        let pictures = |s: &CanvasSession| s.shared.lock().channel_pictures().unwrap();
        let first = pictures(&s);
        for (part, expected) in [&plain, &plain, &tinted, &opaque, &plain].into_iter().enumerate() {
            assert_eq!(first[part][0].as_ref(), Some(expected));
        }
        assert_eq!(first[0][1].as_ref(), Some(&scalar));
        assert_eq!(first[0][2].as_ref(), Some(&scalar));
        let maps = s.model_pixels().unwrap();
        assert_eq!(maps.maps[0][0].as_deref(), Some(&normal));
        assert_eq!(maps.maps[0][1].as_deref(), Some(&scalar));

        let dir = std::env::temp_dir().join(format!(
            "menrva-model-alpha-resize-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let saved = dir.join("saved").to_string_lossy().into_owned();
        s.save(saved.clone()).unwrap();
        let reopened = CanvasSession::open(saved).unwrap();
        assert_eq!(reopened.load_model_textures(), 0);
        assert!(shown(&reopened));
        frame(&reopened, 200);
        assert_eq!(pictures(&reopened), first);
        let after = reopened.model_pixels().unwrap();
        assert_eq!(after.pixels, maps.pixels);
        assert_eq!(after.maps, maps.maps);
        eprintln!(
            "ACTUAL MODEL ALPHA RESIZE NATIVE: transparent source colours, tint once, data maps, save and reopen"
        );
    }

    #[test]
    fn normal_source_channels_resize_independently_of_alpha() {
        let source = [128u8, 128, 255, 128, 240, 128, 160, 0];
        let small = image::RgbaImage::from_raw(2, 1, source.to_vec()).unwrap();
        let resized = super::prepare_model_texture(small.clone(), 4, 3, -1, None);
        let expected = [128, 128, 255, 128, 156, 128, 231, 96, 212, 128, 184, 32, 240, 128, 160, 0].repeat(4);
        assert_eq!(resized.as_raw(), &expected);
        assert_ne!(resized, legacy_model_texture(&small, 4, -1, None));
        let sized = image::RgbaImage::from_raw(2, 2, source.repeat(2)).unwrap();
        assert_eq!(super::prepare_model_texture(sized.clone(), 2, 3, -1, None), sized);
        let mut opaque = small;
        for p in opaque.pixels_mut() {
            p[3] = 255;
        }
        let old = legacy_model_texture(&opaque, 4, -1, None);
        let opaque_resized = super::prepare_model_texture(opaque, 4, 3, -1, None);
        assert_eq!(opaque_resized, old, "ordinary opaque normal-map bytes are unchanged");
        assert_eq!(
            crate::project::png_of(4, 4, opaque_resized.as_raw()).unwrap(),
            crate::project::rgba_png(4, 4, old.as_raw()),
            "opaque normal PNG export remains byte-identical"
        );
        for (a, b) in resized.pixels().zip(opaque_resized.pixels()) {
            assert_eq!(a.0[..3], b.0[..3]);
        }
    }

    /// The two existing normal tools distinguish a raw zero direction from
    /// a valid near-pole normal. Exercise the entire retained source and the
    /// actual view's map-present flag, not a synthetic CPU picture.
    #[test]
    fn actual_model_zero_normal_atlas_toggle_and_saved_source_custody() {
        use menrva_gpu::{MeshView, SurfaceMap};
        use sha2::{Digest, Sha256};
        const VIEW: u32 = 65;
        const MAP: u32 = 64;
        let count = (MAP * MAP) as usize;
        let obj = b"mtllib plane.mtl\nv -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\n\
                    vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvn 0 0 1\nusemtl Panel\nf 1/1/1 2/2/1 3/3/1 4/4/1\n";
        let mtl = b"newmtl Panel\nKd .5 .5 .5\nPr 1\nPm 0\nmap_tangentSpaceNormal zero.png\n";
        // All eight encoded zero triplets, interleaved to exercise filtering.
        // Alpha varies independently, including completely transparent data.
        let zero: Vec<u8> = (0..count)
            .flat_map(|i| {
                [127 + (i & 1) as u8, 127 + ((i >> 1) & 1) as u8, 127 + ((i >> 2) & 1) as u8, [0, 64, 128, 255][i & 3]]
            })
            .collect();
        let digest = "c800584045e8b91dfb577ccd6b2bc1d62099f7c0d0abefd2a01e0e82a6b93006";
        assert_eq!(format!("{:x}", Sha256::digest(&zero)), digest);
        let files = vec![
            ModelFile { name: "plane.mtl".into(), bytes: mtl.to_vec() },
            ModelFile { name: "zero.png".into(), bytes: crate::project::png_of(MAP, MAP, &zero).unwrap() },
        ];
        let s = CanvasSession::open_model(obj.to_vec(), "plane.obj".into(), files, "Normal zero".into(), MAP).unwrap();
        assert!(matches!(s.model_normal_map_study(), Err(super::ModelNormalMapStudyError::NoMap)));
        // The actual unimported model is the reference, without a normal map.
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MODEL ZERO NORMAL GPU");
        }
        s.set_model_lights(vec![super::ModelLight {
            x: 4.0,
            y: 0.0,
            z: 4.0,
            hue: 0.0,
            saturation: 0.0,
            intensity: 0.6,
        }]);
        s.set_model_environment_shown(false);
        frame(&s, VIEW);
        {
            let mut st = s.shared.lock();
            st.scene.as_mut().unwrap().view.as_mut().unwrap().orbit = super::Orbit {
                target: [0.0; 3],
                rotation: super::Orbit::rotation_of(0.0, 0.0),
                distance: 6.0,
                fov: 0.9,
            };
        }
        let plain = frame_pixels(&s, VIEW);
        let at = |x: u32, y: u32| ((x + y * VIEW) * 4) as usize;
        let centre = at(VIEW / 2, VIEW / 2);
        assert_ne!(&plain[centre..centre + 4], &plain[..4], "real visible model geometry");
        let original_paint = s.model_pixels().unwrap().pixels;
        let history = || {
            let st = s.shared.lock();
            let canvas = st.canvas.as_ref().unwrap();
            (canvas.id(), canvas.steps_made(), canvas.undo_step(), canvas.redo_step(), st.doc.current(), st.color)
        };
        let original_history = history();
        assert_eq!(s.load_model_textures(), 1, "actual original raw normal PNG admitted");
        let zero_report = s.model_normal_map_study().unwrap();
        assert_eq!(zero_report.report.raw_sha256_hex(), digest);
        assert_eq!(zero_report.report.zero_direction_texels, count as u64);
        assert_eq!(zero_report.report.angular_zero_samples, count as u32);
        assert_eq!(zero_report.report.negative_z_texels, 0);
        assert_eq!(zero_report.report.nonopaque_alpha_texels, (3 * count / 4) as u64);
        assert_eq!(zero_report.report.zero_alpha_texels, (count / 4) as u64);
        assert!(zero_report.report.angles.is_none());
        assert_eq!(
            frame_pixels(&s, VIEW),
            plain,
            "all zero codes and their bilinear mixtures fall back to the geometric normal"
        );

        // There is no model-level native normal-map visibility toggle. For
        // this controlled comparison use the actual underlying GPU flag/setter
        // on the already retained view, then restore its exact authored map
        // before releasing the session lock. Never mutate the CPU source.
        let toggled = |s: &CanvasSession, rgba: &[u8]| {
            let mut st = s.shared.lock();
            let st = &mut *st;
            let gpu = st.gpu.as_ref().unwrap();
            let scene = st.scene.as_mut().unwrap();
            assert_eq!(scene.surface_maps[0][0].as_deref().unwrap().as_slice(), rgba);
            assert!(scene.surface_shown);
            let view = scene.view.as_mut().unwrap();
            let orbit = view.orbit;
            let draw =
                |v: &mut MeshView| v.picture_from(gpu, orbit, VIEW, VIEW, [0.16, 0.16, 0.16, 1.0], false).unwrap();
            let on = draw(view);
            view.set_surface_map(gpu, 0, SurfaceMap::Normal, None);
            let off = draw(view);
            view.set_surface_map(gpu, 0, SurfaceMap::Normal, Some((MAP, rgba)));
            assert_eq!(draw(view), on, "map flag toggles restore the actual picture");
            assert_eq!(gpu.errors(), 0);
            (on, off)
        };
        let (zero_picture, off) = toggled(&s, &zero);
        assert_eq!(zero_picture, off, "zero direction is geometrically equivalent to the disabled map");
        let view_picture = |s: &CanvasSession| {
            let mut st = s.shared.lock();
            let st = &mut *st;
            let gpu = st.gpu.as_ref().unwrap();
            let view = st.scene.as_mut().unwrap().view.as_mut().unwrap();
            view.picture_from(gpu, view.orbit, VIEW, VIEW, [0.16, 0.16, 0.16, 1.0], false).unwrap()
        };
        let kept = s.edits();
        assert!(s.set_model_texture(0, 3, zero.clone()));
        assert_eq!(s.edits(), kept);
        assert!(s.model_normal_map_study_is_current(&zero_report));
        assert!(!s.set_model_texture(0, 3, vec![128, 128, 128, 0]));
        assert!(s.model_normal_map_study_is_current(&zero_report));

        // Actual UI-level model/flat and scalar-channel choices are separate
        // from the map flag; neither should discard or reinterpret the map.
        s.set_model_flat(true);
        assert!(s.model_flat());
        s.set_model_channel(1);
        s.set_model_channel(0);
        s.set_model_flat(false);
        assert!(!s.model_flat());
        frame(&s, VIEW);
        assert_eq!(view_picture(&s), zero_picture, "same model-only picture, independently of the flat-view grid");
        assert!(s.model_normal_map_study_is_current(&zero_report));
        assert_eq!(history(), original_history);
        assert_eq!(s.model_pixels().unwrap().pixels, original_paint);

        let dir = std::env::temp_dir().join(format!(
            "menrva-zero-normal-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let path = dir.to_string_lossy().into_owned();
        let gpu = s.shared.lock().gpu.as_ref().unwrap().clone();
        let saved_picture = |raw: &[u8], report: &super::ModelNormalMapStudy, expected: &[u8]| {
            s.save(path.clone()).unwrap();
            let bytes = std::fs::read(dir.join("maps/0-normal.png")).unwrap();
            assert_eq!(crate::project::png_pixels(&bytes, MAP, MAP).unwrap(), raw);
            let again = CanvasSession::open(path.clone()).unwrap();
            assert!(!again.model_normal_map_study_is_current(report), "a reopened file owns a new receipt");
            let reopened = again.model_normal_map_study().unwrap();
            assert_eq!(reopened.report, report.report);
            {
                let mut st = again.shared.lock();
                assert_eq!(st.scene.as_ref().unwrap().surface_maps[0][0].as_deref().unwrap().as_slice(), raw);
                st.gpu = Some(gpu.clone());
                st.window_size = (200, 200);
                st.ensure_canvas();
            }
            frame(&again, VIEW);
            assert_eq!(view_picture(&again), expected, "reopened actual model-only shading");
            assert_eq!(again.model_pixels().unwrap().pixels, original_paint);
            assert!(again.model_normal_map_study_is_current(&reopened));
            assert_eq!(gpu.errors(), 0);
        };
        saved_picture(&zero, &zero_report, &zero_picture);

        // The next possible RGB8 squared decoded numerator length is 11:
        // [129,128,128] is a real direction, not another centre triplet.
        let adjacent = [129u8, 128, 128, 0].repeat(count);
        assert!(s.set_model_texture(0, 3, adjacent.clone()));
        let adjacent_report = s.model_normal_map_study().unwrap();
        assert_eq!(adjacent_report.report.zero_direction_texels, 0);
        let angle = adjacent_report.report.angles.as_ref().unwrap();
        assert_eq!(angle.valid_samples, count as u32);
        assert!((angle.minimum_length - 11.0f64.sqrt() / 255.0).abs() < 1e-12);
        frame(&s, VIEW);
        let (adjacent_on, adjacent_off) = toggled(&s, &adjacent);
        assert_ne!(adjacent_on, adjacent_off, "adjacent valid direction reaches the actual shader");
        assert!(!s.model_normal_map_study_is_current(&zero_report));

        // Quantized +Z is another valid direction, only a tiny tilt. Its
        // RGBA8 alpha is data, not coverage; do not declare it exact zero.
        let pole = [128u8, 128, 255, 0].repeat(count);
        assert!(s.set_model_texture(0, 3, pole));
        let pole_report = s.model_normal_map_study().unwrap();
        assert_eq!(pole_report.report.zero_direction_texels, 0);
        let angles = pole_report.report.angles.as_ref().unwrap();
        assert_eq!(angles.valid_samples, count as u32);
        assert!((angles.minimum_tilt - (2.0f64.sqrt() / 255.0).atan().to_degrees()).abs() < 1e-12);
        assert_eq!(angles.azimuth_indeterminate, count as u32);
        let near = frame_pixels(&s, VIEW);
        assert!(near[centre..centre + 4].iter().zip(&plain[centre..centre + 4]).all(|(a, b)| a.abs_diff(*b) <= 3));

        let leaning = [218u8, 128, 218, 0].repeat(count);
        assert!(s.set_model_texture(0, 3, leaning.clone()));
        let leaning_report = s.model_normal_map_study().unwrap();
        frame(&s, VIEW);
        let (on, off) = toggled(&s, &leaning);
        assert_ne!(on, off, "the same actual map toggle affects a valid direction");
        assert_eq!(history(), original_history);
        assert_eq!(s.model_pixels().unwrap().pixels, original_paint);
        saved_picture(&leaning, &leaning_report, &on);
        assert!(!s.model_normal_map_study_is_current(&adjacent_report));
        assert!(!s.model_normal_map_study_is_current(&pole_report));
        assert!(s.model_normal_map_study_is_current(&leaning_report));
        assert_eq!(history(), original_history);
    }

    #[test]
    fn actual_normal_source_alpha_preserves_rgb_in_rendering_native_save_and_all_exports() {
        use sha2::{Digest, Sha256};
        let obj = b"mtllib plane.mtl\nv -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\n\
                    vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvn 0 0 1\nusemtl Panel\nf 1/1/1 2/2/1 3/3/1 4/4/1\n";
        let mtl = b"newmtl Panel\nKd 1 1 1\nmap_Kd color.png\nmap_Pr scalar.png\nmap_Pm scalar.png\n\
                    map_tangentSpaceNormal normal.png\nmap_ao scalar.png\n";
        let png = |rgba: &[u8]| {
            let mut bytes = Vec::new();
            let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(rgba).unwrap();
            writer.finish().unwrap();
            bytes
        };
        let normal = [128u8, 128, 255, 128, 240, 128, 160, 0];
        let scalar = [20u8, 20, 20, 255, 220, 220, 220, 64];
        let colour = [200u8, 100, 50, 255, 0, 0, 255, 0];
        let normal_png = png(&normal);
        let files = vec![
            ModelFile { name: "plane.mtl".into(), bytes: mtl.to_vec() },
            ModelFile { name: "normal.png".into(), bytes: normal_png.clone() },
            ModelFile { name: "scalar.png".into(), bytes: png(&scalar) },
            ModelFile { name: "color.png".into(), bytes: png(&colour) },
        ];
        let open = || {
            CanvasSession::open_model(obj.to_vec(), "plane.obj".into(), files.clone(), "Normal Alpha".into(), 64)
                .unwrap()
        };
        let raw_source = open();
        assert_eq!(raw_source.model_texture_files().iter().find(|f| f.channel == 3).unwrap().bytes, normal_png);
        let s = open();
        assert_eq!(s.load_model_textures(), 5);
        assert_eq!(s.load_model_textures(), 0);

        // Independent straight component interpolation on the actual 2→64
        // source geometry. Alpha is kept, but not a multiplier on vectors.
        let expected = (0..64i32)
            .flat_map(|x| {
                let w = (95 - 2 * x).clamp(0, 64) as u16;
                std::array::from_fn::<_, 4, _>(|i| {
                    ((u16::from(normal[i]) * w + u16::from(normal[i + 4]) * (64 - w) + 32) / 64) as u8
                })
            })
            .collect::<Vec<u8>>()
            .repeat(64);
        assert_eq!(
            format!("{:x}", Sha256::digest(&expected)),
            "bd420f80600fc8b8fafc84e5e19d2c935738f2d08ea231b930c1ffe425cd61ea"
        );
        let scalar_source = image::RgbaImage::from_raw(2, 1, scalar.to_vec()).unwrap();
        let old_scalar = legacy_model_texture(&scalar_source, 64, -1, None).into_raw();
        let colour_expected = (0..64i32)
            .flat_map(|x| {
                let w = (95 - 2 * x).clamp(0, 64) as u16;
                [200u16, 100, 50, 255].map(|v| ((v * w + 32) / 64) as u8)
            })
            .collect::<Vec<u8>>()
            .repeat(64);
        {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let base = super::base_layer();
            let check = |pending: &super::Pixels, expected: &[u8]| {
                let (_, data) = pending.iter().find(|(id, _)| *id == base).unwrap();
                let super::Opened::ModelPixels(raw) = data else { panic!("pending source must be RGBA8") };
                assert_eq!(raw.as_slice(), expected);
            };
            check(&st.pending_pixels, &colour_expected);
            assert_eq!(scene.surface_maps[0][0].as_deref(), Some(&expected));
            assert_eq!(scene.surface_maps[0][1].as_deref(), Some(&old_scalar));
            for channel in 0..2 {
                check(&scene.channels[0][channel].as_ref().unwrap().pending, &old_scalar);
            }
        }
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE NORMAL ALPHA GPU (actual imported data controls passed)");
        }
        s.set_model_lights(vec![super::ModelLight {
            x: 4.0,
            y: 0.0,
            z: 4.0,
            hue: 0.0,
            saturation: 0.0,
            intensity: 0.6,
        }]);
        frame(&s, 200);
        let before = s.model_pixels().unwrap();
        let first = frame_pixels(&s, 200);
        let history = || {
            let st = s.shared.lock();
            let canvas = st.canvas.as_ref().unwrap();
            (
                canvas.steps_made(),
                canvas.undo_step(),
                canvas.redo_step(),
                st.doc.current(),
                st.doc.layer_panel_choices(),
                st.color,
            )
        };
        let original_history = history();
        let mut opaque = expected.clone();
        for p in opaque.as_chunks_mut::<4>().0 {
            p[3] = 255;
        }
        assert!(s.set_model_texture(0, 3, opaque));
        assert_eq!(frame_pixels(&s, 200), first, "raw normal alpha must not affect the actual renderer");
        let flat = [128u8, 128, 255, 255].repeat(64 * 64);
        assert!(s.set_model_texture(0, 3, flat));
        assert_ne!(frame_pixels(&s, 200), first, "different RGB direction must still affect the renderer");
        assert!(s.set_model_texture(0, 3, expected.clone()));
        assert_eq!(frame_pixels(&s, 200), first);
        assert_eq!(history(), original_history);
        let after = s.model_pixels().unwrap();
        assert_eq!(before.pixels, after.pixels);
        assert_eq!(before.maps, after.maps);
        assert_eq!(after.maps[0][0].as_deref(), Some(&expected));

        let dir = std::env::temp_dir().join(format!(
            "menrva-normal-alpha-custody-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let at = |name: &str| dir.join(name).to_string_lossy().into_owned();
        let raw_png = crate::project::png_of(64, 64, &expected).unwrap();
        let former_png = crate::project::rgba_png(64, 64, &expected);
        let former = crate::project::png_pixels(&former_png, 64, 64).unwrap();
        assert_ne!(former, expected);
        assert_eq!(
            format!("{:x}", Sha256::digest(&former)),
            "0a1b5d7d6a7d33c2fe6f64e3157784df8e65ce36d5c9c8edd0e848aa2f894d6f"
        );
        assert_eq!(&former[..4], &[255, 255, 255, 128]);
        assert_eq!(&former[63 * 4..64 * 4], &[0, 0, 0, 0]);
        let check_png = |bytes: &[u8]| {
            assert_eq!(bytes, raw_png.as_slice());
            assert_eq!(crate::project::png_pixels(bytes, 64, 64).unwrap(), expected);
        };
        let saved = at("saved");
        s.save(saved.clone()).unwrap();
        check_png(&std::fs::read(dir.join("saved/maps/0-normal.png")).unwrap());
        let reopened = CanvasSession::open(saved).unwrap();
        assert_eq!(reopened.load_model_textures(), 0);
        {
            let st = reopened.shared.lock();
            assert_eq!(st.scene.as_ref().unwrap().surface_maps[0][0].as_deref(), Some(&expected));
            assert_eq!(st.scene.as_ref().unwrap().surface_maps[0][1].as_deref(), Some(&old_scalar));
        }
        assert!(shown(&reopened));
        frame(&reopened, 200);
        assert_eq!(reopened.model_pixels().unwrap().pixels, before.pixels);

        let textures = reopened.export_model_textures(at("textures")).unwrap();
        let exported = textures.iter().find(|p| p.ends_with("-Normal.png")).unwrap();
        check_png(&std::fs::read(exported).unwrap());
        for (name, extension) in [("model.zip", "zip"), ("model.usdz", "usdz")] {
            let path = at(name);
            if extension == "zip" {
                reopened.export_model_obj(path.clone()).unwrap();
            } else {
                reopened.export_model_usdz(path.clone()).unwrap();
            }
            let bytes = std::fs::read(&path).unwrap();
            let zip = menrva_engine::zip::ZipReader::new(&bytes).unwrap();
            let file = zip.names().find(|n| n.ends_with("-normal.png")).unwrap();
            check_png(&zip.read(file).unwrap());
            let incoming =
                CanvasSession::open_model(bytes.clone(), name.into(), Vec::new(), "Reimport".into(), 64).unwrap();
            assert!(incoming.load_model_textures() >= 1);
            let st = incoming.shared.lock();
            assert_eq!(st.scene.as_ref().unwrap().surface_maps[0][0].as_deref(), Some(&expected));
        }

        let glb_path = at("model.glb");
        reopened.export_model_glb(glb_path.clone()).unwrap();
        let glb = std::fs::read(glb_path).unwrap();
        let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let doc: serde_json::Value = serde_json::from_slice(&glb[20..20 + json_len]).unwrap();
        let bin = &glb[28 + json_len..];
        let texture = doc["materials"][0]["normalTexture"]["index"].as_u64().unwrap() as usize;
        let image = doc["textures"][texture]["source"].as_u64().unwrap() as usize;
        let view = doc["images"][image]["bufferView"].as_u64().unwrap() as usize;
        let start = doc["bufferViews"][view]["byteOffset"].as_u64().unwrap() as usize;
        let len = doc["bufferViews"][view]["byteLength"].as_u64().unwrap() as usize;
        check_png(&bin[start..start + len]);
        eprintln!(
            "ACTUAL NORMAL ALPHA NATIVE EXECUTED: raw RGB/A source, rendered alpha independence, save, OBJ/USDZ/GLB/texture export"
        );
    }

    /// A zip of `files` (name, contents), in order.
    fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = menrva_engine::zip::ZipWriter::new();
        for (name, bytes) in files {
            zip.add(name, bytes);
        }
        zip.finish()
    }

    #[test]
    fn a_zipped_obj_comes_in_with_its_material_file_and_images() {
        let obj = format!("mtllib cube.mtl\nusemtl body\n{CUBE}");
        let mtl =
            b"newmtl body\nmap_Kd textures/Body.png\nmap_roughness ./rough.png\nmap_tangentSpaceNormal flat.png\n";
        let zip = zipped(&[
            ("Cube Folder/", b""),
            ("__MACOSX/Cube Folder/._cube.obj", b"junk"),
            ("Cube Folder/cube.obj", obj.as_bytes()),
            ("Cube Folder/cube.mtl", mtl),
            ("Cube Folder/other/body.png", b"not this one"),
            ("Cube Folder/textures/body.png", b"colour"),
            ("Cube Folder/rough.png", b"rough"),
            ("Cube Folder/flat.png", b"normal"),
        ]);
        assert_eq!(super::zip_model_name(zip.clone()).as_deref(), Some("Cube Folder/cube.obj"));
        let s = CanvasSession::open_model(zip, "Cube Folder.zip".into(), Vec::new(), "Cube".into(), 64).unwrap();
        let info = s.model_info().unwrap();
        assert_eq!((info.texture_sets.as_slice(), info.triangles), (["body".to_owned()].as_slice(), 12));
        // each map found by its path from the model, ignoring case; the normal map as channel 3
        let found: Vec<(u32, Vec<u8>)> = s.model_texture_files().into_iter().map(|f| (f.channel, f.bytes)).collect();
        assert_eq!(found, [(0, b"colour".to_vec()), (1, b"rough".to_vec()), (3, b"normal".to_vec())]);
        // kept as the model it holds
        let source = s.shared.lock().scene.as_ref().map(|sc| (sc.source.extension.clone(), sc.source.mtl.is_some()));
        assert_eq!(source, Some(("obj".to_owned(), true)));
    }

    #[test]
    fn a_zips_model_is_the_one_nearest_its_top() {
        let deep = zipped(&[("parts/inner.obj", CUBE.as_bytes()), ("outer.OBJ", CUBE.as_bytes())]);
        assert_eq!(super::zip_model_name(deep).as_deref(), Some("outer.OBJ"));
        let usd = zipped(&[("readme.txt", b"hi"), ("scene/model.usdz", b"x")]);
        assert_eq!(super::zip_model_name(usd).as_deref(), Some("scene/model.usdz"));
        // nothing to paint, or another kind of package: not a model
        assert_eq!(super::zip_model_name(zipped(&[("picture.png", b"p")])), None);
        assert_eq!(super::zip_model_name(zipped(&[("Document.archive", b"d"), ("mesh.obj", CUBE.as_bytes())])), None);
        assert_eq!(super::zip_model_name(zipped(&[("artwork.json", b"{}"), ("model.obj", CUBE.as_bytes())])), None);
        assert_eq!(super::zip_model_name(b"not a zip".to_vec()), None);
        let none = CanvasSession::open_model(zipped(&[("a.png", b"p")]), "a.zip".into(), Vec::new(), "A".into(), 64);
        assert!(none.is_err());
    }

    #[test]
    fn a_models_own_obj_zip_opens_again_textured() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        dab(&s);
        let path = std::env::temp_dir().join(format!("procraft-obj-zip-{}.zip", std::process::id()));
        s.export_model_obj(path.to_string_lossy().into_owned()).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let again = CanvasSession::open_model(bytes, "Cube.zip".into(), Vec::new(), "Again".into(), 64).unwrap();
        // its colour, roughness and metalness, as its material file maps them
        let channels: Vec<u32> = again.model_texture_files().iter().map(|f| f.channel).collect();
        assert_eq!(channels, [0, 1, 2]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_packaged_models_textures_come_in_as_its_base_layers() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
        assert_eq!(s.layers().first().map(|l| l.name.clone()).as_deref(), Some("Base Layer"));
        assert!(s.model_texture_files().is_empty());
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        dab(&s);
        let path = std::env::temp_dir().join(format!("procraft-in-{}.usdz", std::process::id()));
        s.export_model_usdz(path.to_string_lossy().into_owned()).unwrap();
        // opened again, its textures come back as their images' files: the colour, and the
        // roughness and metalness from their red
        let bytes = std::fs::read(&path).unwrap();
        let again = CanvasSession::open_model(bytes, "cube.usdz".into(), Vec::new(), "Again".into(), 64).unwrap();
        let files = again.model_texture_files();
        let kinds: Vec<(u32, u32, i32)> = files.iter().map(|f| (f.texture_set, f.channel, f.component)).collect();
        assert_eq!(kinds, [(0, 0, -1), (0, 1, 0), (0, 2, 0)]);
        // decoded into the Base Layer, each channel's
        let mut reader = png::Decoder::new(std::io::Cursor::new(files[0].bytes.clone())).read_info().unwrap();
        let mut px = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut px).unwrap();
        assert_eq!(px.len(), 64 * 64 * 4);
        assert!(!again.set_model_texture(0, 0, vec![0; 8]));
        assert_eq!(again.load_model_textures(), 3);
        assert!(shown(&again));
        frame(&again, 200);
        // the exported picture (opaque, over white) in place of the material's colour
        let shown_px = {
            let mut guard = again.shared.lock();
            let st = &mut *guard;
            let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
            canvas.render(gpu, &mut st.doc, None);
            canvas.read_composite(gpu).unwrap()
        };
        assert!(shown_px == px);
        assert!(painted(&again) > 20);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_models_base_layers_start_as_its_materials_colour_roughness_and_metalness() {
        let two = format!(
            "mtllib m.mtl
usemtl red
{}",
            CUBE.replacen(
                "f 4/1",
                "usemtl mapped
f 4/1",
                1
            )
        );
        let mtl = b"newmtl red
Kd 1 0 0
Pr 0.25
Pm 0.5
newmtl mapped
Kd 0 0 1
map_Kd blue.png
";
        let files = vec![
            ModelFile { name: "m.mtl".into(), bytes: mtl.to_vec() },
            ModelFile { name: "blue.png".into(), bytes: b"an image".to_vec() },
        ];
        let s = CanvasSession::open_model(two.into_bytes(), "two.obj".into(), files, "Two".into(), 16).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        let layer = |s: &CanvasSession| {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let id = st.doc.layers().first().unwrap().id;
            let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
            canvas.render(gpu, &mut st.doc, None);
            canvas.read_layer(gpu, id).unwrap()
        };
        // the Base Layer itself, opaque: the colour, and each channel's own value
        assert!(layer(&s).chunks(4).all(|p| p == [255, 0, 0, 255]));
        s.set_model_channel(1);
        assert!(layer(&s).chunks(4).all(|p| p == [64, 64, 64, 255]));
        s.set_model_channel(2);
        assert!(layer(&s).chunks(4).all(|p| p == [128, 128, 128, 255]));
        // a set whose material brings an image waits for it, its Base Layer clear
        s.set_model_channel(0);
        s.choose_texture_set(1);
        assert!(layer(&s).chunks(4).all(|p| p[3] == 0));
        // kept so when saved before it is drawn, and opened again so
        let dir = std::env::temp_dir().join(format!("procraft-fill-{}", std::process::id()));
        s.choose_texture_set(0);
        s.save(dir.to_string_lossy().into_owned()).unwrap();
        let again = CanvasSession::open(dir.to_string_lossy().into_owned()).unwrap();
        assert!(shown(&again));
        frame(&again, 200);
        assert!(layer(&again).chunks(4).all(|p| p == [255, 0, 0, 255]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn actual_model_zoom_and_studio_use_the_same_immutable_whole_mesh_framing_unit() {
        use menrva_engine::geom::Vec2;
        // Different displaced parts: the large part determines the whole-model
        // framing even while it is hidden and the small texture set is painted.
        let obj = b"v -12 -5 -4\nv 18 -5 -4\nv 18 9 -4\nv -12 9 -4\n\
                    v 7 2 1\nv 8 2 1\nv 8 3 1\nv 7 3 1\n\
                    vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n\
                    usemtl Large\no Large\nf 1/1 2/2 3/3 4/4\n\
                    usemtl Small\no Small\nf 5/1 6/2 7/3 8/4\n";
        let s = CanvasSession::open_model(obj.to_vec(), "two.obj".into(), Vec::new(), "Framing".into(), 64).unwrap();
        assert_eq!(s.model_info().unwrap().texture_sets, ["Large", "Small"]);
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MODEL RETAINED FRAMING UNIT GPU");
        }
        frame(&s, 200);
        let geometry = s.shared.lock().scene.as_ref().unwrap().mesh.clone();
        let old_unit = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let old = super::Orbit::unit(&scene.mesh);
            assert_eq!(old.to_bits(), 7.5f32.to_bits());
            assert_eq!(scene.view.as_ref().unwrap().framing_unit().to_bits(), old.to_bits());
            assert_eq!(scene.mesh, geometry);
            old
        };
        old_unit();
        s.set_submesh_hidden(0, true);
        s.choose_texture_set(1);
        assert!(s.set_model_texture(1, 0, [90u8, 150, 210, 255].repeat(64 * 64)));
        frame(&s, 200);
        assert_eq!(s.submeshes_hidden(), [true, false]);
        assert_eq!(s.texture_set(), 1);
        old_unit();
        let paint = s.model_pixels().unwrap().pixels;
        let owner = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let c = st.canvas.as_ref().unwrap();
            (
                scene.current,
                scene.channel,
                scene.look.clone(),
                st.doc.clone(),
                c.id(),
                c.steps_made(),
                c.undo_step(),
                c.redo_step(),
                st.revision,
                scene.light_turn,
            )
        };
        let before = owner();
        let orbit = || s.shared.lock().scene.as_ref().unwrap().orbit().unwrap();
        let bits = |o: super::Orbit| {
            (o.target.map(f32::to_bits), o.rotation.map(f32::to_bits), o.distance.to_bits(), o.fov.to_bits())
        };

        // Compare full camera bits to the previous actual whole-mesh rescanning
        // formula, including both clamps and a valid pan with an invalid scale.
        let mut expected = orbit();
        for (pan, scale) in [
            (Vec2::new(5.0, -2.0), 1.3),
            (Vec2::new(-3.0, 4.0), f32::NAN),
            (Vec2::ZERO, 1e-30),
            (Vec2::ZERO, 1e-30),
            (Vec2::ZERO, f32::MAX),
            (Vec2::ZERO, f32::MAX),
            (Vec2::new(3.0, 7.0), 0.8),
        ] {
            let unit = old_unit();
            if scale.is_finite() && scale > 0.0 {
                expected.distance = (expected.distance / scale).clamp(super::NEAREST * unit, super::FARTHEST * unit);
            }
            if pan != Vec2::ZERO {
                let per = 2.0 * expected.distance * (expected.fov / 2.0).tan() / 200.0;
                let (right, up) = (expected.right(), expected.up());
                for k in 0..3 {
                    expected.target[k] += (-pan.x * right[k] + pan.y * up[k]) * per;
                }
            }
            assert!(super::usable_model_camera(&expected, (200, 200)));
            s.view_gesture(100.0, 100.0, pan.x, pan.y, scale, 0.0);
            assert_eq!(bits(orbit()), bits(expected));
            assert_eq!(owner(), before);
        }

        // The separate studio distance clamps keep their own factors; their
        // whole-mesh unit is the same, not the current visible part's bounds.
        s.set_lighting_studio(true);
        let studio = || s.shared.lock().scene.as_ref().unwrap().studio_orbit().unwrap();
        let mut expected = studio();
        for scale in [2.0f32, 0.25, 1e-30, 1e-30, f32::MAX, f32::MAX, f32::NAN, 1.4] {
            let unit = old_unit();
            if scale.is_finite() && scale > 0.0 {
                expected.distance =
                    (expected.distance / scale).clamp(super::NEAREST * unit * 20.0, super::FARTHEST * unit * 2.0);
            }
            s.studio_zoom(scale);
            assert_eq!(bits(studio()), bits(expected));
            assert_eq!(owner(), before);
        }
        s.set_lighting_studio(false);
        old_unit();
        assert_eq!(s.model_pixels().unwrap().pixels, paint);
        assert_eq!(owner(), before);
        eprintln!(
            "ACTUAL MODEL RETAINED FRAMING UNIT NATIVE EXECUTED: entire asymmetric model, hidden part, both camera paths"
        );
    }

    #[test]
    fn two_fingers_bring_the_model_nearer_and_move_it() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        let orbit = |s: &CanvasSession| s.shared.lock().scene.as_ref().and_then(|sc| sc.orbit()).unwrap();
        let before = orbit(&s);
        // spread to twice as far apart: half as far away
        s.view_gesture(100.0, 100.0, 0.0, 0.0, 2.0, 0.0);
        let nearer = orbit(&s);
        assert!((nearer.distance - before.distance / 2.0).abs() < 1e-4);
        // moved right together: the model goes right, so the camera's target goes left of it
        s.view_gesture(100.0, 100.0, 50.0, 0.0, 1.0, 0.0);
        let moved = orbit(&s);
        assert!(moved.target[0] < nearer.target[0] - 1e-3, "{:?}", moved.target);
        assert!((moved.target[1] - nearer.target[1]).abs() < 1e-4);
        // the cube's middle is now right of the window's
        let (gpu_ok, middle_x) = {
            let st = s.shared.lock();
            let o = st.scene.as_ref().and_then(|sc| sc.orbit()).unwrap();
            let m = o.view_proj(1.0);
            let clip_x = m[3][0];
            let w = m[3][3];
            (st.gpu.is_some(), clip_x / w)
        };
        assert!(gpu_ok && middle_x > 0.0, "{middle_x}");
    }

    #[test]
    fn model_camera_admission_rejects_actual_f32_eye_collapse_without_a_gpu() {
        let ordinary =
            super::Orbit { target: [0.0; 3], rotation: super::Orbit::rotation_of(0.8, 0.4), distance: 4.0, fov: 0.7 };
        assert!(super::usable_model_camera(&ordinary, (640, 480)));
        let far_but_represented = super::Orbit { target: [10000.0, -10000.0, 10000.0], ..ordinary };
        assert!(super::usable_model_camera(&far_but_represented, (480, 640)), "no arbitrary target coordinate clamp");
        let collapsed = super::Orbit { target: [f32::MAX / 4.0; 3], ..ordinary };
        assert!(collapsed.target.into_iter().all(f32::is_finite));
        assert_eq!(collapsed.eye(), collapsed.target);
        assert!(!super::usable_model_camera(&collapsed, (640, 480)));
        for invalid in [
            super::Orbit { target: [f32::NAN, 0.0, 0.0], ..ordinary },
            super::Orbit { rotation: [0.0, f32::INFINITY, 0.0, 1.0], ..ordinary },
            super::Orbit { distance: 0.0, ..ordinary },
            super::Orbit { distance: f32::MAX, ..ordinary },
            super::Orbit { fov: 0.0, ..ordinary },
            super::Orbit { fov: std::f32::consts::PI, ..ordinary },
        ] {
            assert!(!super::usable_model_camera(&invalid, (640, 480)));
        }
    }

    #[test]
    fn actual_model_camera_gestures_admit_only_effective_finite_projectable_navigation() {
        use menrva_engine::geom::Vec2;
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Camera".into(), 64).unwrap();
        assert!(s.set_model_texture(0, 0, [182u8, 120, 65, 255].repeat(64 * 64)));
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MODEL CAMERA ADMISSION GPU");
        }
        frame(&s, 200);
        s.choose_channel_tile(1);
        frame(&s, 200);
        s.set_color(1.0, 1.0, 1.0);
        dab(&s);
        let paint = s.model_pixels().unwrap().pixels;
        frame(&s, 200);
        let owner = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let canvas = st.canvas.as_ref().unwrap();
            assert!(st.frame_thread.is_none() && st.lapse_wanted.is_none());
            (
                scene.current,
                scene.channel,
                scene.tile_chosen,
                scene.look.clone(),
                scene.light_turn,
                st.doc.clone(),
                st.color,
                canvas.id(),
                (canvas.steps_made(), canvas.undo_step(), canvas.redo_step()),
                st.revision,
            )
        };
        let before = owner();
        let edits = s.edits();
        let orbit = || s.shared.lock().scene.as_ref().unwrap().orbit().unwrap();
        let pending = || s.shared.lock().needs_frame;
        let clear_request = || {
            // The fixture has no window thread to consume requests. Clear its
            // frame bit explicitly so an unnecessary request is observable.
            let mut st = s.shared.lock();
            assert!(st.frame_thread.is_none());
            st.needs_frame = false;
        };
        let initial = orbit();
        assert!(super::usable_model_camera(&initial, (200, 200)));
        clear_request();
        for (dx, dy) in [(0.0, 0.0), (f32::NAN, 1.0), (1.0, f32::INFINITY), (f32::MAX, f32::MAX)] {
            s.turn_model(dx, dy);
            assert_eq!(orbit(), initial);
            assert!(!pending());
        }
        for (px, py, scale) in
            [(0.0, 0.0, 1.0), (f32::NAN, 0.0, 2.0), (1.0, f32::INFINITY, 0.5), (0.0, 0.0, f32::NAN), (0.0, 0.0, -1.0)]
        {
            s.view_gesture(100.0, 100.0, px, py, scale, 0.0);
            assert_eq!(orbit(), initial);
            assert!(!pending());
        }
        assert_eq!(owner(), before);

        let side = 13;
        let capture = || {
            let p = s.pick(100.0, 100.0, side).unwrap();
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let seen = scene.seen.as_ref().unwrap();
            assert_eq!((seen.orbit, seen.revision, seen.size), (scene.orbit().unwrap(), st.revision, (200, 200)));
            (p, seen.pixels.as_ptr() as usize, seen.pixels.clone())
        };
        let original_picture = capture();
        // Compare an ordinary turn with the exact original trackball operation.
        let mut turned = initial;
        let (dx, dy) = (35.0f32, -15.0f32);
        turned.turn(dx, dy, (dx * dx + dy * dy).sqrt() / 200.0 * super::TURN_PER_SIDE);
        clear_request();
        s.turn_model(dx, dy);
        assert_eq!(orbit(), turned);
        assert!(pending());
        let rotated = capture();
        assert_ne!(rotated.2, original_picture.2, "the actual full perspective picture must change");
        assert_ne!(rotated.1, original_picture.1);

        // A finite extreme pan on this non-axis-aligned orbit is not a useful
        // camera: the old in-place calculation either overflowed or made its
        // f32 eye/target pair collapse. No partial scale or revision may survive.
        let shift = |o: &mut super::Orbit, pan: Vec2| {
            let per = 2.0 * o.distance * (o.fov / 2.0).tan() / 200.0;
            let (right, up) = (o.right(), o.up());
            for k in 0..3 {
                o.target[k] += (-pan.x * right[k] + pan.y * up[k]) * per;
            }
        };
        let mut collapsed = turned;
        shift(&mut collapsed, Vec2::new(f32::MAX, 0.0));
        assert!(collapsed.target.into_iter().all(f32::is_finite));
        assert_eq!(collapsed.eye(), collapsed.target);
        assert!(!super::usable_model_camera(&collapsed, (200, 200)));
        clear_request();
        s.view_gesture(100.0, 100.0, f32::MAX, 0.0, 1.0, 0.0);
        assert_eq!(orbit(), turned);
        assert!(!pending());
        let bad_pan = [Vec2::new(f32::MAX, f32::MAX), Vec2::new(f32::MAX, -f32::MAX), Vec2::new(f32::MAX, 0.0)]
            .into_iter()
            .find(|pan| {
                let mut old = turned;
                shift(&mut old, *pan);
                !super::usable_model_camera(&old, (200, 200))
            })
            .expect("the old gesture must admit a nonprojectable candidate");
        clear_request();
        s.view_gesture(100.0, 100.0, bad_pan.x, bad_pan.y, 1.0, 0.0);
        assert_eq!(orbit(), turned);
        assert!(!pending());
        let still = capture();
        assert_eq!((still.0.pixels, still.1, still.2), (rotated.0.pixels.clone(), rotated.1, rotated.2.clone()));

        // Scale admission remains independent: a bad scale omits zoom but
        // retains the valid pan, and ordinary combined geometry is identical.
        let mut translated = turned;
        shift(&mut translated, Vec2::new(5.0, -3.0));
        clear_request();
        s.view_gesture(100.0, 100.0, 5.0, -3.0, f32::NAN, 0.0);
        assert_eq!(orbit(), translated);
        assert!(pending());
        let mut combined = translated;
        let unit = {
            let st = s.shared.lock();
            super::Orbit::unit(&st.scene.as_ref().unwrap().mesh)
        };
        combined.distance = (combined.distance / 1.15).clamp(super::NEAREST * unit, super::FARTHEST * unit);
        shift(&mut combined, Vec2::new(-4.0, 8.0));
        s.view_gesture(100.0, 100.0, -4.0, 8.0, 1.15, 0.0);
        assert_eq!(orbit(), combined);

        // The established far zoom clamp is still effective only once.
        s.view_gesture(100.0, 100.0, 0.0, 0.0, 1e-30, 0.0);
        let far = orbit();
        assert_eq!(far.distance, super::FARTHEST * unit);
        clear_request();
        s.view_gesture(100.0, 100.0, 0.0, 0.0, 1e-30, 0.0);
        assert_eq!(orbit(), far);
        assert!(!pending());
        s.view_gesture(100.0, 100.0, 0.0, 0.0, far.distance / combined.distance, 0.0);
        let final_orbit = orbit();
        assert!((final_orbit.distance - combined.distance).abs() < 1e-5);
        assert!(super::usable_model_camera(&final_orbit, (200, 200)));
        assert_eq!(owner(), before);
        assert_eq!(s.edits(), edits, "navigation retains its existing non-paint edit policy");

        // The actual saved camera and its thumbnail must still be the last
        // admitted one. A malformed later event may not poison either.
        let final_pick = capture();
        let dir = std::env::temp_dir().join(format!(
            "menrva-camera-admission-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let path = dir.to_string_lossy().into_owned();
        clear_request();
        s.view_gesture(100.0, 100.0, f32::NAN, 3.0, 0.5, 0.0);
        assert_eq!(orbit(), final_orbit);
        assert!(!pending());
        let retained = capture();
        assert_eq!(retained.1, final_pick.1);
        assert_eq!(retained.0.pixels, final_pick.0.pixels);
        assert_eq!(retained.2, final_pick.2);
        s.save(path.clone()).unwrap();
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("artwork.json")).unwrap()).unwrap();
        let saved: super::SavedModel = serde_json::from_value(value["model"].clone()).unwrap();
        let saved = saved.orbit.unwrap();
        let bits = |o: super::Orbit| {
            (o.target.map(f32::to_bits), o.rotation.map(f32::to_bits), o.distance.to_bits(), o.fov.to_bits())
        };
        assert_eq!(
            bits(super::Orbit {
                target: saved.target,
                rotation: saved.rotation.unwrap(),
                distance: saved.distance,
                fov: saved.fov_y
            }),
            bits(final_orbit)
        );
        let reopened = CanvasSession::open_to_read(path).unwrap();
        let reopened_orbit = reopened.shared.lock().scene.as_ref().unwrap().orbit().unwrap();
        assert_eq!(bits(reopened_orbit), bits(final_orbit));

        let n = super::THUMBNAIL_SIDE;
        let saved_thumbnail = crate::project::read_png(&dir.join("thumbnail.png"), n, n).unwrap();
        frame(&s, 200);
        {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap();
            let scene = st.scene.as_mut().unwrap();
            let view = scene.view.as_mut().unwrap();
            let [r, g, b] = crate::SURROUND;
            let clear = [f64::from(r), f64::from(g), f64::from(b), 1.0];
            let thumbnail = view.picture(gpu, n, n, clear).unwrap();
            assert_eq!(saved_thumbnail, crate::project::thumbnail(&thumbnail, n, n, n).2);
            let pixels = view.picture(gpu, 200, 200, clear).unwrap();
            assert_eq!(scene.seen.as_ref().unwrap().pixels, pixels);
            assert_eq!(final_pick.0.pixels, super::window_round(&pixels, (200, 200), (100.0, 100.0), side));
        }
        assert_eq!(s.model_pixels().unwrap().pixels, paint);
        assert_eq!(owner(), before);
        eprintln!(
            "ACTUAL MODEL CAMERA ADMISSION NATIVE EXECUTED: no-ops, malformed/finite collapsed pan, exact normal geometry, cache, saved pose"
        );
    }

    #[test]
    fn device_rotation_does_not_steer_the_model_or_edit_a_picture_at_its_window_corner() {
        use menrva_engine::geom::Vec2;
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 128).unwrap();
        assert!(shown(&s), "native device rotation regression requires actual model GPU");
        // Native rectangular viewport and real renderer: the picture is carried
        // through the same scene-frame path as an attached phone or tablet.
        let frame_now = |s: &CanvasSession| {
            let mut st = s.shared.lock();
            let size = st.window_size;
            st.scene_frame(None, wgpu::TextureFormat::Rgba8Unorm, size, None);
            assert_eq!(st.gpu.as_ref().unwrap().errors(), 0);
        };
        let content = |s: &CanvasSession| {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
            canvas.render(gpu, &mut st.doc, None);
            let ids = st.doc.pixel_layer_ids().collect::<Vec<_>>();
            let raw = ids.iter().map(|id| canvas.read_layer(gpu, *id).unwrap()).collect::<Vec<_>>();
            (ids, raw, canvas.read_composite(gpu).unwrap())
        };
        let owner = |s: &CanvasSession| {
            let st = s.shared.lock();
            let sc = st.scene.as_ref().unwrap();
            (
                sc.orbit().unwrap(),
                sc.placing.as_ref().map(|p| p.place),
                st.screen_follow,
                st.revision,
                st.doc.current(),
                st.canvas.as_ref().unwrap().steps_made(),
            )
        };
        let history = |s: &CanvasSession| {
            let info = s.info();
            (info.can_undo, info.can_redo)
        };
        s.resize_window(200, 320);
        frame_now(&s);
        let initial = content(&s);
        let initial_owner = owner(&s);
        let initial_history = history(&s);
        // The Swift bridge (iPad and Mini) tells a real quarter turn, then
        // resizes. Android also tells translations when its window origin moves.
        s.follow_turn(0, 1, 200, 320);
        s.resize_window(320, 200);
        s.follow_screen_turn(12., -7., 0.);
        frame_now(&s);
        assert_eq!(owner(&s), initial_owner, "viewport events must not pan the 3D camera");
        assert_eq!(content(&s), initial);
        assert_eq!(history(&s), initial_history);
        assert_eq!(s.shown_turns(), 0);

        // Positive control: a genuine finger gesture still steers the model.
        s.view_gesture(130., 90., 7., 3., 1.05, 0.);
        frame_now(&s);
        let steered = owner(&s);
        assert_ne!(steered.0, initial_owner.0);
        assert_eq!(steered.5, initial_owner.5);
        assert_eq!(content(&s), initial);

        // Positive actual picture projection, deliberately asymmetric. Its
        // real placement covers the top-left corner (the old synthetic pivot).
        let rgba = (0..16 * 16)
            .flat_map(|i| {
                if i / 16 >= 8 {
                    [0u8, 0, 255, 255]
                } else if i % 16 < 8 {
                    [255u8, 0, 0, 255]
                } else {
                    [0u8, 255, 0, 255]
                }
            })
            .collect();
        assert!(s.model_picture_begin(crate::layers::ThumbnailImage { width: 16, height: 16, rgba }, true));
        s.model_picture_move(-85., -25., 1.5, 0.);
        frame_now(&s);
        assert_eq!(s.shared.lock().scene_picture_under((0., 0.)), Some(true));
        let projected = content(&s);
        assert_ne!(projected.2, initial.2, "actual carried picture must mark the model");
        let placement = owner(&s);
        let pending_history = history(&s);

        // Now both native viewport routes occur while the old synthetic
        // gesture would hit the placement instead of the camera.
        s.follow_turn(1, 0, 320, 200);
        s.resize_window(200, 320);
        s.follow_screen_turn(-11., 7., 0.);
        frame_now(&s);
        assert_eq!(
            owner(&s),
            placement,
            "device turn/corner offset cannot change a pending picture's geometry or history"
        );
        assert_eq!(content(&s), projected, "all projected bytes stay as actually staged");
        assert_eq!(history(&s), pending_history);

        // A real touch over the placed picture still changes it and the
        // projected pixels; that change is only kept by explicitly ending it.
        s.view_gesture(75., 75., 12., -6., 1., 0.25);
        frame_now(&s);
        let moved_owner = owner(&s);
        assert_eq!(moved_owner.0, placement.0);
        assert_ne!(moved_owner.1, placement.1);
        let moved = content(&s);
        assert_ne!(moved.2, projected.2);
        s.model_picture_end(true);
        frame_now(&s);
        assert!(s.model_picture_box().is_none());
        let committed = content(&s);
        assert_ne!(committed.2, initial.2, "explicit keep must publish actual model paint");
        s.undo();
        frame_now(&s);
        assert_eq!(content(&s).2, initial.2);
        s.redo();
        frame_now(&s);
        assert_eq!(content(&s), committed);

        // A model's explicitly flat texture is still a 2D view. Its physical
        // device turn changes the affine view, not the retained model or paint.
        s.set_model_flat(true);
        let (before, follow) = {
            let st = s.shared.lock();
            (st.view.unwrap(), st.screen_follow)
        };
        let point = before.to_screen().apply(Vec2::new(23., 41.));
        s.follow_turn(0, 1, 200, 320);
        let (after, got) = {
            let st = s.shared.lock();
            (st.view.unwrap(), st.screen_follow)
        };
        let next = after.to_screen().apply(Vec2::new(23., 41.));
        assert!(next.distance(Vec2::new(point.y, 200. - point.x)) < 1e-3);
        assert!((got - (follow - std::f32::consts::FRAC_PI_2).rem_euclid(std::f32::consts::TAU)).abs() < 1e-5);
        assert_eq!(owner(&s).0, moved_owner.0);
        assert_eq!(content(&s), committed);
        assert_eq!(s.shown_turns(), 0);
        eprintln!(
            "NATIVE DEVICE VIEW OWNERS EXECUTED: actual camera, corner-hit projection, screen turn, corner relocation, explicit commit/undo/redo and flat texture view"
        );
    }

    fn model_with_shared_delete_targets() -> std::sync::Arc<CanvasSession> {
        let obj = format!(
            "{}v -1 2 0\nv 1 2 0\nv 0 3 0\no Spare\nusemtl Spare material\nf 9/1 10/2 11/3\n",
            TWO_MESHES.replacen("o Left", "usemtl Shared\no Left", 1)
        );
        CanvasSession::open_model(obj.into_bytes(), "shared-delete.obj".into(), Vec::new(), "Shared".into(), 64)
            .unwrap()
    }

    #[test]
    fn reviewed_shared_layer_delete_refuses_foreign_same_id_and_part_or_revision_aba() {
        let a = model_with_shared_delete_targets();
        let b = model_with_shared_delete_targets();
        let id = a.add_layer();
        assert_ne!(id, 0);
        assert_eq!(b.add_layer(), id, "the two documents actually reused the same numeric ID");
        let name = || a.layers().into_iter().find(|layer| layer.id == id).unwrap().name;
        let capture = || a.capture_shared_model_layer_delete(0, 0, id, name()).unwrap();
        let offered = capture();
        let b_before = (b.layers(), b.info().revision, b.info().can_undo);
        assert!(!b.delete_shared_model_layer_reviewed(offered.clone()));
        assert_eq!((b.layers(), b.info().revision, b.info().can_undo), b_before);
        assert!(!offered.used.load(std::sync::atomic::Ordering::Relaxed));

        a.choose_texture_set(1);
        a.choose_texture_set(0);
        let returned = (a.layers(), a.info().revision, a.info().can_undo);
        assert!(!a.delete_shared_model_layer_reviewed(offered));
        assert_eq!((a.layers(), a.info().revision, a.info().can_undo), returned);

        let channel = capture();
        a.set_model_channel(1);
        let before = (a.layers(), a.info().revision);
        assert!(!a.delete_shared_model_layer_reviewed(channel));
        assert_eq!((a.layers(), a.info().revision), before);
        a.set_model_channel(0);

        let renamed = capture();
        assert!(a.rename_layer(id, "Renamed".into())); // i18n: literal — native fixture name
        let before = (a.layers(), a.info().revision);
        assert!(!a.delete_shared_model_layer_reviewed(renamed));
        assert_eq!((a.layers(), a.info().revision), before);

        let locked = capture();
        assert!(a.set_layer_locked(id, true));
        let before = (a.layers(), a.info().revision);
        assert!(a.capture_shared_model_layer_delete(0, 0, id, name()).is_none());
        assert!(!a.delete_shared_model_layer_reviewed(locked));
        assert_eq!((a.layers(), a.info().revision), before);
        assert!(a.set_layer_locked(id, false));

        let fresh = capture();
        assert!(a.delete_shared_model_layer_reviewed(fresh.clone()));
        assert!(!a.layers().iter().any(|layer| layer.id == id));
        assert!(!a.delete_shared_model_layer_reviewed(fresh));
        assert_eq!((b.layers(), b.info().revision, b.info().can_undo), b_before);
    }

    #[test]
    fn reviewed_shared_layer_delete_preserves_foreign_pixels_and_undoes_one_actual_deletion() {
        let a = model_with_shared_delete_targets();
        let b = model_with_shared_delete_targets();
        if !shown(&a) || !shown(&b) {
            return eprintln!("SKIPPED NATIVE SHARED MODEL LAYER DELETE GPU");
        }
        let id = a.add_layer();
        assert_ne!(id, 0);
        assert_eq!(b.add_layer(), id);
        a.set_color(0.9, 0.1, 0.2);
        b.set_color(0.1, 0.8, 0.3);
        assert!(a.fill_layer(id) && b.fill_layer(id));
        let a_pixels = a.copy_layer_contents(id).unwrap().rgba;
        let b_pixels = b.copy_layer_contents(id).unwrap().rgba;
        assert_ne!(a_pixels, b_pixels);
        let b_before = (b.layers(), b.info().revision, b.info().can_undo);
        let row = a.layers().into_iter().find(|layer| layer.id == id).unwrap();
        let offered = a.capture_shared_model_layer_delete(0, 0, id, row.name).unwrap();
        assert!(!b.delete_shared_model_layer_reviewed(offered.clone()));
        assert_eq!(b.copy_layer_contents(id).unwrap().rgba, b_pixels);
        assert_eq!((b.layers(), b.info().revision, b.info().can_undo), b_before);

        assert!(a.delete_shared_model_layer_reviewed(offered.clone()));
        assert!(!a.delete_shared_model_layer_reviewed(offered));
        assert!(!a.layers().iter().any(|layer| layer.id == id));
        assert!(a.undo().is_some());
        assert_eq!(a.copy_layer_contents(id).unwrap().rgba, a_pixels);
        assert!(a.redo().is_some());
        assert!(!a.layers().iter().any(|layer| layer.id == id));
        assert_eq!(b.copy_layer_contents(id).unwrap().rgba, b_pixels);
        assert_eq!((b.layers(), b.info().revision, b.info().can_undo), b_before);
        eprintln!("NATIVE SHARED MODEL LAYER DELETE GPU EXECUTED");
    }

    #[test]
    fn actual_obj_zip_keeps_two_asymmetric_named_objects_in_one_texture_set() {
        let source = "v -1 -1 0
v 0 -1 0
v -1 0 0
v 0 0 0
v 1 0 0
v 1 2 0
v 0 1 0
vt 0 0
vt 0.25 0
vt 0 0.25
vt 0.5 0.5
vt 0.75 0.5
vt 0.75 1
vt 0.5 0.75
vn 0 0 1
vn 0 1 0
usemtl Shared
o Lower Panel
f 1/1/1 2/2/1 3/3/1
o Tall Fin
f 4/4/2 5/5/2 6/6/2 7/7/2
";
        let reference = menrva_engine::mesh::read_obj(source, None).unwrap();
        let s = CanvasSession::open_model(
            source.as_bytes().to_vec(),
            "shared.obj".into(),
            Vec::new(),
            "Shared objects".into(),
            64,
        )
        .unwrap();
        let before = s.model_info().unwrap();
        assert_eq!(before.texture_sets, ["Shared"]);
        assert_eq!(
            before.submeshes.iter().map(|m| (m.name.as_str(), m.texture_set)).collect::<Vec<_>>(),
            [("Lower Panel", 0), ("Tall Fin", 0)]
        );
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE OBJ SHARED OBJECTS GPU");
        }
        frame(&s, 200);
        let path = std::env::temp_dir().join(format!("menrva-obj-shared-objects-{}.zip", std::process::id()));
        s.export_model_obj(path.to_string_lossy().into_owned()).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let zip = menrva_engine::zip::ZipReader::new(&bytes).unwrap();
        let mut names: Vec<&str> = zip.names().collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "Shared-color.png",
                "Shared-metallic.png",
                "Shared-roughness.png",
                "Shared_objects.mtl",
                "Shared_objects.obj",
            ]
        );
        let obj = String::from_utf8(zip.read("Shared_objects.obj").unwrap()).unwrap();
        let mtl = String::from_utf8(zip.read("Shared_objects.mtl").unwrap()).unwrap();
        assert_eq!(obj.lines().filter(|l| l.starts_with("o ")).collect::<Vec<_>>(), ["o Lower Panel", "o Tall Fin"]);
        let again = menrva_engine::mesh::read_obj(&obj, Some(&mtl)).unwrap();
        assert_eq!(again.parts, reference.parts);
        assert_eq!(again.submeshes, reference.submeshes);
        assert_eq!(again.triangles.len(), reference.triangles.len());
        for (a, b) in again.triangles.iter().zip(&reference.triangles) {
            let corners = |mesh: &menrva_engine::mesh::Mesh, t: &[u32; 3]| t.map(|i| mesh.vertices[i as usize]);
            assert_eq!(corners(&again, a), corners(&reference, b));
        }
        assert_eq!(again.materials[0].color_map.as_deref(), Some("Shared-color.png"));
        assert_eq!(again.materials[0].roughness_map.as_deref(), Some("Shared-roughness.png"));
        assert_eq!(again.materials[0].metallic_map.as_deref(), Some("Shared-metallic.png"));
        assert_eq!(s.model_info().unwrap(), before);
        eprintln!("NATIVE OBJ SHARED OBJECTS EXECUTED: actual ZIP, exact names, runs, corners and one texture set");
    }

    #[test]
    fn a_model_exports_as_obj_with_its_textures() {
        let two = CUBE
            .replacen(
                "f 1/1",
                "usemtl front
f 1/1",
                1,
            )
            .replacen(
                "f 1/1 2/2",
                "usemtl side wall
f 1/1 2/2",
                1,
            );
        let s =
            CanvasSession::open_model(two.into_bytes(), "two.obj".into(), Vec::new(), "Two cubes".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        dab(&s);
        let path = std::env::temp_dir().join(format!("procraft-obj-{}.zip", std::process::id()));
        s.export_model_obj(path.to_string_lossy().into_owned()).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let zip = menrva_engine::zip::ZipReader::new(&bytes).unwrap();
        let mut names: Vec<&str> = zip.names().collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "Two_cubes.mtl",
                "Two_cubes.obj",
                "front-color.png",
                "front-metallic.png",
                "front-roughness.png",
                "side_wall-color.png",
                "side_wall-metallic.png",
                "side_wall-roughness.png"
            ]
        );
        let obj = String::from_utf8(zip.read("Two_cubes.obj").unwrap()).unwrap();
        let mtl = String::from_utf8(zip.read("Two_cubes.mtl").unwrap()).unwrap();
        let mesh = menrva_engine::mesh::read_obj(&obj, Some(&mtl)).unwrap();
        assert_eq!(mesh.triangles.len(), 12);
        assert_eq!(mesh.materials[1].color_map.as_deref(), Some("side_wall-color.png"));
        assert_eq!(mesh.materials[1].roughness_map.as_deref(), Some("side_wall-roughness.png"));
        assert_eq!(mesh.materials[1].metallic_map.as_deref(), Some("side_wall-metallic.png"));
        // the painted set's picture has the stroke on white
        let png = zip.read("front-color.png").unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
        let mut px = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut px).unwrap();
        assert!(px.chunks(4).all(|p| p[3] == 255));
        assert!(px.chunks(4).any(|p| p[0] < 128) && px.chunks(4).any(|p| p[0] == 255));
        let _ = std::fs::remove_file(&path);
        // the pictures on their own, and the model as shown
        let dir = std::env::temp_dir().join(format!("procraft-textures-{}", std::process::id()));
        let pngs = s.export_model_textures(dir.to_string_lossy().into_owned()).unwrap();
        assert_eq!(pngs.len(), 6);
        assert!(pngs.iter().all(|p| std::path::Path::new(p).exists()));
        assert!(pngs.iter().any(|p| p.ends_with("side_wall-Roughness.png")));
        let _ = std::fs::remove_dir_all(&dir);
        let render = std::env::temp_dir().join(format!("procraft-render-{}.png", std::process::id()));
        s.export_model_render(render.to_string_lossy().into_owned(), true).unwrap();
        let mut reader =
            png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&render).unwrap())).read_info().unwrap();
        assert_eq!((reader.info().width, reader.info().height), (200, 200));
        let mut px = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut px).unwrap();
        // the model in the middle, nothing at the corner
        assert_eq!(px[3], 0);
        assert_eq!(px[(100 * 200 + 100) * 4 + 3], 255);
        let _ = std::fs::remove_file(&render);
        let tiff = std::env::temp_dir().join(format!("procraft-render-{}.tif", std::process::id()));
        s.export_model_tiff(tiff.to_string_lossy().into_owned()).unwrap();
        assert!(
            std::fs::read(&tiff).unwrap().starts_with(b"II*\0") || std::fs::read(&tiff).unwrap().starts_with(b"MM\0*")
        );
        let _ = std::fs::remove_file(&tiff);
        // a turntable's frames: the model turned, half way round the back, and round again
        let turntable = super::Turntable { swing: false, seconds: 1.0, zoom: 0.0, ease: 0.0, environment: false };
        let first = s.model_turntable_picture(0, 4, turntable, 100, 100, true).unwrap();
        let half = s.model_turntable_picture(2, 4, turntable, 100, 100, true).unwrap();
        assert_eq!((first.width, first.height, first.rgba.len()), (100, 100, 100 * 100 * 4));
        assert!(first.rgba.chunks(4).all(|p| p[3] == 255));
        assert_ne!(first.rgba, half.rgba);
        let again = s.model_turntable_picture(4, 4, turntable, 100, 100, true).unwrap();
        assert_eq!(first.rgba, again.rgba);
        // as a USDZ: the layer and both sets' images
        s.export_model_usdz(path.to_string_lossy().into_owned()).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let zip = menrva_engine::zip::ZipReader::new(&bytes).unwrap();
        assert_eq!(
            zip.names().collect::<Vec<_>>(),
            [
                "model.usda",
                "textures/front-color.png",
                "textures/front-roughness.png",
                "textures/front-metallic.png",
                "textures/side_wall-color.png",
                "textures/side_wall-roughness.png",
                "textures/side_wall-metallic.png"
            ]
        );
        let _ = std::fs::remove_file(&path);
    }

    /// Gives `s` a headless GPU and a 200 px square window; false without a GPU.
    fn shown(s: &CanvasSession) -> bool {
        let gpu = match Gpu::headless() {
            Ok(g) => g,
            Err(e) => {
                eprintln!("skipped: {e}");
                return false;
            }
        };
        let mut st = s.shared.lock();
        st.window_size = (200, 200);
        st.gpu = Some(gpu);
        st.ensure_canvas();
        true
    }

    /// What the current part's roughness and metalness canvases hold on the GPU, bytes (a texture
    /// they share counted once), apart from their undo history; what their histories hold; and
    /// which of the two are made.
    fn channel_bytes(s: &CanvasSession) -> (u64, u64, [bool; 2]) {
        let st = s.shared.lock();
        let scene = st.scene.as_ref().unwrap();
        let pair = scene.channels.get(scene.current).unwrap();
        let mut all: Vec<wgpu::Texture> = Vec::new();
        let mut history = 0;
        for c in pair.iter().flatten().filter_map(|set| set.canvas.as_ref()) {
            history += c.history_bytes();
            for t in c.textures() {
                if !all.contains(&t) {
                    all.push(t);
                }
            }
        }
        (menrva_gpu::textures_bytes(&all) - history, history, [pair[0].is_some(), pair[1].is_some()])
    }

    #[test]
    fn a_models_roughness_and_metalness_hold_their_layers_and_composites_and_share_a_stroke() {
        let side = 512u64;
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 512).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        // the plain brush on a plain material: rough as the brush, as metal as the material
        // (none), so the metalness isn't made
        dab(&s);
        assert_eq!(channel_bytes(&s).2, [true, false]);
        // a stroke under way on both: each its layer and composite (RGBA8) and a few small
        // textures, one stroke texture (half floats) between them, no brush images
        materials(&s, 0.2, 0.8);
        s.stroke_begin(PointerKind::Stylus, vec![sample(90.0, 100.0, 0.0)]);
        frame(&s, 200);
        // the two stand-ins for brush images a texel a layer
        let layers = s.shared.lock().gpu.as_ref().map_or(1, |g| u64::from(g.array_layers_least()));
        let small = 1024 + 1 + 2 * layers;
        let (bytes, _, made) = channel_bytes(&s);
        assert_eq!(made, [true, true]);
        // (on a GPU that can't draw into half floats a stroke keeps more: counted for half floats)
        if s.shared.lock().gpu.as_ref().is_some_and(menrva_gpu::Gpu::draws_half_floats) {
            assert_eq!(bytes, 2 * (side * side * 8 + small) + side * side * 8);
        }
        s.stroke_end(vec![sample(110.0, 100.0, 50.0)]);
        frame(&s, 200);
        assert_eq!(channel_bytes(&s).0, bytes);
        // painting the roughness itself gives it its brush images, and back on the colour it
        // lets them go
        s.set_model_channel(1);
        assert!(s.shared.lock().canvas.as_ref().unwrap().has_brush_images());
        s.set_model_channel(0);
        assert_eq!(channel_bytes(&s).0, bytes);
    }

    /// The undo history's bytes of the current part's colour, roughness and metalness.
    fn history_bytes(s: &CanvasSession) -> [u64; 3] {
        let st = s.shared.lock();
        let scene = st.scene.as_ref().unwrap();
        let pair = scene.channels.get(scene.current).unwrap();
        let of = |k: usize| pair[k].as_ref().and_then(|set| set.canvas.as_ref()).map_or(0, |c| c.history_bytes());
        [st.canvas.as_ref().unwrap().history_bytes(), of(0), of(1)]
    }

    #[test]
    fn a_strokes_undo_step_keeps_only_the_texels_it_reached() {
        // every face of the cube covers the whole texture: a dab on the front lies under all of
        // it on the screen, and once took a step of the whole texture in each channel
        let side = 512u32;
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), side).unwrap();
        if !shown(&s) {
            return;
        }
        materials(&s, 0.2, 0.8);
        frame(&s, 200);
        let fresh = fresh(&s);
        dab(&s);
        // the texels it changed, and the tiles (16 texels, a 32nd of the side) they lie in
        let changed: Vec<usize> = {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
            canvas.render(gpu, &mut st.doc, None);
            let px = canvas.read_composite(gpu).unwrap();
            px.chunks(4).enumerate().filter(|(_, p)| *p != fresh).map(|(i, _)| i).collect()
        };
        assert!(changed.len() > 100, "{}", changed.len());
        let tile = 16usize;
        let mut tiles: Vec<usize> = changed
            .iter()
            .map(|i| (i / side as usize / tile) * (side as usize / tile) + (i % side as usize) / tile)
            .collect();
        tiles.sort_unstable();
        tiles.dedup();
        let at_least = (tiles.len() * tile * tile * 4) as u64;
        // each channel's step the same tiles, a few more than those it visibly changed at most
        // (where the stroke is too faint to change a byte), far from the whole texture
        let [colour, rough, metal] = history_bytes(&s);
        assert_eq!((colour, metal), (rough, rough));
        assert!(colour >= at_least && colour <= at_least * 2, "{colour} for {at_least}");
        assert!(colour * 8 < u64::from(side * side * 4), "{colour}");
        // undone and redone as exactly as before
        let all = |s: &CanvasSession| {
            let counts: Vec<usize> = (0..3)
                .map(|c| {
                    s.set_model_channel(c);
                    painted(s)
                })
                .collect();
            s.set_model_channel(0);
            counts
        };
        let before = all(&s);
        s.undo();
        assert_eq!(all(&s), [0, 0, 0]);
        s.redo();
        assert_eq!(all(&s), before);
    }

    /// A dab in the middle of the window.
    fn dab(s: &CanvasSession) {
        s.stroke_begin(PointerKind::Stylus, vec![sample(90.0, 100.0, 0.0)]);
        s.stroke_end(vec![sample(110.0, 100.0, 50.0)]);
        frame(s, 200);
    }

    /// The stored base-layer path for this fixture's current Color set 0 and
    /// every waiting Color/Roughness/Metallic owner.
    fn raster_install_path(
        dir: &std::path::Path,
        part: usize,
        channel: usize,
        id: menrva_engine::document::LayerId,
    ) -> std::path::PathBuf {
        if (part, channel) == (0, 0) {
            return crate::project::layer_path(dir, id);
        }
        let folder = dir.join("sets").join(part.to_string());
        let folder = if channel == 0 { folder } else { folder.join(format!("c{channel}")) };
        folder.join(format!("{}.png", id.0))
    }

    fn raster_install_pattern(part: usize, channel: usize, generation: usize) -> Vec<u8> {
        let v = (23 + 61 * part + 17 * channel + 7 * generation) as u8;
        let px = if channel == 0 { [v, 231 - v, 19 + v / 2, 255] } else { [v, v, v, 255] };
        px.repeat(64 * 64)
    }

    /// Read every actual saved owner, then verify the real reopen's pending
    /// files, rather than inferring the result from its revision receipt.
    fn assert_raster_install_reopened(
        path: &std::path::Path,
        expected: &[[Vec<u8>; 3]; 2],
        id: menrva_engine::document::LayerId,
    ) {
        for (part, channels) in expected.iter().enumerate() {
            for (channel, want) in channels.iter().enumerate() {
                assert_eq!(
                    &crate::project::read_png(&raster_install_path(path, part, channel, id), 64, 64).unwrap(),
                    want,
                    "actual saved base part {part} channel {channel}"
                );
            }
        }
        let again = CanvasSession::open(path.to_string_lossy().into_owned()).unwrap();
        let st = again.shared.lock();
        let scene = st.scene.as_ref().unwrap();
        assert_eq!((scene.current, scene.channel), (0, 0));
        assert!(st.gpu.is_none());
        for (part, channels) in expected.iter().enumerate() {
            for (channel, want) in channels.iter().enumerate() {
                let pending = if (part, channel) == (0, 0) {
                    st.pending_pixels.clone()
                } else if channel == 0 {
                    scene.sets[part].as_ref().unwrap().pending_with_fill()
                } else {
                    scene.channels[part][channel - 1].as_ref().unwrap().pending_with_fill()
                };
                let (_, opened) = pending.into_iter().find(|(layer, _)| *layer == id).unwrap();
                assert_eq!(&opened.pixels(64, 64).unwrap(), want, "real reopened part {part} channel {channel}");
            }
        }
    }

    #[test]
    fn model_raster_opening_admits_only_the_current_pending_raw_owner() {
        use std::{cell::Cell, rc::Rc};
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE MODEL RASTER OPENING GPU");
        };
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        struct HookCleanup;
        impl Drop for HookCleanup {
            fn drop(&mut self) {
                crate::AFTER_LAYER_PUT.with(|a| *a.borrow_mut() = None);
            }
        }
        let base = super::base_layer();
        // Initial raw source and reopened ordinary file are both real opening origins.
        // A waiting-only replacement must not restart the active canvas, while another
        // immutable raw installation at its exact same ID must (even with identical bytes).
        for (from_file, active, same_bytes) in
            [(false, true, false), (true, true, false), (false, false, false), (false, true, true)]
        {
            let s =
                CanvasSession::open_model(TWO_SETS.into(), "two.obj".into(), Vec::new(), "Opening raster".into(), 64)
                    .unwrap();
            let mut expected: [[Vec<u8>; 3]; 2] =
                std::array::from_fn(|p| std::array::from_fn(|k| raster_install_pattern(p, k, 0)));
            for (p, channels) in expected.iter().enumerate() {
                for (k, bytes) in channels.iter().enumerate() {
                    assert!(s.set_model_texture(p as u32, k as u32, bytes.clone()));
                }
            }
            let dir = std::env::temp_dir().join(format!(
                "menrva-model-raw-opening-{}-{}",
                std::process::id(),
                crate::gallery::fresh_name()
            ));
            let _cleanup = Cleanup(dir.clone());
            let path = dir.to_string_lossy().into_owned();
            s.save(path.clone()).unwrap();
            let s = if from_file { CanvasSession::open(path.clone()).unwrap() } else { s };
            let (p, k) = if active { (0, 0) } else { (1, 1) };
            let old = expected[0][0].clone();
            if !same_bytes {
                expected[p][k] = raster_install_pattern(p, k, 1);
            }
            let replacement = expected[p][k].clone();
            let prior = s.edits();
            let prior_saved = s.edits_saved();
            let first_canvas = Rc::new(Cell::new(None));
            let calls = Rc::new(Cell::new(0));
            let (first, seen, session, device) = (first_canvas.clone(), calls.clone(), s.clone(), gpu.clone());
            let _hook = HookCleanup;
            crate::AFTER_LAYER_PUT.with(|a| {
                *a.borrow_mut() = Some(Box::new(move |i, canvas| {
                    if i != 0 {
                        return;
                    }
                    seen.set(seen.get() + 1);
                    if first.get().is_some() {
                        return;
                    }
                    first.set(Some(canvas.id()));
                    assert_eq!(canvas.read_layer(&device, base).unwrap(), old);
                    {
                        let st = session.shared.lock();
                        assert!(st.canvas_making);
                        assert!(st.canvas.is_none());
                    }
                    // Actual put completed, same Document and LayerIds still present.
                    // No synthetic generation manipulation or other artwork edit.
                    assert!(session.set_model_texture(p as u32, k as u32, replacement.clone()));
                }))
            });
            s.shared.make_canvas_untold_on(Some(gpu.clone())).unwrap();
            drop(_hook);
            let first = first_canvas.get().expect("actual first layer uploaded");
            {
                let st = s.shared.lock();
                let canvas = st.canvas.as_ref().unwrap();
                assert!(!st.canvas_making && st.pending_pixels.is_empty());
                assert_eq!(canvas.read_layer(&gpu, base).unwrap(), expected[0][0]);
                assert_eq!(canvas.id() != first, active, "only a changed active raw owner retires the opener");
                assert_eq!(calls.get(), if active { 2 } else { 1 });
                if active {
                    assert!(canvas.changed().contains(&base), "new raw owner remains a save edit after upload");
                }
                assert_eq!(canvas.steps_made(), 0);
            }
            assert_eq!(s.edits(), prior + 1);
            assert_eq!(s.edits_saved(), prior_saved);
            s.save(path.clone()).unwrap();
            assert_raster_install_reopened(&dir, &expected, base);
            assert_eq!(s.edits_saved(), Some(s.edits()));
        }
    }

    #[test]
    fn model_raw_pending_to_canvas_keeps_the_real_saved_hash_and_dirty_owner() {
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE MODEL RAW PROMOTION GPU");
        };
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let base = super::base_layer();
        // Both the synchronous active constructor and the asynchronous active
        // constructor must preserve a previously published hash, not mistake the
        // unsaved explicit incoming bytes for the layer's existing PNG.
        for asynchronous in [false, true] {
            let s =
                CanvasSession::open_model(TWO_SETS.into(), "two.obj".into(), Vec::new(), "Promote raster".into(), 64)
                    .unwrap();
            let mut expected: [[Vec<u8>; 3]; 2] =
                std::array::from_fn(|p| std::array::from_fn(|k| raster_install_pattern(p, k, 0)));
            for (p, channels) in expected.iter().enumerate() {
                for (k, bytes) in channels.iter().enumerate() {
                    assert!(s.set_model_texture(p as u32, k as u32, bytes.clone()));
                }
            }
            let dir = std::env::temp_dir().join(format!(
                "menrva-model-raw-promote-{}-{}",
                std::process::id(),
                crate::gallery::fresh_name()
            ));
            let _cleanup = Cleanup(dir.clone());
            let path = dir.to_string_lossy().into_owned();
            s.save(path.clone()).unwrap();
            let old_hash = crate::project::pixels_hash(&expected[0][0]);
            expected[0][0] = raster_install_pattern(0, 0, 1);
            expected[0][1] = raster_install_pattern(0, 1, 1);
            assert!(s.set_model_texture(0, 0, expected[0][0].clone()));
            assert!(s.set_model_texture(0, 1, expected[0][1].clone()));
            if asynchronous {
                s.shared.make_canvas_untold_on(Some(gpu.clone())).unwrap();
            } else {
                let mut st = s.shared.lock();
                st.gpu = Some(gpu.clone());
                st.ensure_canvas();
            }
            assert_eq!(s.shared.saving.lock().unwrap().known(&dir).get(&base), Some(&old_hash));
            {
                let st = s.shared.lock();
                let canvas = st.canvas.as_ref().unwrap();
                assert!(canvas.changed().contains(&base));
                assert_eq!(canvas.read_layer(&gpu, base).unwrap(), expected[0][0]);
            }
            // Force the waiting explicit install through its separate constructor too.
            {
                let mut st = s.shared.lock();
                let scene = st.scene.as_mut().unwrap();
                let stroke = scene.stroke(&gpu, true);
                let target = scene.channels[0][0].as_mut().unwrap();
                super::set_canvas(&gpu, target, &stroke).unwrap();
                let canvas = target.canvas.as_ref().unwrap();
                assert!(canvas.changed().contains(&base));
                assert_eq!(canvas.read_layer(&gpu, base).unwrap(), expected[0][1]);
            }
            s.save(path.clone()).unwrap();
            assert_raster_install_reopened(&dir, &expected, base);
        }
    }

    #[test]
    fn raw_model_raster_imports_count_and_autosave_pending_active_and_waiting_owners() {
        use std::time::{Duration, Instant};
        let s = CanvasSession::open_model(TWO_SETS.into(), "two.obj".into(), Vec::new(), "Imports".into(), 64).unwrap();
        assert_eq!(s.model_info().unwrap().texture_sets.len(), 2);
        let id = super::base_layer();
        let mut expected: [[Vec<u8>; 3]; 2] =
            std::array::from_fn(|part| std::array::from_fn(|channel| raster_install_pattern(part, channel, 0)));
        for (part, channels) in expected.iter().enumerate() {
            for (channel, rgba) in channels.iter().enumerate() {
                let before = s.edits();
                assert!(s.set_model_texture(part as u32, channel as u32, rgba.clone()));
                assert_eq!(s.edits(), before + 1);
            }
        }
        let dir = std::env::temp_dir().join(format!(
            "menrva-model-raw-pending-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::sync::Arc<CanvasSession>, std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                self.0.stop_autosave();
                let _ = std::fs::remove_dir_all(&self.1);
            }
        }
        let _cleanup = Cleanup(s.clone(), dir.clone());
        let path = dir.to_string_lossy().into_owned();
        s.save(path.clone()).unwrap();
        let kept = s.edits();
        assert_eq!(s.edits_saved(), Some(kept));
        assert_raster_install_reopened(&dir, &expected, id);
        s.clone().keep_saved_since(path, Duration::from_millis(20), Duration::from_millis(5), kept);
        let mut revision = kept;
        // Each of the actual current Color and parked scalar/other-part
        // pending owners is an isolated post-save edit, without a GPU or
        // fresh stroke to accidentally make autosave discover it.
        for part in 0..2 {
            for channel in 0..3 {
                expected[part][channel] = raster_install_pattern(part, channel, 1);
                assert!(s.set_model_texture(part as u32, channel as u32, expected[part][channel].clone()));
                revision += 1;
                assert_eq!(s.edits(), revision, "the accepted raw raster install itself is an edit");
                let until = Instant::now() + Duration::from_secs(20);
                while s.edits_saved() != Some(revision) && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert_eq!(s.edits_saved(), Some(revision), "a clean autosaver must publish this owner alone");
                assert_eq!(s.steps_ahead(), (0, 0));
                assert_eq!((s.texture_set(), s.model_channel()), (0, 0));
                assert!(s.shared.lock().gpu.is_none());
                for (p, channels) in expected.iter().enumerate() {
                    for (k, want) in channels.iter().enumerate() {
                        assert_eq!(
                            &crate::project::read_png(&raster_install_path(&dir, p, k, id), 64, 64).unwrap(),
                            want
                        );
                    }
                }
            }
        }
        assert!(!s.set_model_texture(2, 0, expected[0][0].clone()));
        assert!(!s.set_model_texture(0, 5, expected[0][0].clone()));
        assert!(!s.set_model_texture(0, 1, vec![0; 4]));
        assert_eq!((s.edits(), s.edits_saved()), (revision, Some(revision)));
        s.stop_autosave();
        assert_raster_install_reopened(&dir, &expected, id);
        eprintln!(
            "NATIVE RAW PENDING MODEL INSTALL AUTOSAVE EXECUTED: six actual owners, no other edit or GPU, exact disk/reopen"
        );
    }

    #[test]
    fn raw_model_raster_imports_count_resident_gpu_owners_without_an_undo_step() {
        use std::time::{Duration, Instant};
        let s = CanvasSession::open_model(TWO_SETS.into(), "two.obj".into(), Vec::new(), "Resident imports".into(), 64)
            .unwrap();
        let id = super::base_layer();
        let mut expected: [[Vec<u8>; 3]; 2] =
            std::array::from_fn(|part| std::array::from_fn(|channel| raster_install_pattern(part, channel, 0)));
        for (part, channels) in expected.iter().enumerate() {
            for (channel, rgba) in channels.iter().enumerate() {
                assert!(s.set_model_texture(part as u32, channel as u32, rgba.clone()));
            }
        }
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE RAW RESIDENT MODEL INSTALL GPU");
        }
        frame(&s, 200);
        // Make Roughness, not Color, the resident session's active owner, and
        // give it real existing history whose custody the imports must retain.
        s.set_model_channel(1);
        frame(&s, 200);
        assert!(s.set_layer_opacity(id.0, 0.75, true));
        assert!(s.set_layer_opacity(id.0, 1.0, true));
        frame(&s, 200);
        assert!(s.info().can_undo);
        let dir = std::env::temp_dir().join(format!(
            "menrva-model-raw-resident-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::sync::Arc<CanvasSession>, std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                self.0.stop_autosave();
                let _ = std::fs::remove_dir_all(&self.1);
            }
        }
        let _cleanup = Cleanup(s.clone(), dir.clone());
        let path = dir.to_string_lossy().into_owned();
        s.save(path.clone()).unwrap();
        let kept = s.edits();
        assert_eq!(s.edits_saved(), Some(kept));

        // Inspect the actual six distinct Canvas identities and local
        // histories without changing the material set/channel being painted.
        let snapshot = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let gpu = st.gpu.as_ref().unwrap();
            let mut histories = Vec::new();
            let mut raw = Vec::new();
            for part in 0..2 {
                for channel in 0..3 {
                    let c = if (part, channel) == (scene.current, scene.channel) {
                        st.canvas.as_ref().unwrap()
                    } else if channel == 0 {
                        scene.sets[part].as_ref().unwrap().canvas.as_ref().unwrap()
                    } else {
                        scene.channels[part][channel - 1].as_ref().unwrap().canvas.as_ref().unwrap()
                    };
                    histories.push((c.id(), c.steps_made(), c.undo_step(), c.redo_step(), c.steps_ahead()));
                    raw.push(c.read_layer(gpu, id).unwrap());
                }
            }
            ((scene.current, scene.channel, scene.tile_chosen, st.doc.clone(), histories), raw)
        };
        let (owners, raw) = snapshot();
        assert_eq!((owners.0, owners.1), (0, 1));
        assert_eq!(owners.4.iter().map(|h| h.0).collect::<std::collections::HashSet<_>>().len(), 6);
        assert_eq!(raw, expected.iter().flatten().cloned().collect::<Vec<_>>());
        assert_raster_install_reopened(&dir, &expected, id);
        s.clone().keep_saved_since(path, Duration::from_millis(20), Duration::from_millis(5), kept);
        let mut revision = kept;
        for part in 0..2 {
            for channel in 0..3 {
                expected[part][channel] = raster_install_pattern(part, channel, 2);
                assert!(s.set_model_texture(part as u32, channel as u32, expected[part][channel].clone()));
                revision += 1;
                // A queued Put has no EndStroke or recorded undo step;
                // revision must be visible even before it is rendered.
                assert_eq!(s.edits(), revision);
                frame(&s, 200);
                assert_eq!(s.edits(), revision, "render must not invent an undo step for the import");
                let (now, raw) = snapshot();
                assert_eq!(now, owners);
                assert_eq!(raw, expected.iter().flatten().cloned().collect::<Vec<_>>());
            }
        }
        let until = Instant::now() + Duration::from_secs(20);
        while s.edits_saved() != Some(revision) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(s.edits_saved(), Some(revision));
        s.stop_autosave();
        assert_eq!(snapshot().0, owners, "save's temporary Color visit must not change the active raster history");
        assert_raster_install_reopened(&dir, &expected, id);
        assert_eq!(s.shared.lock().gpu.as_ref().unwrap().errors(), 0);
        eprintln!(
            "NATIVE RAW RESIDENT MODEL INSTALL AUTOSAVE EXECUTED: exact six resident owners, histories, queued revisions and disk/reopen"
        );
    }

    /// The model maps are allowed to change after publication. Exercise the same
    /// actual storage path used by explicit and idle saves, with no GPU dependency.
    #[test]
    fn actual_replaced_surface_maps_save_retry_and_reopen_exact_owners() {
        use std::path::PathBuf;
        let two = CUBE.replacen("f 1/1", "usemtl first\nf 1/1", 1).replacen("f 1/1 2/2", "usemtl second\nf 1/1 2/2", 1);
        let s = CanvasSession::open_model(two.into_bytes(), "two.obj".into(), Vec::new(), "Maps".into(), 64).unwrap();
        assert_eq!(s.model_info().unwrap().texture_sets, ["first", "second"]);
        let pattern = |part, kind, version: usize| -> Vec<u8> {
            (0..64 * 64)
                .flat_map(|i| {
                    let v = (i * 7 + part * 53 + kind * 29 + version * 31) % 256;
                    if kind == 0 {
                        [(96 + v % 63) as u8, (96 + (i * 3 + part * 41 + version * 19) % 63) as u8, 255, 255]
                    } else {
                        [v as u8, v as u8, v as u8, 255]
                    }
                })
                .collect()
        };
        let old: [[Vec<u8>; 2]; 2] = std::array::from_fn(|part| std::array::from_fn(|kind| pattern(part, kind, 0)));
        let next: [Vec<u8>; 2] = std::array::from_fn(|kind| pattern(0, kind, 1));
        for (part, maps) in old.iter().enumerate() {
            for (kind, rgba) in maps.iter().enumerate() {
                assert!(s.set_model_texture(part as u32, (kind + 3) as u32, rgba.clone()));
            }
        }
        let base = s.shared.lock().doc.current();
        s.pick_submesh(1);
        s.set_model_channel(1);
        assert!(s.shared.lock().canvas.is_none(), "storage regression is independent of GPU availability");
        let dir = std::env::temp_dir().join(format!(
            "menrva-replaced-surface-maps-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let path = dir.to_string_lossy().into_owned();
        let map_path = |part, kind| dir.join("maps").join(format!("{part}-{}.png", super::MAP_FILES[kind]));
        let read = |part, kind| crate::project::read_png(&map_path(part, kind), 64, 64).unwrap();
        s.save(path.clone()).unwrap();
        for (part, maps) in old.iter().enumerate() {
            for (kind, want) in maps.iter().enumerate() {
                assert_eq!(&read(part, kind), want);
            }
        }
        drop(s);

        // The unrelated map has a valid, distinguishable original PNG encoding;
        // reopening it and saving other maps must not discard its ancillary data.
        let original_other = std::fs::read(map_path(1, 0)).unwrap();
        let mut marked = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut marked, 64, 64);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.add_text_chunk("Comment".to_owned(), "retain this exact untouched map".to_owned()).unwrap();
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&old[1][0]).unwrap();
            writer.finish().unwrap();
        }
        assert_ne!(marked, original_other);
        std::fs::write(map_path(1, 0), &marked).unwrap();
        assert_eq!(read(1, 0), old[1][0]);
        let old_other_occlusion = std::fs::read(map_path(1, 1)).unwrap();
        let old_active_color = std::fs::read(crate::project::layer_path(&dir, base)).unwrap();
        let other_color_path = dir.join("sets/0").join(format!("{}.png", base.0));
        let old_waiting_color = std::fs::read(&other_color_path).unwrap();
        let old_active_roughness_path = dir.join("sets/1/c1").join(format!("{}.png", base.0));
        let old_active_roughness = std::fs::read(&old_active_roughness_path).unwrap();

        let again = CanvasSession::open(path.clone()).unwrap();
        assert_eq!(again.texture_set(), 1);
        assert_eq!(again.active_submeshes(), [1]);
        again.set_model_channel(1);
        let before_edits = again.edits();
        let steps = again.steps_ahead();
        let previous = again.edits_saved();
        let old_receipts = again.shared.lock().scene.as_ref().unwrap().opened_surface_map_receipts();
        // Identical reassignment is not a new map owner and must retain its source file.
        assert!(again.set_model_texture(1, 3, old[1][0].clone()));
        assert!(!again.set_model_texture(1, 3, vec![0; 4]));
        assert!(!again.set_model_texture(1, 5, old[1][0].clone()));
        assert_eq!(again.edits(), before_edits);
        let same = again.shared.lock().scene.as_ref().unwrap().opened_surface_map_receipts();
        assert!(std::sync::Weak::ptr_eq(&old_receipts[&(1, "normal")], &same[&(1, "normal")]));
        // Both new maps belong to a waiting part, not the one currently painted.
        for (kind, rgba) in next.iter().enumerate() {
            assert_ne!(rgba, &old[0][kind]);
            assert!(again.set_model_texture(0, (kind + 3) as u32, rgba.clone()));
        }
        assert_eq!(again.edits(), before_edits + 2, "map edits are visible to autosave");
        assert_eq!(again.steps_ahead(), steps, "map replacement is not an undo step");
        assert!(old_receipts[&(0, "normal")].upgrade().is_none());
        assert!(old_receipts[&(0, "occlusion")].upgrade().is_none(), "old pixel buffers are not retained by receipts");

        // Actual partial write: the new normal map's atomic rename succeeds, the
        // following occlusion map's fails against this directory. Restore only the
        // fixture's real destination and retry without any new artwork edit.
        let old_occlusion = dir.join("fixture-held-occlusion.png");
        std::fs::rename(map_path(0, 1), &old_occlusion).unwrap();
        std::fs::create_dir(map_path(0, 1)).unwrap();
        assert!(again.save(path.clone()).is_err());
        assert_eq!(read(0, 0), next[0], "first actual map write succeeded");
        assert!(map_path(0, 1).is_dir());
        assert_eq!(crate::project::read_png(&old_occlusion, 64, 64).unwrap(), old[0][1]);
        assert_eq!(again.edits_saved(), previous);
        assert_eq!((again.texture_set(), again.model_channel()), (1, 1));
        assert_eq!(again.steps_ahead(), steps);
        std::fs::remove_dir(map_path(0, 1)).unwrap();
        std::fs::rename(&old_occlusion, map_path(0, 1)).unwrap();
        let normal_bytes = std::fs::read(map_path(0, 0)).unwrap();
        assert!(again.save_if_idle(path.clone()).unwrap());
        assert_eq!(again.edits_saved(), Some(before_edits + 2));
        assert_eq!(again.steps_ahead(), steps);
        assert_eq!((again.texture_set(), again.model_channel()), (1, 1));
        assert_eq!(std::fs::read(map_path(0, 0)).unwrap(), normal_bytes);
        assert_eq!(read(0, 0), next[0]);
        assert_eq!(read(0, 1), next[1]);
        assert_eq!(std::fs::read(map_path(1, 0)).unwrap(), marked);
        assert_eq!(std::fs::read(map_path(1, 1)).unwrap(), old_other_occlusion);
        assert_eq!(std::fs::read(crate::project::layer_path(&dir, base)).unwrap(), old_active_color);
        assert_eq!(std::fs::read(&other_color_path).unwrap(), old_waiting_color);
        assert_eq!(std::fs::read(&old_active_roughness_path).unwrap(), old_active_roughness);
        // A different existing destination cannot inherit the previous folder's
        // exact-owner receipt, even if an older map already occupies that path.
        let copy = dir.join("fixture-copy");
        std::fs::create_dir_all(copy.join("maps")).unwrap();
        crate::project::write_png(&copy.join("maps/0-normal.png"), 64, 64, &old[0][0], &[]).unwrap();
        again.save(copy.to_string_lossy().into_owned()).unwrap();
        assert_eq!(crate::project::read_png(&copy.join("maps/0-normal.png"), 64, 64).unwrap(), next[0]);
        assert_eq!(crate::project::read_png(&copy.join("maps/0-occlusion.png"), 64, 64).unwrap(), next[1]);
        assert_eq!(std::fs::read(map_path(1, 0)).unwrap(), marked, "the original untouched PNG remains exact");
        drop(again);

        let reopened = CanvasSession::open(path).unwrap();
        assert_eq!((reopened.texture_set(), reopened.model_channel()), (1, 0));
        assert_eq!(reopened.active_submeshes(), [1]);
        let st = reopened.shared.lock();
        let maps = &st.scene.as_ref().unwrap().surface_maps;
        for (part, pair) in maps.iter().enumerate() {
            for (kind, map) in pair.iter().enumerate() {
                let want = if part == 0 { &next[kind] } else { &old[part][kind] };
                assert_eq!(map.as_deref(), Some(want), "actual reopened raw map {part}/{kind}");
            }
        }
    }

    #[test]
    fn actual_normal_map_study_import_owner_stale_receipt_and_saved_bytes() {
        use super::ModelNormalMapStudyError as Error;
        use menrva_engine::mesh::normal_diagnostic;
        use sha2::{Digest, Sha256};
        use std::sync::Arc;
        let flat = CanvasSession::new(32, 32);
        assert!(matches!(flat.model_normal_map_study(), Err(Error::NoModel)));
        let obj = format!("mtllib cube.mtl\nusemtl Front\n{}", CUBE.replacen("f 5/1", "usemtl Back\nf 5/1", 1));
        let source =
            [128u8, 128, 255, 255, 127, 128, 127, 255, 255, 128, 128, 255, 127, 127, 0, 255].repeat(64 * 64 / 4);
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, 64, 64);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&source).unwrap();
        writer.finish().unwrap();
        let files = vec![
            ModelFile {
                name: "cube.mtl".into(),
                bytes: b"newmtl Front\nmap_tangentSpaceNormal normal.png\nnewmtl Back\n".to_vec(),
            },
            ModelFile { name: "normal.png".into(), bytes: png },
        ];
        let s = CanvasSession::open_model(obj.into_bytes(), "cube.obj".into(), files, "Normals".into(), 64).unwrap();
        assert_eq!(s.model_info().unwrap().texture_sets, ["Front", "Back"]);
        assert!(matches!(s.model_normal_map_study(), Err(Error::NoMap)));
        assert_eq!(s.load_model_textures(), 1);
        // Can analyze the actual imported texture before there is any GPU.
        let owner = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let source = scene.surface_maps[scene.current][0].as_ref().unwrap();
            (
                st.revision,
                scene.current,
                scene.channel,
                st.color,
                st.doc.layer_panel_choices(),
                Arc::as_ptr(source) as usize,
                Arc::strong_count(source),
                st.canvas.as_ref().map(|c| (c.id(), c.steps_made(), c.undo_step(), c.redo_step())),
            )
        };
        let before = owner();
        let first = s.model_normal_map_study().unwrap();
        assert_eq!(owner(), before, "no strong copy or state edit from the report");
        assert!(s.model_normal_map_study_is_current(&first));
        assert_eq!(first.texture_set, 0);
        let expected_digest: [u8; 32] = Sha256::digest(&source).into();
        assert_eq!(first.report.raw_sha256, expected_digest);
        assert_eq!(first.report.raw_sha256_hex(), "4af74800effc4833f54a2be63f2a600cf5b2d1e88261c22b8f19870df182a08f");
        assert_eq!((first.report.zero_direction_texels, first.report.negative_z_texels), (1024, 1024));
        assert_eq!(first.report.nonopaque_alpha_texels, 0);
        assert_eq!(first.report.angles.as_ref().unwrap().valid_samples, 3072);

        // Redundant assignment keeps the exact owner; replacing one byte
        // invalidates it, even before any frame publishes the new map.
        assert!(s.set_model_texture(0, 3, source.clone()));
        assert!(s.model_normal_map_study_is_current(&first));
        assert_eq!(owner(), before);
        let mut changed = source;
        changed[3] = 0;
        assert!(s.set_model_texture(0, 3, changed.clone()));
        assert!(!s.model_normal_map_study_is_current(&first));
        assert!(first.owner.upgrade().is_none(), "the report must not keep a replaced map alive");
        let changed_report = s.model_normal_map_study().unwrap();
        assert_ne!(changed_report.report.raw_sha256, first.report.raw_sha256);
        assert_eq!(
            changed_report.report.raw_sha256_hex(),
            "2db1c532e69ce46e72b390438eb9c72ec69806c089657377bcfac879d31814f7"
        );
        assert_eq!(changed_report.report.zero_alpha_texels, 1);
        assert_eq!(changed_report.report.angles, first.report.angles, "shader ignores alpha at this data owner");

        let other = [255u8, 128, 128, 43].repeat(64 * 64);
        assert!(s.set_model_texture(1, 3, other.clone()));
        s.choose_texture_set(1);
        assert!(!s.model_normal_map_study_is_current(&changed_report));
        let back = s.model_normal_map_study().unwrap();
        assert_eq!(back.texture_set, 1);
        assert_eq!(back.report.nonopaque_alpha_texels, 4096);
        assert_eq!(back.report, normal_diagnostic::analyze(64, &other).unwrap());
        s.choose_texture_set(0);
        assert!(s.model_normal_map_study_is_current(&changed_report));
        assert!(!s.model_normal_map_study_is_current(&back));

        assert!(s.set_model_texture(0, 0, [30u8, 60, 90, 255].repeat(64 * 64)));
        assert!(s.set_model_texture(0, 1, [120u8, 120, 120, 255].repeat(64 * 64)));
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE NORMAL MAP STUDY GPU (actual imported map and owner controls passed)");
        }
        frame(&s, 200);
        s.set_model_channel(1);
        let pre = s.model_pixels().unwrap();
        let before = owner();
        let read = s.model_normal_map_study().unwrap();
        assert_eq!(read.report, changed_report.report);
        assert_eq!(owner(), before);
        let after = s.model_pixels().unwrap();
        assert_eq!(after.pixels, pre.pixels);
        assert_eq!(after.maps, pre.maps);
        assert_eq!(after.maps[0][0].as_deref(), Some(&changed));
        assert_eq!(after.maps[1][0].as_deref(), Some(&other));

        let dir = std::env::temp_dir().join(format!(
            "menrva-normal-map-study-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let saved = dir.join("saved").to_string_lossy().into_owned();
        s.save(saved.clone()).unwrap();
        let reopened = CanvasSession::open(saved).unwrap();
        assert!(!reopened.model_normal_map_study_is_current(&read));
        let reopened_report = reopened.model_normal_map_study().unwrap();
        assert_eq!(reopened_report.report, read.report);
        assert_eq!(reopened_report.texture_set, 0);
        reopened.choose_texture_set(1);
        assert_eq!(reopened.model_normal_map_study().unwrap().report, back.report);
        eprintln!("ACTUAL NORMAL MAP STUDY NATIVE EXECUTED: imported bytes, owner identity, selected set, saved maps");
    }

    const SURFACE_PICTURE_FLAT: [u8; 4] = [128, 128, 255, 255];
    const SURFACE_PICTURE_LEAN: [u8; 4] = [253, 128, 150, 255];
    const SURFACE_PICTURE_OPEN: [u8; 4] = [255; 4];
    const SURFACE_PICTURE_SHADE: [u8; 4] = [0, 0, 0, 255];

    /// An actually painted Roughness owner, with a front-facing UV plane,
    /// a neutral environment and a frontal direct light. Neither map is paint.
    fn surface_picture_session() -> Option<std::sync::Arc<CanvasSession>> {
        let obj = b"v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\n\
                    vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvn 0 0 1\nusemtl Panel\nf 1/1/1 2/2/1 3/3/1 4/4/1\n";
        let s = CanvasSession::open_model(obj.to_vec(), "plane.obj".into(), Vec::new(), "Surface".into(), 64).unwrap();
        assert!(s.set_model_texture(0, 0, [182u8, 120, 65, 255].repeat(64 * 64)));
        assert!(s.set_model_texture(0, 1, [95u8, 95, 95, 255].repeat(64 * 64)));
        assert!(s.set_model_texture(0, 2, [0u8, 0, 0, 255].repeat(64 * 64)));
        assert!(s.set_model_texture(0, 3, SURFACE_PICTURE_FLAT.repeat(64 * 64)));
        assert!(s.set_model_texture(0, 4, SURFACE_PICTURE_OPEN.repeat(64 * 64)));
        if !shown(&s) {
            return None;
        }
        s.set_model_lights(vec![super::ModelLight {
            x: 0.0,
            y: 0.0,
            z: 4.0,
            hue: 0.0,
            saturation: 0.0,
            intensity: 0.6,
        }]);
        frame(&s, 200);
        s.choose_channel_tile(1);
        frame(&s, 200);
        s.set_color(1.0, 1.0, 1.0);
        dab(&s);
        assert_eq!((s.texture_set(), s.model_channel()), (0, 1));
        assert!(s.info().can_undo);
        assert_eq!(s.submesh_at(100.0, 100.0), Some(0));
        Some(s)
    }

    // An independent renderer read after an ordinary scene frame. Do not use the
    // picture under test as the oracle (including a previously cached loupe).
    fn drawn_surface_picture(s: &CanvasSession, side: u32) -> Vec<u8> {
        frame(s, 200);
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let gpu = st.gpu.as_ref().unwrap();
        let [r, g, b] = crate::SURROUND;
        st.scene
            .as_mut()
            .unwrap()
            .view
            .as_mut()
            .unwrap()
            .picture(gpu, side, side, [f64::from(r), f64::from(g), f64::from(b), 1.0])
            .unwrap()
    }

    #[test]
    fn actual_model_loupe_surface_maps_are_current_before_frame_and_cache_reuses_exact_picture() {
        let Some(s) = surface_picture_session() else {
            return eprintln!("SKIPPED NATIVE SURFACE MAP LOUPE GPU");
        };
        let paint = s.model_pixels().unwrap().pixels;
        frame(&s, 200);
        let owner = || {
            let st = s.shared.lock();
            assert!(st.frame_thread.is_none() && st.lapse_wanted.is_none());
            let scene = st.scene.as_ref().unwrap();
            let canvas = st.canvas.as_ref().unwrap();
            (
                scene.current,
                scene.channel,
                scene.tile_chosen,
                scene.look.clone(),
                scene.orbit().unwrap(),
                st.doc.clone(),
                st.color,
                canvas.id(),
                (canvas.steps_made(), canvas.undo_step(), canvas.redo_step()),
            )
        };
        let before = owner();
        let side = 13;
        let pick = || {
            let p = s.pick(100.0, 100.0, side).unwrap();
            assert!(p.rgb.is_some() && !p.from_layer);
            assert_eq!(owner(), before);
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let seen = scene.seen.as_ref().unwrap();
            assert!(scene.surface_shown, "the exact current surface owners must reach the picture");
            assert_eq!((seen.revision, seen.size, seen.orbit), (st.revision, (200, 200), scene.orbit().unwrap()));
            (p, seen.pixels.as_ptr() as usize, seen.revision)
        };
        let initial = pick();
        let mut previous = initial.clone();
        for (channel, value) in [(3, SURFACE_PICTURE_LEAN), (4, SURFACE_PICTURE_SHADE)] {
            let raw = value.repeat(64 * 64);
            assert!(s.set_model_texture(0, channel, raw.clone()));
            {
                let st = s.shared.lock();
                let scene = st.scene.as_ref().unwrap();
                assert!(!scene.surface_shown, "replacement awaits the first picture, without a window frame");
                assert_eq!(scene.surface_maps[0][channel as usize - 3].as_deref(), Some(&raw));
            }
            let current = pick(); // first actual loupe capture, before any normal draw
            assert_eq!(current.0.rgb, initial.0.rgb, "the selected paint channel, not shaded RGB, is picked");
            assert_ne!(current.0.pixels, previous.0.pixels, "each authored map changes the shown shading");
            assert_ne!(current.1, previous.1);
            assert_ne!(current.2, previous.2);

            let direct = drawn_surface_picture(&s, 200);
            {
                let st = s.shared.lock();
                let scene = st.scene.as_ref().unwrap();
                assert_eq!(scene.seen.as_ref().unwrap().pixels, direct);
                assert_eq!(current.0.pixels, super::window_round(&direct, (200, 200), (100.0, 100.0), side));
            }
            assert!(s.set_model_texture(0, channel, raw)); // exact redundant map assignment
            let repeated = pick();
            assert_eq!((repeated.1, repeated.2), (current.1, current.2), "no new picture for a matching owner");
            assert_eq!(repeated.0.pixels, current.0.pixels);
            previous = current;
        }
        assert_eq!(s.model_pixels().unwrap().pixels, paint);
        assert_eq!(owner(), before);
        eprintln!(
            "ACTUAL MODEL LOUPE SURFACES NATIVE EXECUTED: normal and occlusion before frame, cache, paint custody"
        );
    }

    #[test]
    fn actual_model_save_surface_maps_and_thumbnail_agree_before_frame() {
        let Some(s) = surface_picture_session() else {
            return eprintln!("SKIPPED NATIVE SURFACE MAP SAVE GPU");
        };
        let paint = s.model_pixels().unwrap().pixels;
        frame(&s, 200);
        let owner = || {
            let st = s.shared.lock();
            assert!(st.frame_thread.is_none() && st.lapse_wanted.is_none());
            let scene = st.scene.as_ref().unwrap();
            let canvas = st.canvas.as_ref().unwrap();
            (
                scene.current,
                scene.channel,
                scene.tile_chosen,
                scene.look.clone(),
                scene.orbit().unwrap(),
                st.doc.clone(),
                st.color,
                canvas.id(),
                (canvas.steps_made(), canvas.undo_step(), canvas.redo_step()),
            )
        };
        let before = owner();
        let dir = std::env::temp_dir().join(format!(
            "menrva-surface-save-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let path = dir.to_string_lossy().into_owned();
        let side = super::THUMBNAIL_SIDE;
        let capture = || {
            s.save(path.clone()).unwrap();
            assert_eq!(owner(), before);
            assert!(s.shared.lock().scene.as_ref().unwrap().surface_shown);
            crate::project::read_png(&dir.join("thumbnail.png"), side, side).unwrap()
        };
        let drawn = || {
            let picture = drawn_surface_picture(&s, side);
            crate::project::thumbnail(&picture, side, side, side).2
        };
        let map_path = |kind: usize| dir.join("maps").join(format!("0-{}.png", super::MAP_FILES[kind]));
        let mut previous = capture();
        assert_eq!(previous, drawn());

        for (kind, value) in [(0usize, SURFACE_PICTURE_LEAN), (1, SURFACE_PICTURE_SHADE)] {
            let raw = value.repeat(64 * 64);
            let untouched = std::fs::read(map_path(1 - kind)).unwrap();
            assert!(s.set_model_texture(0, (kind + 3) as u32, raw.clone()));
            assert!(!s.shared.lock().scene.as_ref().unwrap().surface_shown);
            let current = capture(); // no intervening frame or loupe
            assert_eq!(crate::project::read_png(&map_path(kind), 64, 64).unwrap(), raw);
            assert_eq!(std::fs::read(map_path(1 - kind)).unwrap(), untouched, "untouched map file remains exact");
            assert_ne!(current, previous, "the written picture must reflect the newly saved surface map");
            assert_eq!(current, drawn(), "saved thumbnail must match the actual renderer after the ordinary frame");
            previous = current;
        }
        assert_eq!(s.model_pixels().unwrap().pixels, paint);
        assert_eq!(owner(), before);
        let opened = CanvasSession::open(path).unwrap();
        let st = opened.shared.lock();
        let maps = &st.scene.as_ref().unwrap().surface_maps;
        assert_eq!(maps[0][0].as_deref(), Some(&SURFACE_PICTURE_LEAN.repeat(64 * 64)));
        assert_eq!(maps[0][1].as_deref(), Some(&SURFACE_PICTURE_SHADE.repeat(64 * 64)));
        eprintln!(
            "ACTUAL MODEL SAVED SURFACES NATIVE EXECUTED: both raw maps, thumbnail, unchanged paint and other file"
        );
    }

    #[test]
    fn actual_model_surface_picture_routes_keep_pending_maps_without_a_view() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Surface".into(), 64).unwrap();
        assert!(s.set_model_texture(0, 3, SURFACE_PICTURE_LEAN.repeat(64 * 64)));
        assert!(s.set_model_texture(0, 4, SURFACE_PICTURE_SHADE.repeat(64 * 64)));
        let turntable = super::Turntable { swing: false, seconds: 1.0, zoom: 0.0, ease: 0.0, environment: false };
        assert!(s.model_picture(false).is_err());
        assert!(s.model_turntable_picture(0, 8, turntable, 100, 100, false).is_none());
        assert!(s.submesh_thumbnail(0, 64).is_none());
        let st = s.shared.lock();
        let scene = st.scene.as_ref().unwrap();
        assert!(scene.view.is_none() && !scene.surface_shown);
        assert_eq!(scene.surface_maps[0][0].as_deref(), Some(&SURFACE_PICTURE_LEAN.repeat(64 * 64)));
        assert_eq!(scene.surface_maps[0][1].as_deref(), Some(&SURFACE_PICTURE_SHADE.repeat(64 * 64)));
    }

    #[test]
    fn actual_surface_map_pending_receipt_retries_after_unhealthy_upload_observation() {
        use std::sync::Arc;
        let Some(s) = surface_picture_session() else {
            return eprintln!("SKIPPED NATIVE SURFACE UPLOAD HEALTH GPU");
        };
        frame(&s, 200);
        let gpu = s.shared.lock().gpu.as_ref().unwrap().clone();
        let owner = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let canvas = st.canvas.as_ref().unwrap();
            (
                scene.current,
                scene.channel,
                scene.tile_chosen,
                st.doc.clone(),
                st.color,
                canvas.id(),
                (canvas.steps_made(), canvas.undo_step(), canvas.redo_step()),
            )
        };
        let held_owner = owner();
        let held_paint = s.model_pixels().unwrap().pixels;
        let picture = || s.model_picture(true).unwrap().2;
        let before = picture();
        let work = || s.shared.lock().scene.as_ref().unwrap().surface_upload_work;
        let initial = work();
        let pending = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            assert!(!scene.surface_shown);
            assert!(scene.surface_uploaded.is_empty(), "no map identity may be certified after an unhealthy attempt");
        };
        let current = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            assert!(scene.surface_shown);
            assert_eq!(scene.surface_maps.len(), 1);
            assert_eq!(scene.surface_uploaded.len(), 1);
            for (map, receipt) in scene.surface_maps[0].iter().zip(&scene.surface_uploaded[0]) {
                assert!(Arc::ptr_eq(map.as_ref().unwrap(), &receipt.as_ref().unwrap().upgrade().unwrap()));
            }
        };
        let retry = || {
            s.shared.lock().scene.as_mut().unwrap().tell_view_surface_maps(&gpu);
        };
        let post_unhealthy = || {
            // Inject only the two health observations; the actual native map
            // upload/setter is unchanged and executes on this real healthy GPU.
            // No claim to have induced or repaired a physical device fault.
            let mut checks = 0;
            s.shared.lock().scene.as_mut().unwrap().tell_view_surface_maps_with_health(&gpu, || {
                checks += 1;
                checks == 1
            });
            assert_eq!(checks, 2);
            pending();
        };
        current();
        let lean = SURFACE_PICTURE_LEAN.repeat(64 * 64);
        assert!(s.set_model_texture(0, 3, lean.clone()));
        let revision = s.edits();
        {
            let mut checks = 0;
            s.shared.lock().scene.as_mut().unwrap().tell_view_surface_maps_with_health(&gpu, || {
                checks += 1;
                false
            });
            assert_eq!(checks, 1, "already-known unavailable GPU needs no upload");
        }
        pending();
        assert_eq!(work(), initial, "no allocations or binding work before valid GPU admission");
        post_unhealthy();
        let abandoned = (initial.0 + 2, initial.1 + 2);
        assert_eq!(work(), abandoned, "both actual uploads occurred, but neither is certified");
        // No edit, no new view, no clearing the receipt in the test: the next
        // ordinary healthy invocation must retry solely because the prior
        // attempt did not consume the pending marker.
        retry();
        let recovered = (abandoned.0 + 2, abandoned.1 + 2);
        assert_eq!(work(), recovered);
        current();
        assert_eq!(s.edits(), revision);
        let after_normal = picture();
        assert_ne!(after_normal, before);
        assert_eq!(picture(), after_normal);
        assert_eq!(work(), recovered, "idle current view remains allocation-free");

        // A healthy-start, unhealthy-end attempt whose previous receipt was
        // current only uploads the changed owner before refusing all its
        // receipts. A subsequent actual new authored raw owner must be the
        // one published when the full retry is admitted.
        let shade = SURFACE_PICTURE_SHADE.repeat(64 * 64);
        assert!(s.set_model_texture(0, 4, shade.clone()));
        post_unhealthy();
        let failed = (recovered.0 + 1, recovered.1 + 1);
        assert_eq!(work(), failed);
        let flat = SURFACE_PICTURE_FLAT.repeat(64 * 64);
        assert!(s.set_model_texture(0, 3, flat.clone()));
        let before_retry = s.edits();
        retry();
        let final_work = (failed.0 + 2, failed.1 + 2);
        assert_eq!(work(), final_work);
        assert_eq!(s.edits(), before_retry);
        current();
        {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            assert_eq!(scene.surface_maps[0][0].as_deref(), Some(&flat));
            assert_eq!(scene.surface_maps[0][1].as_deref(), Some(&shade));
        }
        let after_retry = picture();
        assert_ne!(after_retry, before);
        // Same actual native renderer with its former first-bind policy as
        // independent full-upload picture comparator; no synthetic picture.
        {
            let mut st = s.shared.lock();
            let scene = st.scene.as_mut().unwrap();
            scene.surface_uploaded.clear();
            scene.surface_shown = false;
        }
        assert_eq!(picture(), after_retry);
        assert_eq!(work(), (final_work.0 + 2, final_work.1 + 2));
        current();
        assert_eq!(owner(), held_owner);
        assert_eq!(s.model_pixels().unwrap().pixels, held_paint);
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn actual_model_surface_map_uploads_retain_unchanged_owners_and_exact_direct_pictures() {
        use std::sync::{Arc, Weak};
        let s = CanvasSession::open_model(TWO_SETS.into(), "two.obj".into(), Vec::new(), "Maps".into(), 64).unwrap();
        for (part, rgb) in [(0, [182u8, 120, 65, 255]), (1, [34, 145, 200, 255])] {
            assert!(s.set_model_texture(part, 0, rgb.repeat(64 * 64)));
            assert!(s.set_model_texture(part, 1, [95u8, 95, 95, 255].repeat(64 * 64)));
            assert!(s.set_model_texture(part, 2, [0u8, 0, 0, 255].repeat(64 * 64)));
            assert!(s.set_model_texture(part, 3, SURFACE_PICTURE_FLAT.repeat(64 * 64)));
        }
        assert!(s.set_model_texture(0, 4, SURFACE_PICTURE_OPEN.repeat(64 * 64)));
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE SURFACE UPLOAD IDENTITY GPU");
        }
        let gpu = s.shared.lock().gpu.as_ref().unwrap().clone();
        let _ = gpu.note_textures(true);
        let made = || {
            let maps: Vec<_> =
                gpu.note_textures(true).into_iter().filter(|(label, _)| label == "mesh surface map").collect();
            assert!(maps.iter().all(|(_, bytes)| *bytes == 64 * 64 * 4));
            maps.len()
        };
        s.set_model_lights(vec![super::ModelLight {
            x: 0.0,
            y: 0.0,
            z: 4.0,
            hue: 0.0,
            saturation: 0.0,
            intensity: 0.6,
        }]);
        frame(&s, 200);
        s.choose_channel_tile(1);
        frame(&s, 200);
        let before_paint = s.model_pixels().unwrap().pixels;
        s.set_color(1.0, 1.0, 1.0);
        pen_across(&s, 55.0, 80.0, 100.0, 0.0);
        let paint = s.model_pixels().unwrap().pixels;
        assert_ne!(before_paint, paint, "real painted Roughness owner");
        frame(&s, 200);
        let owner = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let canvas = st.canvas.as_ref().unwrap();
            assert!(st.frame_thread.is_none() && st.lapse_wanted.is_none());
            (
                scene.current,
                scene.channel,
                scene.tile_chosen,
                scene.look.clone(),
                st.doc.clone(),
                st.color,
                canvas.id(),
                (canvas.steps_made(), canvas.undo_step(), canvas.redo_step()),
            )
        };
        let before = owner();
        let work = || s.shared.lock().scene.as_ref().unwrap().surface_upload_work;
        let receipts = || s.shared.lock().scene.as_ref().unwrap().surface_uploaded.clone();
        let revision = || s.shared.lock().revision;
        let picture = || {
            let (w, h, rgba) = s.model_picture(true).unwrap();
            assert_eq!((w, h, rgba.len()), (200, 200, 200 * 200 * 4));
            assert!(rgba.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
            assert!(rgba.as_chunks::<4>().0.iter().any(|p| p[3] == 0));
            rgba
        };
        let check_current = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            assert!(scene.surface_shown);
            assert_eq!(scene.surface_uploaded.len(), scene.surface_maps.len());
            for (maps, kept) in scene.surface_maps.iter().zip(&scene.surface_uploaded) {
                for (map, receipt) in maps.iter().zip(kept) {
                    match (map, receipt) {
                        (Some(map), Some(receipt)) => assert!(Arc::ptr_eq(map, &receipt.upgrade().unwrap())),
                        (None, None) => (),
                        _ => panic!("actual map and installed receipt disagree"),
                    }
                }
            }
        };
        let same_receipt = |old: &Option<Weak<Vec<u8>>>, new: &Option<Weak<Vec<u8>>>| match (old, new) {
            (None, None) => true,
            (Some(old), Some(new)) => old.ptr_eq(new),
            _ => false,
        };
        // Force the former all-slot upload on this same actual renderer, not
        // a mock picture. An empty receipt vector is exactly its first-bind
        // policy, so each call really recreates all current map textures.
        let former_picture = || {
            let mut st = s.shared.lock();
            let scene = st.scene.as_mut().unwrap();
            scene.surface_uploaded.clear();
            scene.surface_shown = false;
            drop(st);
            picture()
        };

        assert_eq!(work(), (4, 3));
        assert_eq!(made(), 3);
        let initial = picture();
        check_current();
        let old_receipts = receipts();
        let initial_revision = revision();
        assert!(!s.set_model_texture(2, 3, SURFACE_PICTURE_LEAN.repeat(64 * 64)));
        assert!(!s.set_model_texture(0, 4, vec![0; 4]));
        assert_eq!((work(), revision()), ((4, 3), initial_revision));

        assert!(s.set_model_texture(0, 3, SURFACE_PICTURE_LEAN.repeat(64 * 64)));
        assert_eq!(revision(), initial_revision + 1);
        assert!(!s.shared.lock().scene.as_ref().unwrap().surface_shown);
        assert!(
            old_receipts[0][0].as_ref().unwrap().upgrade().is_none(),
            "weak receipt does not pin the replaced source"
        );
        assert!(s.submesh_thumbnail(u32::MAX, 64).unwrap().rgba.iter().all(|&v| v == 0));
        assert_eq!(work(), (4, 3), "invalid row must not consume pending upload");
        assert_eq!(made(), 0);
        let normal = picture();
        assert_ne!(normal, initial);
        assert_eq!(work(), (5, 4));
        assert_eq!(made(), 1);
        let current = receipts();
        assert!(!same_receipt(&old_receipts[0][0], &current[0][0]));
        for (part, channel) in [(0, 1), (1, 0), (1, 1)] {
            assert!(same_receipt(&old_receipts[part][channel], &current[part][channel]));
        }
        check_current();
        assert_eq!(normal, former_picture(), "full native picture after one map versus former full upload");
        assert_eq!(work(), (9, 7));
        assert_eq!(made(), 3);
        check_current();
        let after_normal = revision();
        assert!(s.set_model_texture(0, 3, SURFACE_PICTURE_LEAN.repeat(64 * 64)));
        assert_eq!(picture(), normal);
        assert_eq!((work(), revision()), ((9, 7), after_normal), "equal bytes are still the exact same owner");
        assert!(same_receipt(&current[0][0], &receipts()[0][0]));
        assert_eq!(made(), 0);

        // A previously absent map on the other part, then two distinct
        // replacements before a picture, enter only their real owners.
        assert!(s.set_model_texture(1, 4, SURFACE_PICTURE_SHADE.repeat(64 * 64)));
        let occluded = picture();
        assert_ne!(occluded, normal);
        assert_eq!(work(), (10, 8));
        assert_eq!(made(), 1);
        check_current();
        assert_eq!(occluded, former_picture());
        assert_eq!(work(), (14, 12));
        assert_eq!(made(), 4);
        assert!(s.set_model_texture(0, 4, SURFACE_PICTURE_SHADE.repeat(64 * 64)));
        assert!(s.set_model_texture(1, 3, SURFACE_PICTURE_LEAN.repeat(64 * 64)));
        let both = picture();
        assert_ne!(both, occluded);
        assert_eq!(work(), (16, 14));
        assert_eq!(made(), 2);
        check_current();
        assert_eq!(both, former_picture());
        assert_eq!(work(), (20, 18));
        assert_eq!(made(), 4);
        check_current();
        assert_eq!(revision(), initial_revision + 4);
        {
            let st = s.shared.lock();
            let maps = &st.scene.as_ref().unwrap().surface_maps;
            for part in maps {
                assert_eq!(part[0].as_deref(), Some(&SURFACE_PICTURE_LEAN.repeat(64 * 64)));
                assert_eq!(part[1].as_deref(), Some(&SURFACE_PICTURE_SHADE.repeat(64 * 64)));
            }
        }
        assert_eq!(owner(), before);
        assert_eq!(s.model_pixels().unwrap().pixels, paint);

        // A real new MeshView cannot inherit old GPU binding receipts, even
        // though all four immutable raw sources themselves are still valid.
        {
            let mut st = s.shared.lock();
            let scene = st.scene.as_mut().unwrap();
            scene.view = None;
            assert_eq!(scene.surface_uploaded.len(), 2);
        }
        frame(&s, 200);
        assert_eq!(work(), (24, 22));
        assert_eq!(made(), 4);
        check_current();
        assert_eq!(owner(), before);
        assert_eq!(s.model_pixels().unwrap().pixels, paint);
        assert_eq!(gpu.errors(), 0);
        let _ = gpu.note_textures(false);
        eprintln!(
            "NATIVE SURFACE UPLOAD IDENTITY EXECUTED: exact current images, changed-only map bindings, new GPU view owns all"
        );
    }

    #[test]
    fn actual_desktop_submesh_pose_keeps_exact_capture_camera_and_refuses_another_model() {
        let Some(s) = surface_picture_session() else {
            return eprintln!("SKIPPED NATIVE RETAINED SUBMESH POSE GPU");
        };
        frame(&s, 200);
        let mut kept = None;
        assert!(s.desktop_model_info_with_submesh_pose(&mut kept).1);
        let old = s.submesh_thumbnail(0, 96).unwrap().rgba;
        assert!(old.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
        assert_eq!(s.desktop_submesh_thumbnail(0, 96, kept.as_ref().unwrap()).unwrap().rgba, old);
        let first_orbit = kept.as_ref().unwrap().orbit;
        s.turn_model(21.0, 9.0);
        frame(&s, 200);
        assert!(!s.desktop_model_info_with_submesh_pose(&mut kept).1);
        assert_eq!(kept.as_ref().unwrap().orbit, first_orbit);
        let owner = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let canvas = st.canvas.as_ref().unwrap();
            (
                scene.orbit().unwrap(),
                scene.current,
                scene.channel,
                scene.tile_chosen,
                scene.look.clone(),
                st.doc.clone(),
                st.color,
                st.revision,
                canvas.id(),
                (canvas.steps_made(), canvas.undo_step(), canvas.redo_step()),
            )
        };
        let paint = s.model_pixels().unwrap().pixels;
        let before = owner();
        assert_ne!(before.0, first_orbit);
        let current = s.submesh_thumbnail(0, 96).unwrap().rgba;
        assert_ne!(current, old, "actual turn changes the raster");
        assert_eq!(s.desktop_submesh_thumbnail(0, 96, kept.as_ref().unwrap()).unwrap().rgba, old);
        assert_eq!(s.submesh_thumbnail(0, 96).unwrap().rgba, current, "live orbit restored");
        assert!(
            s.desktop_submesh_thumbnail(u32::MAX, 96, kept.as_ref().unwrap()).unwrap().rgba.iter().all(|&p| p == 0)
        );
        assert_eq!(owner(), before);
        assert_eq!(s.model_pixels().unwrap().pixels, paint);

        // A second actual source with the same imported geometry is still a different
        // owner. A stale pose must be refused even when that model has a working view.
        let (bytes, gpu) = {
            let st = s.shared.lock();
            (st.scene.as_ref().unwrap().source.bytes.clone(), st.gpu.as_ref().unwrap().clone())
        };
        let other = CanvasSession::open_model(bytes, "other.obj".into(), Vec::new(), "Other".into(), 64).unwrap();
        assert!(other.desktop_submesh_thumbnail(0, 96, kept.as_ref().unwrap()).is_none());
        {
            let mut st = other.shared.lock();
            st.window_size = (200, 200);
            st.gpu = Some(gpu);
            st.ensure_canvas();
        }
        frame(&other, 200);
        assert!(other.submesh_thumbnail(0, 96).is_some());
        assert!(other.desktop_submesh_thumbnail(0, 96, kept.as_ref().unwrap()).is_none());
        assert!(other.desktop_model_info_with_submesh_pose(&mut kept).1);
        assert!(!other.desktop_model_info_with_submesh_pose(&mut kept).1);
        assert_eq!(
            other.desktop_submesh_thumbnail(0, 96, kept.as_ref().unwrap()).unwrap().rgba,
            other.submesh_thumbnail(0, 96).unwrap().rgba
        );
        assert!(s.desktop_submesh_thumbnail(0, 96, kept.as_ref().unwrap()).is_none());
        assert!(s.desktop_model_info_with_submesh_pose(&mut kept).1);
        assert_eq!(s.desktop_submesh_thumbnail(0, 96, kept.as_ref().unwrap()).unwrap().rgba, current);
        assert_eq!(owner(), before);
        eprintln!(
            "NATIVE DESKTOP SUBMESH POSE EXECUTED: actual old/current rasters, owner refusal, exact retained state"
        );
    }

    #[test]
    fn actual_raw_surface_revisions_are_part_local_and_equal_assignments_keep_the_snapshot() {
        let obj = b"v -1 -1 0\nv 1 -1 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\no One\nusemtl First\nf 1/1 2/2 3/3\no Two\nusemtl Second\nf 1/1 2/2 3/3\n";
        let s = CanvasSession::open_model(obj.to_vec(), "owners.obj".into(), Vec::new(), "Owners".into(), 64).unwrap();
        let versions = || s.shared.lock().scene.as_ref().unwrap().surface_revisions.clone();
        let initial = versions();
        assert_eq!(initial.as_slice(), [0, 0]);
        let normal = SURFACE_PICTURE_FLAT.repeat(64 * 64);
        assert!(s.set_model_texture(0, 3, normal.clone()));
        let first = versions();
        assert_eq!(initial.as_slice(), [0, 0]);
        assert_eq!(first.as_slice(), [1, 0]);
        assert!(!std::sync::Arc::ptr_eq(&initial, &first));
        assert!(s.set_model_texture(0, 3, normal.clone()));
        assert!(std::sync::Arc::ptr_eq(&versions(), &first));
        assert!(!s.set_model_texture(0, 4, vec![]));
        assert!(std::sync::Arc::ptr_eq(&versions(), &first));
        assert!(s.set_model_texture(1, 3, normal));
        let both = versions();
        assert_eq!(first.as_slice(), [1, 0]);
        assert_eq!(both.as_slice(), [1, 1]);
        assert!(s.set_model_texture(0, 4, SURFACE_PICTURE_SHADE.repeat(64 * 64)));
        assert_eq!(versions().as_slice(), [2, 1]);
        // An exhausted counter cannot change a map or pretend the old receipt is current.
        let old = {
            let mut st = s.shared.lock();
            let scene = st.scene.as_mut().unwrap();
            std::sync::Arc::make_mut(&mut scene.surface_revisions)[1] = u64::MAX;
            scene.surface_maps[1][0].as_ref().unwrap().clone()
        };
        let held = versions();
        assert!(!s.set_model_texture(1, 3, SURFACE_PICTURE_LEAN.repeat(64 * 64)));
        assert!(std::sync::Arc::ptr_eq(&versions(), &held));
        assert!(std::sync::Arc::ptr_eq(
            s.shared.lock().scene.as_ref().unwrap().surface_maps[1][0].as_ref().unwrap(),
            &old
        ));
    }

    #[test]
    fn native_albedo_prefix_uses_only_exact_owner_and_monotonic_confirmed_range() {
        use super::{
            AlbedoUpdate, ModelCompositeBinding as B, ModelRenderedComposite as C, can_reuse_albedo_prefix as reuse,
        };
        let key = |canvas, redraws, session_own| B { source: C { canvas, redraws }, session_own };
        let update = |binding, retains_prefix| Some(AlbedoUpdate { part: 0, binding, retains_prefix });
        let old = key(2, 4, true);
        assert!(reuse(old, key(2, 7, true), false, None));
        assert!(reuse(old, key(2, 7, true), true, update(key(2, 5, true), true)));
        assert!(!reuse(old, key(2, 7, true), true, None));
        // A full attempt returning from a different owner does not
        // re-establish the old prefix unless that attempt itself proves.
        assert!(!reuse(old, key(2, 7, true), true, update(key(2, 5, true), false)));
        for earlier in [key(3, 5, true), key(2, 5, false), key(2, 3, true), key(2, 8, true)] {
            assert!(!reuse(old, key(2, 7, true), true, update(earlier, true)));
        }
        assert!(!reuse(old, key(3, 7, true), false, None));
        assert!(!reuse(old, key(2, 7, false), false, None));
    }

    #[test]
    fn native_albedo_frame_refusal_and_supersession_require_exact_mip_proof() {
        let Some(s) = surface_picture_session() else {
            return eprintln!("SKIPPED NATIVE ALBEDO PRODUCTION GPU");
        };
        s.choose_channel_tile(0);
        frame(&s, 200);
        let [r, g, b] = crate::SURROUND;
        let clear = [f64::from(r), f64::from(g), f64::from(b), 1.0];
        // Independent low-level capture; deliberately bypass the public
        // picture refusal to demonstrate actual stale mip bytes.
        let raw_view = |side| {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            st.scene
                .as_mut()
                .unwrap()
                .view
                .as_mut()
                .unwrap()
                .picture(st.gpu.as_ref().unwrap(), side, side, clear)
                .unwrap()
        };
        let direct = |refuse| {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            st.scene.as_mut().unwrap().refuse_albedo_frame = refuse;
            st.scene_frame(None, wgpu::TextureFormat::Rgba8Unorm, (200, 200), None);
            assert_eq!(st.gpu.as_ref().unwrap().errors(), 0);
        };
        let configure_async = |refuse, defer| {
            let mut st = s.shared.lock();
            let scene = st.scene.as_mut().unwrap();
            scene.refuse_albedo_frame = refuse;
            scene.defer_albedo_poll = defer;
        };
        let interactive = || {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let format = wgpu::TextureFormat::Rgba8Unorm;
            let target = st.gpu.as_ref().unwrap().device.create_texture(&wgpu::TextureDescriptor {
                label: Some("test frame"),
                size: wgpu::Extent3d { width: 200, height: 200, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            st.scene_frame(
                Some(&target.create_view(&wgpu::TextureViewDescriptor::default())),
                format,
                (200, 200),
                None,
            );
            assert_eq!(st.gpu.as_ref().unwrap().errors(), 0);
        };
        let source = || {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let c = st.canvas.as_mut().unwrap();
            let gpu = st.gpu.as_ref().unwrap();
            c.render_finished(gpu, &mut st.doc);
            (super::ModelCompositeBinding::of(c, true), c.read_composite(gpu).unwrap(), c.undo_step(), c.redo_step())
        };
        let region = |x, y, colour: [u8; 4]| {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let id = st.doc.layers()[0].id;
            let c = st.canvas.as_mut().unwrap();
            c.put_layer_region(id, x, y, 12, 12, colour.repeat(144));
            c.render_finished(st.gpu.as_ref().unwrap(), &mut st.doc);
        };
        let work = || s.shared.lock().scene.as_ref().unwrap().albedo_frame_work;
        let base = source();
        let old = raw_view(200);
        let mut pose = None;
        assert!(s.desktop_model_info_with_submesh_pose(&mut pose).1);
        let old_pose = pose.as_ref().unwrap().appearance_version(0).unwrap();
        assert!(s.desktop_submesh_thumbnail(0, 96, pose.as_ref().unwrap()).is_some());
        assert!(s.set_model_texture(0, 0, [10u8, 70, 220, 255].repeat(64 * 64)));
        let next = source();
        assert_ne!(base.1, next.1);
        assert_ne!(base.0, next.0);
        let before = work();
        // Only the mip command is refused, after the actual composite is
        // already complete. All subsequent readback commands may succeed.
        direct(true);
        assert_eq!(source(), next);
        assert_eq!(raw_view(200), old, "a later successful picture is not the missing mip producer");
        {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            assert!(scene.pending_albedo.is_none());
            assert!(!scene.albedo_part_proved(0));
            assert_eq!(scene.composites_shown[0][0], None);
            assert!(!st.model_bound_composites_current(0));
        }
        assert_eq!(work().0, before.0 + 1);
        assert!(s.desktop_submesh_thumbnail(0, 96, pose.as_ref().unwrap()).is_none());
        assert!(s.submesh_thumbnail(0, 96).is_none());
        assert!(s.model_picture(false).is_err());
        let after_failure = work();
        direct(false);
        assert_eq!(work().0, after_failure.0 + 1);
        assert_eq!(work().2, after_failure.2 + 1, "reconstruct the whole unproved chain");
        assert_eq!(source(), next);
        let recovered = raw_view(200);
        assert_ne!(recovered, old);
        assert_eq!(s.model_picture(false).unwrap().2, recovered);
        assert!(!s.desktop_model_info_with_submesh_pose(&mut pose).1);
        assert_ne!(pose.as_ref().unwrap().appearance_version(0).unwrap(), old_pose);
        assert!(s.desktop_submesh_thumbnail(0, 96, pose.as_ref().unwrap()).is_some());
        let idle = work();
        direct(false);
        assert_eq!(work(), idle, "an unchanged chain has no new proof or mip work");

        // Actual disjoint regional edits: the first encoded command is
        // silently refused, but keep its own marker unresolved. The
        // subsequent command must cover both regions from the last
        // confirmed prefix, not merely the newest delta.
        region(16, 16, [230, 12, 30, 255]);
        let first = source();
        configure_async(true, true);
        interactive();
        {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            assert_eq!(scene.pending_albedo.as_ref().unwrap().binding(0), Some(first.0));
            assert_eq!(scene.composites_shown[0][0], Some(next.0));
            assert!(!scene.albedo_part_proved(0));
        }
        region(36, 36, [40, 225, 30, 255]);
        let latest = source();
        {
            let st = s.shared.lock();
            let c = st.canvas.as_ref().unwrap();
            let first_rect = menrva_engine::geom::IRect::new(16, 16, 28, 28);
            let last_rect = menrva_engine::geom::IRect::new(36, 36, 48, 48);
            let total = c.composited_since(next.0.source.redraws).unwrap();
            let newest = c.composited_since(first.0.source.redraws).unwrap();
            assert!(total.iter().any(|r| r.intersect(first_rect).area() == first_rect.area()));
            assert!(total.iter().any(|r| r.intersect(last_rect).area() == last_rect.area()));
            assert!(newest.iter().all(|r| r.intersect(first_rect).is_empty()));
        }
        configure_async(false, true);
        interactive();
        {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let pending = scene.pending_albedo.as_ref().unwrap();
            assert_eq!(pending.binding(0), Some(latest.0));
            assert!(pending.update(0).unwrap().retains_prefix);
            assert_eq!(scene.composites_shown[0][0], Some(next.0));
            assert!(!scene.albedo_part_proved(0));
        }
        let pending_work = work();
        interactive();
        assert_eq!(work(), pending_work, "unchanged pending source does not re-encode the levels");
        {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap();
            let scene = st.scene.as_mut().unwrap();
            scene.resolve_albedo_frame(gpu, true);
            assert_eq!(scene.composites_shown[0][0], Some(latest.0));
            assert!(scene.albedo_part_proved(0));
        }
        configure_async(false, false);
        let partial = raw_view(200);
        let reduced = [16, 37].map(raw_view);
        assert_ne!(partial, recovered);
        // Independent whole-chain regeneration on the same texture and
        // camera is the byte-for-byte comparison, including lower levels.
        {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap();
            let mut e = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            st.scene.as_mut().unwrap().view.as_mut().unwrap().set_albedo_filtered(
                gpu,
                &mut e,
                0,
                st.canvas.as_ref().unwrap().composite_view(),
                None,
            );
            gpu.submit_proved(e).unwrap();
        }
        assert_eq!(raw_view(200), partial);
        assert_eq!([16, 37].map(raw_view), reduced);
        assert_eq!(source(), latest);
        assert_eq!((latest.2, latest.3), (base.2, base.3));

        // Same part, different actual Canvas owner. Let B replace the
        // physical chain, then drop its receipt; returning to A needs
        // a full producer. Refuse that full producer and advance A
        // again: its optimistic key alone cannot restore the prefix.
        let original = {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap();
            let mut replacement = Box::new(menrva_gpu::Canvas::new(gpu, &st.doc).unwrap());
            replacement.upload_layer(gpu, st.doc.layers()[0].id, &[10u8, 240, 245, 255].repeat(64 * 64)).unwrap();
            replacement.render_finished(gpu, &mut st.doc);
            st.canvas.replace(replacement).unwrap()
        };
        let another = source();
        assert_ne!(another.0.source.canvas, latest.0.source.canvas);
        configure_async(false, true);
        interactive();
        assert_ne!(raw_view(200), partial);
        {
            let mut st = s.shared.lock();
            st.canvas = Some(original);
        }
        assert_eq!(source(), latest);
        configure_async(true, true);
        interactive();
        {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let update = scene.pending_albedo.as_ref().unwrap().update(0).unwrap();
            assert_eq!(update.binding, latest.0);
            assert!(!update.retains_prefix);
        }
        region(20, 38, [170, 210, 5, 255]);
        let final_source = source();
        let prior = work();
        configure_async(false, true);
        interactive();
        assert_eq!(work().2, prior.2 + 1, "a refused whole-owner restore cannot permit a partial producer");
        {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap();
            let scene = st.scene.as_mut().unwrap();
            scene.resolve_albedo_frame(gpu, true);
            assert_eq!(scene.composites_shown[0][0], Some(final_source.0));
            assert!(scene.albedo_proved());
        }
        configure_async(false, false);
        let repaired = [16, 37, 200].map(raw_view);
        {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap();
            let mut e = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            st.scene.as_mut().unwrap().view.as_mut().unwrap().set_albedo_filtered(
                gpu,
                &mut e,
                0,
                st.canvas.as_ref().unwrap().composite_view(),
                None,
            );
            gpu.submit_proved(e).unwrap();
        }
        assert_eq!([16, 37, 200].map(raw_view), repaired);
        assert_eq!(source(), final_source);
        assert_eq!((final_source.2, final_source.3), (latest.2, latest.3));
        eprintln!(
            "NATIVE ALBEDO MIP RECEIPT EXECUTED: exact retry, cumulative supersession, raw/history, unchanged frame"
        );
    }

    #[test]
    fn actual_mesh_composite_receipt_refuses_in_place_unpublished_pixels_and_equal_count_replacement() {
        let Some(s) = surface_picture_session() else {
            return eprintln!("SKIPPED NATIVE MODEL COMPOSITE OWNER GPU");
        };
        frame(&s, 200);
        let mut pose = None;
        assert!(s.desktop_model_info_with_submesh_pose(&mut pose).1);
        let version =
            |pose: &Option<super::ModelSubmeshThumbnailPose>| pose.as_ref().unwrap().appearance_version(0).unwrap();
        let old = version(&pose);
        let baseline = s.desktop_submesh_thumbnail(0, 96, pose.as_ref().unwrap()).unwrap().rgba;
        // A pure role change preserves the image source, but retains the old
        // renderer's full rebind policy for a different role.
        let role = {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let mut pair = scene.composites_shown[0];
            let original = pair[1].unwrap();
            pair[1] = Some(super::ModelCompositeBinding { session_own: !original.session_own, ..original });
            assert_ne!(pair, scene.composites_shown[0]);
            super::ModelSubmeshThumbnailVersion::of(old.surface, &pair)
        };
        assert_eq!(role, old);

        // Actual parked Metallic canvas: its existing bound texture has been
        // rendered in place by another legitimate read route but the scene
        // has not published a different receipt yet.
        assert!(s.set_model_texture(0, 2, [210u8, 210, 210, 255].repeat(64 * 64)));
        {
            let mut st = s.shared.lock();
            let st = &mut *st;
            let gpu = st.gpu.as_ref().unwrap();
            let scene = st.scene.as_mut().unwrap();
            let set = scene.channels[0][1].as_mut().unwrap();
            let c = set.canvas.as_mut().unwrap();
            c.render_finished(gpu, &mut set.doc);
            let now = super::ModelRenderedComposite::of(c);
            assert_ne!(Some(now), old.rendered[2]);
        }
        assert!(!s.desktop_model_info_with_submesh_pose(&mut pose).1);
        assert_eq!(version(&pose), old, "nothing published a new view receipt");
        assert!(s.desktop_submesh_thumbnail(0, 96, pose.as_ref().unwrap()).is_none());
        frame(&s, 200);
        assert!(!s.desktop_model_info_with_submesh_pose(&mut pose).1);
        let metal = version(&pose);
        assert_eq!(metal.surface, old.surface);
        assert_eq!(&metal.rendered[..2], &old.rendered[..2]);
        assert_ne!(metal.rendered[2], old.rendered[2]);
        let metal_picture = s.desktop_submesh_thumbnail(0, 96, pose.as_ref().unwrap()).unwrap().rgba;
        assert_ne!(metal_picture, baseline);
        assert_eq!(metal_picture, s.submesh_thumbnail(0, 96).unwrap().rgba);

        // Test-only replacement with real rendered canvas pixels, deliberately
        // equal composite counts and active role. It must rebind the actual
        // texture owner, rather than treating another canvas's count as ours.
        let (old_id, count, new_id) = {
            let mut st = s.shared.lock();
            let st = &mut *st;
            let gpu = st.gpu.as_ref().unwrap();
            let old = st.canvas.as_ref().unwrap();
            let (old_id, count) = (old.id(), old.composites());
            let mut replacement = Box::new(menrva_gpu::Canvas::new(gpu, &st.doc).unwrap());
            replacement.upload_layer(gpu, st.doc.current(), &[4u8, 4, 4, 255].repeat(64 * 64)).unwrap();
            replacement.render_finished(gpu, &mut st.doc);
            assert!(replacement.composites() <= count);
            while replacement.composites() < count {
                let before = replacement.composites();
                replacement.invalidate();
                replacement.render_finished(gpu, &mut st.doc);
                assert!(replacement.composites() > before && replacement.composites() <= count);
            }
            assert_eq!(replacement.composites(), count);
            let new_id = replacement.id();
            assert_ne!(new_id, old_id);
            st.canvas = Some(replacement);
            (old_id, count, new_id)
        };
        assert!(s.desktop_submesh_thumbnail(0, 96, pose.as_ref().unwrap()).is_none());
        frame(&s, 200);
        assert!(!s.desktop_model_info_with_submesh_pose(&mut pose).1);
        let replaced = version(&pose);
        assert_eq!(metal.rendered[1], Some(super::ModelRenderedComposite { canvas: old_id, redraws: count }));
        assert_eq!(replaced.rendered[1], Some(super::ModelRenderedComposite { canvas: new_id, redraws: count }));
        assert_eq!(metal.rendered[0], replaced.rendered[0]);
        assert_eq!(metal.rendered[2], replaced.rendered[2]);
        let pixels = s.desktop_submesh_thumbnail(0, 96, pose.as_ref().unwrap()).unwrap().rgba;
        assert_ne!(pixels, metal_picture);
        assert_eq!(pixels, s.submesh_thumbnail(0, 96).unwrap().rgba);
        assert!(!s.desktop_model_info_with_submesh_pose(&mut pose).1);
        assert_eq!(version(&pose), replaced);
        assert_eq!((s.texture_set(), s.model_channel()), (0, 1));
        eprintln!(
            "NATIVE MODEL COMPOSITE OWNER EXECUTED: in-place stale refusal, exact role distinction and equal-count replacement"
        );
    }

    #[test]
    fn actual_desktop_submesh_surface_revisions_refuse_stale_reads_and_keep_frozen_camera() {
        let Some(s) = surface_picture_session() else {
            return eprintln!("SKIPPED NATIVE DESKTOP RAW SURFACE REVISION GPU");
        };
        frame(&s, 200);
        let mut kept = None;
        let (_, changed) = s.desktop_model_info_with_submesh_pose(&mut kept);
        assert!(changed);
        let initial = kept.as_ref().unwrap().surface_revision(0).unwrap();
        let frozen = kept.as_ref().unwrap().orbit;
        let old = s.desktop_submesh_thumbnail(0, 96, kept.as_ref().unwrap()).unwrap().rgba;
        let paint = s.model_pixels().unwrap().pixels;
        let owner = || {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            let canvas = st.canvas.as_ref().unwrap();
            (
                scene.current,
                scene.channel,
                scene.tile_chosen,
                scene.look.clone(),
                scene.orbit().unwrap(),
                st.doc.clone(),
                st.color,
                canvas.id(),
                (canvas.steps_made(), canvas.undo_step(), canvas.redo_step()),
            )
        };
        let before = owner();
        let normal = SURFACE_PICTURE_LEAN.repeat(64 * 64);
        assert!(s.set_model_texture(0, 3, normal.clone()));
        assert!(
            s.desktop_submesh_thumbnail(0, 96, kept.as_ref().unwrap()).is_none(),
            "stale owner cannot start a read"
        );
        assert!(!s.shared.lock().scene.as_ref().unwrap().surface_shown, "stale read cannot consume pending upload");
        assert!(!s.desktop_model_info_with_submesh_pose(&mut kept).1);
        assert_eq!(kept.as_ref().unwrap().surface_revision(0), Some(initial + 1));
        let fresh = s.desktop_submesh_thumbnail(0, 96, kept.as_ref().unwrap()).unwrap().rgba;
        assert_ne!(fresh, old);
        assert_eq!(fresh, s.submesh_thumbnail(0, 96).unwrap().rgba);
        let raw_owner = s.shared.lock().scene.as_ref().unwrap().surface_maps[0][0].as_ref().unwrap().clone();
        assert!(s.set_model_texture(0, 3, normal));
        assert!(!s.desktop_model_info_with_submesh_pose(&mut kept).1);
        assert_eq!(kept.as_ref().unwrap().surface_revision(0), Some(initial + 1));
        {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            assert!(scene.surface_shown);
            assert!(std::sync::Arc::ptr_eq(scene.surface_maps[0][0].as_ref().unwrap(), &raw_owner));
        }
        assert_eq!(owner(), before);

        // The next map change after a real live turn still uses the frozen camera.
        s.turn_model(21.0, 9.0);
        frame(&s, 200);
        let turned = owner();
        assert_ne!(turned.4, frozen);
        assert!(s.set_model_texture(0, 4, SURFACE_PICTURE_SHADE.repeat(64 * 64)));
        assert!(s.desktop_submesh_thumbnail(0, 96, kept.as_ref().unwrap()).is_none());
        assert!(!s.desktop_model_info_with_submesh_pose(&mut kept).1);
        assert_eq!(kept.as_ref().unwrap().surface_revision(0), Some(initial + 2));
        assert_eq!(kept.as_ref().unwrap().orbit, frozen);
        let actual = s.desktop_submesh_thumbnail(0, 96, kept.as_ref().unwrap()).unwrap().rgba;
        assert_ne!(actual, fresh);
        // Independent direct original row route with the test-only camera applied.
        let expected = {
            let mut st = s.shared.lock();
            let st = &mut *st;
            let gpu = st.gpu.as_ref().unwrap();
            let view = st.scene.as_mut().unwrap().view.as_mut().unwrap();
            let retained = view.orbit;
            view.orbit = frozen;
            let image = view.submesh_picture(gpu, 0, 96).unwrap();
            view.orbit = retained;
            image
        };
        assert_eq!(actual, expected);
        assert_ne!(actual, s.submesh_thumbnail(0, 96).unwrap().rgba);
        assert_eq!(owner(), turned);
        assert_eq!(s.model_pixels().unwrap().pixels, paint);
        eprintln!(
            "NATIVE DESKTOP RAW SURFACE REVISION EXECUTED: stale refusal, both exact map replacements, unchanged owner, frozen camera"
        );
    }

    #[test]
    fn actual_model_export_turntable_and_submesh_use_current_surface_maps_without_a_scene_frame() {
        let Some(s) = surface_picture_session() else {
            return eprintln!("SKIPPED NATIVE DIRECT MODEL SURFACE PICTURES GPU");
        };
        let paint = s.model_pixels().unwrap().pixels;
        frame(&s, 200);
        let dir = std::env::temp_dir().join(format!(
            "menrva-direct-surfaces-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("render.png");

        #[derive(Clone, Copy, Debug)]
        enum Route {
            Png(bool),
            Turntable(bool),
            Submesh,
        }
        let turntable = super::Turntable { swing: false, seconds: 1.0, zoom: 0.25, ease: 0.0, environment: false };
        let routes =
            [Route::Png(true), Route::Png(false), Route::Turntable(false), Route::Turntable(true), Route::Submesh];
        let owner = || {
            let st = s.shared.lock();
            assert!(st.frame_thread.is_none() && st.lapse_wanted.is_none());
            let scene = st.scene.as_ref().unwrap();
            let canvas = st.canvas.as_ref().unwrap();
            (
                scene.current,
                scene.channel,
                scene.tile_chosen,
                scene.look.clone(),
                scene.orbit().unwrap(),
                st.doc.clone(),
                st.color,
                canvas.id(),
                (canvas.steps_made(), canvas.undo_step(), canvas.redo_step()),
            )
        };
        let before = owner();
        let capture = |route: Route| {
            // These are the actual public image export, frame and row-thumbnail routes,
            // not a call to the new helper on behalf of the test.
            match route {
                Route::Png(transparent) => {
                    s.export_model_render(path.to_string_lossy().into_owned(), transparent).unwrap();
                    let bytes = std::fs::read(&path).unwrap();
                    let rgba = crate::project::png_pixels(&bytes, 200, 200).unwrap();
                    assert_eq!(rgba[3], if transparent { 0 } else { 255 });
                    assert_eq!(rgba[(100 * 200 + 100) * 4 + 3], 255);
                    bytes
                }
                Route::Turntable(bgra) => {
                    let picture = s.model_turntable_picture(1, 8, turntable, 120, 100, bgra).unwrap();
                    assert_eq!((picture.width, picture.height, picture.rgba.len()), (120, 100, 120 * 100 * 4));
                    assert!(picture.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
                    picture.rgba
                }
                Route::Submesh => {
                    let picture = s.submesh_thumbnail(0, 96).unwrap();
                    assert_eq!((picture.width, picture.height, picture.rgba.len()), (96, 96, 96 * 96 * 4));
                    assert_eq!(picture.rgba[3], 0);
                    assert!(picture.rgba.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
                    picture.rgba
                }
            }
        };
        let drawn = |route: Route| {
            // Independent renderer control: first a real ordinary scene frame, then
            // the view's original capture operation with the same camera and format.
            frame(&s, 200);
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap();
            let view = st.scene.as_mut().unwrap().view.as_mut().unwrap();
            let [r, g, b] = crate::SURROUND;
            let surround = [f64::from(r), f64::from(g), f64::from(b), 1.0];
            match route {
                Route::Png(transparent) => {
                    let clear = if transparent { [0.0; 4] } else { surround };
                    let rgba = view.picture(gpu, 200, 200, clear).unwrap();
                    crate::project::rgba_png(200, 200, &rgba)
                }
                Route::Turntable(bgra) => {
                    let orbit = turntable.orbit(view, 1.0 / 8.0);
                    let mut rgba = view.picture_from(gpu, orbit, 120, 100, surround, false).unwrap();
                    if bgra {
                        for p in rgba.as_chunks_mut::<4>().0 {
                            p.swap(0, 2);
                            p[3] = 255;
                        }
                    }
                    rgba
                }
                Route::Submesh => view.submesh_picture(gpu, 0, 96).unwrap(),
            }
        };
        for route in routes {
            // Reset material and draw just once before each independent route,
            // so every following map replacement is genuinely pending on that route.
            assert!(s.set_model_texture(0, 3, SURFACE_PICTURE_FLAT.repeat(64 * 64)));
            assert!(s.set_model_texture(0, 4, SURFACE_PICTURE_OPEN.repeat(64 * 64)));
            frame(&s, 200);
            let mut previous = capture(route);
            assert_eq!(previous, drawn(route), "{route:?} baseline");
            for (channel, value) in [(3u32, SURFACE_PICTURE_LEAN), (4, SURFACE_PICTURE_SHADE)] {
                let raw = value.repeat(64 * 64);
                assert!(s.set_model_texture(0, channel, raw.clone()));
                let (revision, map_owner) = {
                    let st = s.shared.lock();
                    let scene = st.scene.as_ref().unwrap();
                    assert!(!scene.surface_shown);
                    (st.revision, scene.surface_maps[0][channel as usize - 3].as_ref().unwrap().clone())
                };
                if matches!(route, Route::Submesh) {
                    let absent = s.submesh_thumbnail(u32::MAX, 96).unwrap();
                    assert!(absent.rgba.iter().all(|&v| v == 0));
                    assert!(!s.shared.lock().scene.as_ref().unwrap().surface_shown, "invalid row must not upload");
                }
                let current = capture(route); // no intervening scene frame or other valid reader
                assert_ne!(current, previous, "{route:?}, channel {channel} must change the actual picture");
                {
                    let st = s.shared.lock();
                    let scene = st.scene.as_ref().unwrap();
                    assert!(scene.surface_shown);
                    let map = scene.surface_maps[0][channel as usize - 3].as_ref().unwrap();
                    assert!(std::sync::Arc::ptr_eq(map, &map_owner), "capture must keep the exact raw source owner");
                    assert_eq!(map.as_slice(), raw.as_slice());
                    assert_eq!(st.revision, revision);
                }
                assert_eq!(owner(), before);
                assert_eq!(current, drawn(route), "{route:?}, channel {channel}: before/after ordinary frame");
                assert_eq!(capture(route), current, "{route:?}: already-current repeated picture");
                assert_eq!(owner(), before);
                previous = current;
            }
        }
        assert_eq!(s.model_pixels().unwrap().pixels, paint);
        assert_eq!(owner(), before);
        eprintln!(
            "ACTUAL DIRECT SURFACE PICTURES NATIVE EXECUTED: normal/AO, PNG clear/surround, RGBA/BGRA turntable, mesh rows"
        );
    }

    #[test]
    fn a_models_normal_and_occlusion_maps_are_kept_and_exported() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
        // channels 3 and 4: the normal and occlusion maps, the texture size square
        assert!(!s.set_model_texture(0, 3, vec![0; 8]));
        assert!(!s.set_model_texture(0, 5, [128, 128, 255, 255].repeat(64 * 64)));
        assert!(s.set_model_texture(0, 3, [128, 128, 255, 255].repeat(64 * 64)));
        assert!(s.set_model_texture(0, 4, [200, 200, 200, 255].repeat(64 * 64)));
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        let initial = texels(&s);
        dab(&s);
        let history = || {
            let st = s.shared.lock();
            let c = st.canvas.as_ref().unwrap();
            (c.steps_made(), c.strokes_ended(), c.steps_ahead(), c.undo_step(), c.redo_step())
        };
        let before = history();
        assert!(before.3.is_some(), "genuine pre-existing paint undo");
        let edits = s.edits();
        assert!(s.set_model_texture(0, 3, [142, 116, 252, 255].repeat(64 * 64)));
        assert!(s.set_model_texture(0, 4, [173, 173, 173, 255].repeat(64 * 64)));
        assert_eq!(s.edits(), edits + 2);
        assert_eq!(history(), before, "surface map edits must not add or consume a paint step");
        assert_model_history_move(&s, true, false);
        assert_eq!(texels(&s), initial);
        {
            let st = s.shared.lock();
            let maps = &st.scene.as_ref().unwrap().surface_maps;
            assert_eq!(maps[0][0].as_deref().map(|m| m[..4].to_vec()), Some(vec![142, 116, 252, 255]));
            assert_eq!(maps[0][1].as_deref().map(|m| m[..4].to_vec()), Some(vec![173, 173, 173, 255]));
        }
        let set = super::file_stem(&s.model_info().unwrap().texture_sets[0], "Material");
        let dir = std::env::temp_dir().join(format!("procraft-maps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // in the OBJ's zip, named in its material file
        let obj = dir.join("cube.zip");
        s.export_model_obj(obj.to_string_lossy().into_owned()).unwrap();
        let bytes = std::fs::read(&obj).unwrap();
        let zip = menrva_engine::zip::ZipReader::new(&bytes).unwrap();
        assert!(zip.read(&format!("{set}-normal.png")).is_some());
        assert!(zip.read(&format!("{set}-ambient_occlusion.png")).is_some());
        let mtl = String::from_utf8(zip.read("Cube.mtl").unwrap()).unwrap();
        assert!(mtl.contains(&format!("map_tangentSpaceNormal {set}-normal.png")), "{mtl}");
        assert!(mtl.contains(&format!("map_ao {set}-ambient_occlusion.png")), "{mtl}");
        // shared as textures
        let pngs = s.export_model_textures(dir.join("t").to_string_lossy().into_owned()).unwrap();
        assert_eq!(pngs.len(), 5);
        assert!(pngs.iter().any(|p| p.ends_with(&format!("{set}-AmbientOcclusion.png"))));
        // kept with the artwork, and back when it opens
        s.save(dir.join("a").to_string_lossy().into_owned()).unwrap();
        assert!(dir.join("a").join("maps").join("0-normal.png").exists());
        let again = CanvasSession::open(dir.join("a").to_string_lossy().into_owned()).unwrap();
        let kept = again.shared.lock().scene.as_ref().unwrap().surface_maps.clone();
        assert_eq!(kept[0][0].as_deref().map(|m| m[..4].to_vec()), Some(vec![142, 116, 252, 255]));
        assert_eq!(kept[0][1].as_deref().map(|m| m[..4].to_vec()), Some(vec![173, 173, 173, 255]));
        // a USDZ carries them, and brings them in again
        let usdz = dir.join("cube.usdz");
        s.export_model_usdz(usdz.to_string_lossy().into_owned()).unwrap();
        let back =
            CanvasSession::open_model(std::fs::read(&usdz).unwrap(), "cube.usdz".into(), Vec::new(), "Back".into(), 64)
                .unwrap();
        let channels: Vec<u32> = back.model_texture_files().iter().map(|f| f.channel).collect();
        assert_eq!(channels, [0, 1, 2, 3, 4]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Each native texture owner must survive first save/reopen and every subsequent
    /// exported map. Human-readable names sanitize to colliding stems, including an
    /// authored stem identical to the old allocator's one-shot generated suffix.
    #[test]
    fn actual_model_distinct_material_names_keep_all_channel_bytes_through_save_and_exports() {
        use std::collections::HashSet;
        use std::path::PathBuf;
        const THREE: &str = "v -3 -1 0\nv -1 -1 0\nv -2 1 0\n\
                             v -1 -1 0\nv 1 -1 0\nv 0 1 0\n\
                             v 1 -1 0\nv 3 -1 0\nv 2 1 0\n\
                             vt 0 0\nvt 1 0\nvt 0 1\n\
                             o Twin\nusemtl Paint A\nf 1/1 2/2 3/3\n\
                             o Twin\nusemtl Paint_A_3\nf 4/1 5/2 6/3\n\
                             o Twin\nusemtl Paint/A\nf 7/1 8/2 9/3\n";
        let original = ["Paint A", "Paint_A_3", "Paint/A"];
        let expected_names = ["Paint_A", "Paint_A_3", "Paint_A_4"];
        let s = CanvasSession::open_model(
            THREE.as_bytes().to_vec(),
            "three.obj".into(),
            Vec::new(),
            "Collisions".into(),
            64,
        )
        .unwrap();
        assert_eq!(s.model_info().unwrap().texture_sets, original);
        assert_eq!(
            s.model_info().unwrap().submeshes.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
            ["Twin", "Twin", "Twin"]
        );
        // Different coordinate-dependent opaque texels for every part and every channel.
        // Roughness/metallic are already grey so their intended export flattening is exact.
        let expected: Vec<[Vec<u8>; 3]> = (0..3)
            .map(|part| {
                std::array::from_fn(|channel| {
                    (0..64 * 64)
                        .flat_map(|i| {
                            let (x, y) = (i % 64, i / 64);
                            let byte = |v| (v % 256) as u8;
                            if channel == 0 {
                                [byte(x + 59 * part), byte(y * 3 + 41 * part), byte(x * 5 + y + 17 * part), 255]
                            } else {
                                let v = byte(x + 3 * y + 71 * part + 29 * channel);
                                [v, v, v, 255]
                            }
                        })
                        .collect()
                })
            })
            .collect();
        let fingerprints: HashSet<_> = expected.iter().flatten().map(|p| crate::project::pixels_hash(p)).collect();
        assert_eq!(fingerprints.len(), 9, "all actual owner/channel patterns are distinct");
        for (part, channels) in expected.iter().enumerate() {
            for (channel, rgba) in channels.iter().enumerate() {
                assert!(s.set_model_texture(part as u32, channel as u32, rgba.clone()));
            }
        }
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MODEL DISTINCT EXPORT OWNER GPU");
        }
        frame(&s, 200);
        s.pick_submesh(2);
        s.set_model_channel(2);
        frame(&s, 200);
        let dir = std::env::temp_dir().join(format!(
            "menrva-model-colliding-stems-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let path = dir.join("art").to_string_lossy().into_owned();
        s.save(path.clone()).unwrap();
        assert_eq!((s.texture_set(), s.model_channel()), (2, 2));
        assert_eq!(s.active_submeshes(), [2]);
        drop(s);
        let again = CanvasSession::open(path).unwrap();
        assert_eq!((again.texture_set(), again.model_channel()), (2, 0));
        assert_eq!(again.active_submeshes(), [2]);
        assert_eq!(again.model_info().unwrap().texture_sets, original);
        assert!(shown(&again));
        let base = again.shared.lock().doc.current();
        for (part, channels) in expected.iter().enumerate() {
            again.choose_texture_set(part as u32);
            for (channel, want) in channels.iter().enumerate() {
                again.set_model_channel(channel as u32);
                let mut guard = again.shared.lock();
                let st = &mut *guard;
                assert_eq!(st.doc.current(), base, "equal numeric LayerId, different exact texture owner");
                let gpu = st.gpu.as_ref().unwrap().clone();
                let c = st.canvas.as_mut().unwrap();
                c.render_finished(&gpu, &mut st.doc);
                assert_eq!(&c.read_layer(&gpu, base).unwrap(), want, "native raw part {part}, channel {channel}");
            }
        }
        let before = (again.texture_set(), again.model_channel(), again.active_submeshes(), again.edits());
        let read = |bytes: &[u8]| crate::project::layer_png(bytes, 64, 64).unwrap();
        let output = dir.join("textures");
        let paths = again.export_model_textures(output.to_string_lossy().into_owned()).unwrap();
        assert_eq!(paths.len(), 9);
        assert_eq!(paths.iter().collect::<HashSet<_>>().len(), 9);
        for (part, name) in expected_names.iter().enumerate() {
            for (channel, label) in ["Color", "Roughness", "Metallic"].into_iter().enumerate() {
                let p = output.join(format!("{name}-{label}.png"));
                assert!(paths.iter().any(|path| std::path::Path::new(path) == p.as_path()));
                assert_eq!(read(&std::fs::read(p).unwrap()), expected[part][channel]);
            }
        }
        let obj = dir.join("model.zip");
        again.export_model_obj(obj.to_string_lossy().into_owned()).unwrap();
        let bytes = std::fs::read(&obj).unwrap();
        let zip = menrva_engine::zip::ZipReader::new(&bytes).unwrap();
        assert_eq!(zip.names().count(), 11);
        assert_eq!(zip.names().collect::<HashSet<_>>().len(), 11);
        let obj = String::from_utf8(zip.read("Collisions.obj").unwrap()).unwrap();
        let mtl = String::from_utf8(zip.read("Collisions.mtl").unwrap()).unwrap();
        let mesh = menrva_engine::mesh::read_obj(&obj, Some(&mtl)).unwrap();
        assert_eq!(mesh.parts.iter().map(|p| p.material.as_str()).collect::<Vec<_>>(), expected_names);
        for (part, name) in expected_names.iter().enumerate() {
            let m = mesh.materials.iter().find(|m| m.name == *name).unwrap();
            for (channel, label) in ["color", "roughness", "metallic"].into_iter().enumerate() {
                let file = format!("{name}-{label}.png");
                let binding = [m.color_map.as_ref(), m.roughness_map.as_ref(), m.metallic_map.as_ref()][channel];
                assert_eq!(binding, Some(&file));
                assert_eq!(read(&zip.read(&file).unwrap()), expected[part][channel]);
            }
        }
        let usd = dir.join("model.usdz");
        again.export_model_usdz(usd.to_string_lossy().into_owned()).unwrap();
        let bytes = std::fs::read(usd).unwrap();
        let zip = menrva_engine::zip::ZipReader::new(&bytes).unwrap();
        assert_eq!(zip.names().count(), 10);
        assert_eq!(zip.names().collect::<HashSet<_>>().len(), 10);
        let mesh = menrva_engine::usd::read_usdz(&bytes).unwrap();
        assert_eq!(mesh.parts.iter().map(|p| p.material.as_str()).collect::<Vec<_>>(), expected_names);
        for (part, name) in expected_names.iter().enumerate() {
            let m = mesh.materials.iter().find(|m| m.name == *name).unwrap();
            for (channel, label) in ["color", "roughness", "metallic"].into_iter().enumerate() {
                let file = format!("textures/{name}-{label}.png");
                let binding = [m.color_map.as_ref(), m.roughness_map.as_ref(), m.metallic_map.as_ref()][channel];
                assert_eq!(binding, Some(&file));
                assert_eq!(read(&zip.read(&file).unwrap()), expected[part][channel]);
            }
        }
        assert_eq!((again.texture_set(), again.model_channel(), again.active_submeshes(), again.edits()), before);
        assert_eq!(again.shared.lock().gpu.as_ref().unwrap().errors(), 0);
    }

    #[test]
    fn actual_mobile_material_thumbnails_refuse_foreign_part_and_retired_version() {
        use super::ModelChannelThumbnailSource as Source;
        let s = CanvasSession::open_model(TWO_SETS.into(), "two.obj".into(), Vec::new(), "Two".into(), 64).unwrap();
        let raw = [
            [[22, 77, 118, 255], [43, 43, 43, 255], [151, 151, 151, 255]],
            [[190, 70, 33, 255], [125, 125, 125, 255], [15, 15, 15, 255]],
        ]
        .map(|part| part.map(|p| p.repeat(64 * 64)));
        for (part, channels) in raw.iter().enumerate() {
            for (channel, pixels) in channels.iter().enumerate() {
                assert!(s.set_model_texture(part as u32, channel as u32, pixels.clone()));
            }
        }
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MOBILE MATERIAL THUMBNAIL GPU");
        }
        frame(&s, 200);
        let id = s.shared.lock().doc.current().0;
        for part in [0u32, 1, 0] {
            s.choose_texture_set(part);
            frame(&s, 200);
            assert_eq!(s.shared.lock().doc.current().0, id, "each material has the same numeric base layer id");
            let before = (s.texture_set(), s.model_channel(), s.edits());
            for channel in 0..3 {
                assert!(s.mobile_channel_layer_thumbnail(1 - part, channel, id, 64).is_none());
                assert_eq!(
                    s.mobile_channel_layer_thumbnail(part, channel, id, 64).unwrap().rgba,
                    raw[part as usize][channel as usize],
                );
            }
            assert_eq!((s.texture_set(), s.model_channel(), s.edits()), before);
        }
        let changed = [217, 217, 217, 255].repeat(64 * 64);
        let receipt = match s.desktop_channel_thumbnail_sources(0, id).unwrap()[1] {
            Source::Rendered(version) => version,
            _ => panic!("expected actual rendered material"),
        };
        assert!(s.material_thumbnail_current(0, 1, id, receipt, false));
        assert!(!s.material_thumbnail_current(1, 1, id, receipt, false));
        assert!(s.set_model_texture(0, 1, changed.clone()));
        assert!(!s.material_thumbnail_current(0, 1, id, receipt, false));
        assert!(s.read_channel_layer_thumbnail(0, 1, id, 64, Some(Source::Rendered(receipt)), true).is_none());
        assert_eq!(s.mobile_channel_layer_thumbnail(0, 1, id, 64).unwrap().rgba, changed);
        assert!(!s.material_thumbnail_current(0, 1, id, receipt, false));
        assert!(s.mobile_channel_layer_thumbnail(0, 3, id, 64).is_none());
        assert_eq!(s.shared.lock().gpu.as_ref().unwrap().errors(), 0);
    }

    #[test]
    fn actual_active_model_layer_thumbnail_receipts_cross_neither_part_nor_channel() {
        let s = CanvasSession::open_model(TWO_SETS.into(), "two.obj".into(), Vec::new(), "Two".into(), 64).unwrap();
        let a = [22, 77, 118, 255].repeat(64 * 64);
        let b = [190, 70, 33, 255].repeat(64 * 64);
        let rough = [125, 125, 125, 255].repeat(64 * 64);
        assert!(s.set_model_texture(0, 0, a.clone()));
        assert!(s.set_model_texture(1, 0, b.clone()));
        assert!(s.set_model_texture(1, 1, rough.clone()));
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE ACTIVE MODEL LAYER THUMBNAIL GPU");
        }
        frame(&s, 200);
        let id = s.shared.lock().doc.current().0;
        let read = |part, channel, pixels: &Vec<u8>| {
            let before = (s.texture_set(), s.model_channel(), s.edits());
            let sources = s.mobile_active_model_layer_sources(part, channel).unwrap();
            let source = sources.iter().find(|source| source.id == id).unwrap();
            assert!(!source.pending);
            let read = s.mobile_active_model_layer_thumbnail(part, channel, id, 64).unwrap();
            assert_eq!(read.version, source.version);
            assert_eq!(&read.image.rgba, pixels);
            assert!(s.mobile_active_model_layer_sources(1 - part, channel).is_none());
            assert!(s.mobile_active_model_layer_sources(part, 1 - channel).is_none());
            assert!(s.mobile_active_model_layer_thumbnail(1 - part, channel, id, 64).is_none());
            assert!(s.mobile_active_model_layer_thumbnail(part, 1 - channel, id, 64).is_none());
            assert_eq!((s.texture_set(), s.model_channel(), s.edits()), before);
            read.version
        };
        let first = read(0, 0, &a);
        s.choose_texture_set(1);
        frame(&s, 200);
        assert_eq!(s.shared.lock().doc.current().0, id);
        let second = read(1, 0, &b);
        assert_ne!(first.canvas, second.canvas);
        s.set_model_channel(1);
        frame(&s, 200);
        let third = read(1, 1, &rough);
        assert_ne!(second.canvas, third.canvas);
        assert!(!s.material_thumbnail_current(1, 0, id, second, true));
        s.choose_texture_set(0);
        frame(&s, 200);
        let returned = read(0, 0, &a);
        assert_eq!(returned.canvas, first.canvas);
        let changed = [62, 95, 120, 255].repeat(64 * 64);
        assert!(s.set_model_texture(0, 0, changed.clone()));
        assert!(!s.material_thumbnail_current(0, 0, id, returned, true));
        // The queued replacement is not a rendered thumbnail. Draw it
        // before requiring the next read, exactly as the UI's frame does.
        frame(&s, 200);
        let after = s.mobile_active_model_layer_thumbnail(0, 0, id, 64).unwrap();
        assert_eq!(after.image.rgba, changed);
        assert_eq!(after.version.canvas, returned.canvas);
        assert_ne!(after.version.pixels, returned.pixels);
        assert!(s.material_thumbnail_current(0, 0, id, after.version, true));
        assert!(!s.material_thumbnail_current(0, 0, id, returned, true));
        assert_eq!(s.shared.lock().gpu.as_ref().unwrap().errors(), 0);
    }

    #[test]
    fn actual_waiting_channel_thumbnail_receipts_identify_pending_upload_and_rendered_owner() {
        use super::ModelChannelThumbnailSource as Source;
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
        let raw: [Vec<u8>; 3] =
            [[22, 77, 118, 255], [43, 43, 43, 255], [151, 151, 151, 255]].map(|p| p.repeat(64 * 64));
        for (k, rgba) in raw.iter().enumerate() {
            assert!(s.set_model_texture(0, k as u32, rgba.clone()));
        }
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MODEL THUMBNAIL OWNER GPU");
        }
        frame(&s, 200);
        let base = s.shared.lock().doc.current().0;
        let sources = || s.desktop_channel_thumbnail_sources(0, base).unwrap();
        let initial = sources();
        let version = |source| match source {
            Source::Rendered(version) => version,
            _ => panic!("expected actual rendered channel"),
        };
        let stamps = initial.map(version);
        assert_ne!(stamps[0].canvas, stamps[1].canvas);
        assert_ne!(stamps[1].canvas, stamps[2].canvas);
        assert_ne!(stamps[0].canvas, stamps[2].canvas);
        for k in 0..3 {
            let (receipt, t) = s.desktop_channel_layer_thumbnail(0, k as u32, base, 64, initial[k]).unwrap();
            assert_eq!(receipt, stamps[k]);
            assert_eq!(t.rgba, raw[k]);
        }
        let replaced = [217, 217, 217, 255].repeat(64 * 64);
        assert!(s.set_model_texture(0, 1, replaced.clone()));
        let pending = sources();
        assert_eq!(pending, [initial[0], Source::Pending(Some(stamps[1])), initial[2]]);
        assert!(s.desktop_channel_layer_thumbnail(0, 1, base, 64, initial[1]).is_none());
        assert_eq!(sources(), pending, "a stale request doesn't consume the exact pending owner");
        let (stamp, t) = s.desktop_channel_layer_thumbnail(0, 1, base, 64, pending[1]).unwrap();
        assert_eq!(stamp.canvas, stamps[1].canvas);
        assert_ne!(stamp.pixels, stamps[1].pixels);
        assert_eq!(t.rgba, replaced);
        let updated = sources();
        assert_eq!(updated, [initial[0], Source::Rendered(stamp), initial[2]]);
        let again = [95, 95, 95, 255].repeat(64 * 64);
        assert!(s.set_model_texture(0, 1, again.clone()));
        assert_eq!(sources()[1], Source::Pending(Some(stamp)));
        // The live viewport also consumes the actual queued map, even with no tile read
        // or channel change. Only its own exact rendered receipt advances.
        frame(&s, 200);
        let after = sources();
        let stamp2 = version(after[1]);
        assert_eq!(stamp2.canvas, stamp.canvas);
        assert_ne!(stamp2.pixels, stamp.pixels);
        assert_eq!([after[0], after[2]], [initial[0], initial[2]]);
        assert_eq!(s.desktop_channel_layer_thumbnail(0, 1, base, 64, after[1]).unwrap().1.rgba, again);
        assert_eq!((s.texture_set(), s.model_channel()), (0, 0));
        assert_eq!(s.shared.lock().gpu.as_ref().unwrap().errors(), 0);
    }

    #[test]
    fn actual_model_channel_switch_recomposites_shared_settings_without_retiring_history() {
        use std::path::PathBuf;

        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
        let raw = [[44, 112, 200, 255], [73, 73, 73, 255], [181, 181, 181, 255]].map(|p| p.repeat(64 * 64));
        for (channel, pixels) in raw.iter().enumerate() {
            assert!(s.set_model_texture(0, channel as u32, pixels.clone()));
        }
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MODEL CHANNEL COMPOSITE GPU");
        }
        let base = s.shared.lock().doc.current();
        let read = |channel: usize, expected: &[u8], visible: bool, opacity: f32| {
            s.set_model_channel(channel as u32);
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            assert_eq!(st.doc.layers().len(), 1, "one layer, so no surrounding composite caches");
            let layer = st.doc.layer(base).unwrap();
            assert_eq!((layer.visible, layer.opacity), (visible, opacity));
            assert!(!st.doc.background_visible);
            let gpu = st.gpu.as_ref().unwrap().clone();
            let canvas = st.canvas.as_mut().unwrap();
            canvas.render_finished(&gpu, &mut st.doc);
            assert_eq!(canvas.read_layer(&gpu, base).unwrap(), raw[channel], "raw channel {channel}");
            assert_eq!(canvas.read_composite(&gpu).unwrap(), expected, "composited channel {channel}");
        };
        // Warm each actual waiting texture and leave genuine, independent document
        // steps on it. No new layer ID or raw paint is introduced by these steps.
        for (channel, pixels) in raw.iter().enumerate() {
            read(channel, pixels, true, 1.0);
            assert!(s.set_layer_opacity(base.0, 0.0, true));
            assert!(s.set_layer_opacity(base.0, 1.0, true));
            read(channel, pixels, true, 1.0);
        }
        type History = (u64, u64, u64, (usize, usize), Option<u64>, Option<u64>);
        let history = || -> [History; 3] {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            std::array::from_fn(|k| {
                let c = if k == scene.channel {
                    st.canvas.as_deref().unwrap()
                } else if k == 0 {
                    scene.sets[0].as_ref().unwrap().canvas.as_deref().unwrap()
                } else {
                    scene.channels[0][k - 1].as_ref().unwrap().canvas.as_deref().unwrap()
                };
                (c.id(), c.steps_made(), c.strokes_ended(), c.steps_ahead(), c.undo_step(), c.redo_step())
            })
        };
        assert!(history().iter().all(|h| h.4.is_some()), "each native channel has actual retained history");
        s.set_model_channel(0);
        let clear = vec![0; 64 * 64 * 4];
        let under = [[255, 255, 255, 255], [255, 255, 255, 255], [0, 0, 0, 255]].map(|p| p.repeat(64 * 64));
        let dir = std::env::temp_dir().join(format!("menrva-model-shared-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let export = |folder: &str, expected: &[Vec<u8>; 3]| {
            let paths = s.export_model_textures(dir.join(folder).to_string_lossy().into_owned()).unwrap();
            assert_eq!(paths.len(), 3);
            for (channel, label) in ["Color", "Roughness", "Metallic"].into_iter().enumerate() {
                let path = paths.iter().find(|p| p.ends_with(&format!("-{label}.png"))).unwrap();
                let pixels = crate::project::layer_png(&std::fs::read(path).unwrap(), 64, 64).unwrap();
                assert_eq!(pixels, expected[channel], "exported channel {channel}");
            }
        };
        // Hide and reveal by visibility, then hide and reveal again by opacity.
        // In each case the same warm Canvas owners must recompose their old Raw
        // bytes, retain their exact step identities, and export the adopted picture.
        for (i, (visible, opacity)) in [(false, 1.0), (true, 1.0), (true, 0.0), (true, 1.0)].into_iter().enumerate() {
            assert_eq!(s.model_channel(), 0);
            let prior = history();
            if i < 2 {
                assert!(s.set_layer_visible(base.0, visible));
            } else {
                assert!(s.set_layer_opacity(base.0, opacity, true));
            }
            let shown = visible && opacity > 0.0;
            // Count the explicit Color edit after its queued history
            // production, before measuring the read-only channel switches.
            read(0, if shown { &raw[0] } else { &clear }, visible, opacity);
            let before = history();
            assert_eq!(
                before[0],
                (prior[0].0, prior[0].1 + 1, prior[0].2, (prior[0].3.0 + 1, 0), Some(prior[0].1 + 1), None)
            );
            assert_eq!(before[1..], prior[1..]);
            for channel in [1, 2, 0] {
                read(channel, if shown { &raw[channel] } else { &clear }, visible, opacity);
                assert_eq!(history(), before, "switching with identical topology must keep actual history owners");
            }
            export(&format!("step-{i}"), if shown { &raw } else { &under });
            assert_eq!(history(), before);
        }
        assert_eq!(s.shared.lock().gpu.as_ref().unwrap().errors(), 0);
    }

    #[test]
    fn actual_model_export_adopts_matching_settings_without_switching_or_altering_owners() {
        use std::path::PathBuf;

        let two = CUBE.replacen("f 1/1", "usemtl front\nf 1/1", 1).replacen("f 1/1 2/2", "usemtl sides\nf 1/1 2/2", 1);
        let s = CanvasSession::open_model(two.into_bytes(), "two.obj".into(), Vec::new(), "Two".into(), 64).unwrap();
        let raw = [
            [[23, 67, 123, 255], [41, 41, 41, 255], [111, 111, 111, 255]],
            [[171, 42, 13, 255], [78, 78, 78, 255], [201, 201, 201, 255]],
        ]
        .map(|part| part.map(|p| p.repeat(64 * 64)));
        assert_eq!(s.model_info().unwrap().texture_sets, ["front", "sides"]);
        for (part, maps) in raw.iter().enumerate() {
            for (channel, pixels) in maps.iter().enumerate() {
                assert!(s.set_model_texture(part as u32, channel as u32, pixels.clone()));
            }
        }
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MODEL EXPORT SHARED SETTINGS GPU");
        }
        let base = s.shared.lock().doc.current();
        // Warm all six exact owners and let each retain real document steps. Their
        // unchanged topology then permits only the read-only composite path.
        for part in 0..2 {
            s.choose_texture_set(part);
            for channel in 0..3 {
                s.set_model_channel(channel);
                assert!(s.set_layer_opacity(base.0, 0.0, true));
                assert!(s.set_layer_opacity(base.0, 1.0, true));
                frame(&s, 200);
            }
        }
        s.choose_texture_set(0);
        s.set_model_channel(0);
        assert!(s.set_layer_visible(base.0, false));
        // Inactive part 0 has a parked Color authority while its grey maps still
        // show their former visible layer. Part 1 instead has active Roughness.
        s.choose_texture_set(1);
        s.set_model_channel(1);
        assert!(s.set_layer_opacity(base.0, 0.0, true));

        #[derive(Debug, PartialEq)]
        struct Owner {
            doc: super::Document,
            id: u64,
            history: (u64, u64, (usize, usize), Option<u64>, Option<u64>),
            raw: Vec<u8>,
            composite: Vec<u8>,
        }
        let owners = |settle: bool| {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap().clone();
            let scene = st.scene.as_mut().unwrap();
            let (current, channel) = (scene.current, scene.channel);
            let keep = |doc: &mut super::Document, c: &mut super::Canvas| {
                if settle {
                    c.render_finished(&gpu, doc);
                }
                Owner {
                    doc: doc.clone(),
                    id: c.id(),
                    history: (c.steps_made(), c.strokes_ended(), c.steps_ahead(), c.undo_step(), c.redo_step()),
                    raw: c.read_layer(&gpu, base).unwrap(),
                    composite: c.read_composite(&gpu).unwrap(),
                }
            };
            let mut out = Vec::new();
            for (p, part_raw) in raw.iter().enumerate() {
                for (k, pixels) in part_raw.iter().enumerate() {
                    let entry = if (p, k) == (current, channel) {
                        keep(&mut st.doc, st.canvas.as_deref_mut().unwrap())
                    } else {
                        let set = scene.slot(p, k).unwrap().as_mut().unwrap();
                        keep(&mut set.doc, set.canvas.as_deref_mut().unwrap())
                    };
                    assert_eq!(&entry.raw, pixels);
                    assert!(entry.history.3.is_some(), "real retained step on every map");
                    out.push(entry);
                }
            }
            out
        };
        let before = owners(true);
        let clear = vec![0; 64 * 64 * 4];
        assert_eq!(before[0].composite, clear);
        assert_eq!(before[1].composite, raw[0][1]);
        assert_eq!(before[2].composite, raw[0][2]);
        assert_eq!(before[3].composite, raw[1][0]);
        assert_eq!(before[4].composite, clear);
        assert_eq!(before[5].composite, raw[1][2]);
        let selection = (s.texture_set(), s.model_channel(), s.channel_tile_chosen(), s.edits());
        assert_eq!((selection.0, selection.1), (1, 1));
        let under = [[255, 255, 255, 255], [255, 255, 255, 255], [0, 0, 0, 255]].map(|p| p.repeat(64 * 64));
        let dir = std::env::temp_dir().join(format!("menrva-model-shared-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let export = |folder: &str, second: &[Vec<u8>; 3]| {
            let output = dir.join(folder);
            let paths = s.export_model_textures(output.to_string_lossy().into_owned()).unwrap();
            assert_eq!(paths.len(), 6);
            for (part, name) in ["front", "sides"].into_iter().enumerate() {
                for (channel, label) in ["Color", "Roughness", "Metallic"].into_iter().enumerate() {
                    let p = output.join(format!("{name}-{label}.png"));
                    let bytes = std::fs::read(p).unwrap();
                    let want = if part == 0 { &under[channel] } else { &second[channel] };
                    assert_eq!(&crate::project::layer_png(&bytes, 64, 64).unwrap(), want);
                }
            }
        };
        export("hidden", &under);
        assert_eq!((s.texture_set(), s.model_channel(), s.channel_tile_chosen(), s.edits()), selection);
        // No rendering in this read: even the pre-existing parked composites
        // themselves must already have been restored, not only their documents.
        assert_eq!(owners(false), before);
        assert!(s.set_layer_opacity(base.0, 1.0, true));
        let before = owners(true);
        export("second-visible", &raw[1]);
        assert_eq!(owners(false), before);
        assert_eq!((s.texture_set(), s.model_channel()), (1, 1));
        assert_eq!(s.shared.lock().gpu.as_ref().unwrap().errors(), 0);
    }

    #[test]
    fn actual_model_viewport_adopts_shared_settings_before_channel_binding_without_extra_steps() {
        // Two separate complete cubes, not a split single cube whose second
        // material could be on a face that the default camera cannot see.
        const TWO: &str = "v -3 -1 -1\nv -1 -1 -1\nv -1 1 -1\nv -3 1 -1\n\
                           v -3 -1 1\nv -1 -1 1\nv -1 1 1\nv -3 1 1\n\
                           v 1 -1 -1\nv 3 -1 -1\nv 3 1 -1\nv 1 1 -1\n\
                           v 1 -1 1\nv 3 -1 1\nv 3 1 1\nv 1 1 1\n\
                           vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n\
                           usemtl left\nf 1/1 4/4 3/3 2/2\nf 5/1 6/2 7/3 8/4\nf 4/1 8/2 7/3 3/4\n\
                           f 2/1 3/2 7/3 6/4\nf 1/1 5/2 8/3 4/4\nf 1/1 2/2 6/3 5/4\n\
                           usemtl right\nf 9/1 12/4 11/3 10/2\nf 13/1 14/2 15/3 16/4\nf 12/1 16/2 15/3 11/4\n\
                           f 10/1 11/2 15/3 14/4\nf 9/1 13/2 16/3 12/4\nf 9/1 10/2 14/3 13/4\n";
        let make = || {
            CanvasSession::open_model(TWO.as_bytes().to_vec(), "two.obj".into(), Vec::new(), "Two".into(), 64).unwrap()
        };
        let s = make();
        let raw: [[Vec<u8>; 3]; 2] = [
            [[166, 23, 98, 255], [55, 55, 55, 255], [179, 179, 179, 255]],
            [[18, 141, 217, 255], [102, 102, 102, 255], [207, 207, 207, 255]],
        ]
        .map(|part| part.map(|p| p.repeat(64 * 64)));
        let clear = vec![0u8; 64 * 64 * 4];
        let load = |s: &CanvasSession, maps: &[[&[u8]; 3]; 2]| {
            for (part, channels) in maps.iter().enumerate() {
                for (channel, rgba) in channels.iter().enumerate() {
                    assert!(s.set_model_texture(part as u32, channel as u32, rgba.to_vec()));
                }
            }
        };
        load(&s, &raw.each_ref().map(|part| part.each_ref().map(Vec::as_slice)));
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MATCHING MODEL VIEWPORT GPU");
        }
        let gpu = s.shared.lock().gpu.as_ref().unwrap().clone();
        // Independently render the exact same geometry/camera/lights with explicit
        // transparent texture bytes where the model should show its own material.
        // No shared-metadata propagation is involved in these reference frames.
        let control = |maps: [[&[u8]; 3]; 2]| {
            let other = make();
            load(&other, &maps);
            {
                let mut st = other.shared.lock();
                st.window_size = (200, 200);
                st.gpu = Some(gpu.clone());
                st.ensure_canvas();
            }
            frame_pixels(&other, 128)
        };
        let half = control([[clear.as_slice(); 3], raw[1].each_ref().map(Vec::as_slice)]);
        let none = control([[clear.as_slice(); 3]; 2]);
        assert_ne!(half, none, "a painted second part visibly differs from model material");
        assert_ne!(frame_pixels(&s, 128), half);
        let base = s.shared.lock().doc.current();
        // Warm the six actual channel owners and give each genuine retained
        // document history without changing the final paint or topology.
        for part in 0..2 {
            s.choose_texture_set(part);
            for channel in 0..3 {
                s.set_model_channel(channel);
                assert!(s.set_layer_opacity(base.0, 0.0, true));
                assert!(s.set_layer_opacity(base.0, 1.0, true));
                frame(&s, 128);
            }
        }
        #[derive(Debug, PartialEq)]
        struct Owner {
            doc: super::Document,
            id: u64,
            history: (u64, u64, (usize, usize), Option<u64>, Option<u64>),
            raw: Vec<u8>,
            composite: Vec<u8>,
            composites: u64,
        }
        let owners = || {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let scene = st.scene.as_mut().unwrap();
            let (current, channel) = (scene.current, scene.channel);
            let keep = |doc: &super::Document, c: &super::Canvas| Owner {
                doc: doc.clone(),
                id: c.id(),
                history: (c.steps_made(), c.strokes_ended(), c.steps_ahead(), c.undo_step(), c.redo_step()),
                raw: c.read_layer(&gpu, base).unwrap(),
                composite: c.read_composite(&gpu).unwrap(),
                composites: c.composites(),
            };
            let mut found = Vec::new();
            for (p, part_raw) in raw.iter().enumerate() {
                for (k, pixels) in part_raw.iter().enumerate() {
                    let entry = if (p, k) == (current, channel) {
                        keep(&st.doc, st.canvas.as_deref().unwrap())
                    } else {
                        let set = scene.slot(p, k).unwrap().as_ref().unwrap();
                        keep(&set.doc, set.canvas.as_deref().unwrap())
                    };
                    assert_eq!(&entry.raw, pixels);
                    assert!(entry.history.3.is_some());
                    found.push(entry);
                }
            }
            (found, scene.view.as_ref().unwrap().texels_drawn())
        };
        let (original, _) = owners();
        // Depart part 0 without an intervening viewport frame. Its Color document
        // is authoritative, but both old grey composites were visibly painted.
        s.choose_texture_set(0);
        s.set_model_channel(0);
        assert!(s.set_layer_visible(base.0, false));
        s.choose_texture_set(1);
        s.set_model_channel(1);
        let (before, _) = owners();
        assert_eq!(before[1].composite, raw[0][1]);
        assert_eq!(before[2].composite, raw[0][2]);
        assert_eq!(frame_pixels(&s, 128), half, "inactive part's grey maps adopt parked Color settings");
        let check = |after: &[Owner], second_visible: bool, second_opacity: f32| {
            for (i, item) in after.iter().enumerate() {
                let (part, channel) = (i / 3, i % 3);
                let (visible, opacity) = if part == 0 { (false, 1.0) } else { (second_visible, second_opacity) };
                let mut expected_doc = original[i].doc.clone();
                assert!(expected_doc.set_visible(base, visible));
                assert!(expected_doc.set_opacity(base, opacity));
                assert_eq!(item.doc, expected_doc, "channel's exact non-picture state and shared metadata: {i}");
                assert_eq!(item.id, original[i].id);
                assert_eq!(&item.raw, &raw[part][channel]);
                let expected = if visible && opacity > 0.0 { &raw[part][channel] } else { &clear };
                assert_eq!(&item.composite, expected, "actual composite {i}");
                if i != 0 && i != 4 {
                    assert_eq!(item.history, original[i].history, "waiting channel history {i}");
                }
            }
            assert_eq!((s.texture_set(), s.model_channel()), (1, 1));
        };
        check(&owners().0, true, 1.0);
        // Current part's active Roughness supplies its shared layer settings;
        // its Color mip input and Metallic texture are both parked.
        assert!(s.set_layer_visible(base.0, false));
        assert_eq!(frame_pixels(&s, 128), none);
        check(&owners().0, false, 1.0);
        assert!(s.set_layer_visible(base.0, true));
        assert_eq!(frame_pixels(&s, 128), half);
        let (before_drag, _) = owners();
        assert!(s.set_layer_opacity(base.0, 0.0, false));
        assert_eq!(frame_pixels(&s, 128), none, "uncommitted drag already shown");
        let (dragged, mip_work) = owners();
        check(&dragged, true, 0.0);
        assert_eq!(dragged[4].history, before_drag[4].history);
        assert_eq!(frame_pixels(&s, 128), none);
        let (same, next_mip_work) = owners();
        assert_eq!(next_mip_work, mip_work, "unchanged frame does not rebuild albedo mips");
        for i in [0, 1, 2, 3, 5] {
            assert_eq!(same[i], dragged[i], "unchanged waiting channel did no extra composites");
        }
        assert!(s.set_layer_opacity(base.0, 0.0, true));
        assert_eq!(frame_pixels(&s, 128), none);
        let committed = owners().0;
        assert_eq!(committed[4].history.0, before_drag[4].history.0 + 1);
        assert!(s.undo().is_some());
        assert_eq!(frame_pixels(&s, 128), half);
        check(&owners().0, true, 1.0);
        assert!(s.redo().is_some());
        assert_eq!(frame_pixels(&s, 128), none);
        check(&owners().0, true, 0.0);

        // A real newly added layer makes the two parked topologies different:
        // this exact-settings path does not allocate or retire their layers.
        let (before_structure, _) = owners();
        let added = s.add_layer();
        assert!(added != 0 && added != base.0);
        assert_eq!(s.shared.lock().doc.layers().len(), 2);
        assert!(s.set_layer_visible(base.0, false));
        let _ = frame_pixels(&s, 128);
        let (after_structure, _) = owners();
        assert_eq!(after_structure[3], before_structure[3]);
        assert_eq!(after_structure[5], before_structure[5]);
    }

    #[test]
    fn actual_glb_export_keeps_two_named_asymmetric_shared_material_runs() {
        let source = "v -1 -1 0
v 0 -1 0
v -1 0 0
v 0 0 0
v 1 0 0
v 1 2 0
v 0 1 0
vt 0 0
vt 0.25 0
vt 0 0.25
vt 0.5 0.5
vt 0.75 0.5
vt 0.75 1
vt 0.5 0.75
vn 0 0 1
vn 0 1 0
usemtl Shared
o Lower Panel
f 1/1/1 2/2/1 3/3/1
o Tall Fin
f 4/4/2 5/5/2 6/6/2 7/7/2
";
        let mesh = menrva_engine::mesh::read_obj(source, None).unwrap();
        let s = CanvasSession::open_model(
            source.as_bytes().to_vec(),
            "shared.obj".into(),
            Vec::new(),
            "Shared objects".into(),
            64,
        )
        .unwrap();
        let before = s.model_info().unwrap();
        assert_eq!(before.texture_sets, ["Shared"]);
        assert_eq!(
            before.submeshes.iter().map(|m| (m.name.as_str(), m.texture_set)).collect::<Vec<_>>(),
            [("Lower Panel", 0), ("Tall Fin", 0)]
        );
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE GLB SHARED OBJECTS GPU");
        }
        frame(&s, 200);
        let path = std::env::temp_dir().join(format!("menrva-glb-shared-objects-{}.glb", std::process::id()));
        s.export_model_glb(path.to_string_lossy().into_owned()).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(&bytes[0..4], b"glTF");
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!(word(4), 2);
        assert_eq!(word(8), bytes.len());
        let len = word(12);
        assert_eq!(&bytes[16..20], b"JSON");
        let doc: serde_json::Value = serde_json::from_slice(&bytes[20..20 + len]).unwrap();
        assert_eq!(&bytes[24 + len..28 + len], b"BIN\0");
        let bin = &bytes[28 + len..];
        assert_eq!(word(20 + len), bin.len());
        assert_eq!(doc["scenes"][0]["nodes"], serde_json::json!([0, 1]));
        assert_eq!(doc["materials"].as_array().unwrap().len(), 1);
        assert_eq!(doc["materials"][0]["name"], "Shared");
        assert_eq!(doc["images"].as_array().unwrap().len(), 2);

        let view_bytes = |view: usize| {
            let v = &doc["bufferViews"][view];
            let offset = v["byteOffset"].as_u64().unwrap() as usize;
            let count = v["byteLength"].as_u64().unwrap() as usize;
            &bin[offset..offset + count]
        };
        let accessor_bytes = |i: usize, stride: usize| {
            let a = &doc["accessors"][i];
            let view = view_bytes(a["bufferView"].as_u64().unwrap() as usize);
            let offset = a["byteOffset"].as_u64().unwrap_or(0) as usize;
            let count = a["count"].as_u64().unwrap() as usize;
            &view[offset..offset + count * stride]
        };
        let position = accessor_bytes(0, 12);
        let normal = accessor_bytes(1, 12);
        let uv = accessor_bytes(2, 8);
        let words = |bytes: &[u8]| bytes.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect::<Vec<_>>();
        let mut index_view = None;
        for (i, m) in mesh.submeshes.iter().enumerate() {
            assert_eq!(doc["nodes"][i], serde_json::json!({ "mesh": i, "name": m.name }));
            assert_eq!(doc["meshes"][i]["name"].as_str(), Some(m.name.as_str()));
            let prim = &doc["meshes"][i]["primitives"][0];
            assert_eq!(doc["meshes"][i]["primitives"].as_array().unwrap().len(), 1);
            assert_eq!(prim["material"], 0);
            assert_eq!(prim["attributes"], serde_json::json!({ "POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2 }));
            let idx = prim["indices"].as_u64().unwrap() as usize;
            let v = doc["accessors"][idx]["bufferView"].as_u64().unwrap();
            assert_eq!(*index_view.get_or_insert(v), v, "the parts' index bytes are shared");
            let expected: Vec<_> = mesh.triangles[m.first..m.first + m.count].iter().flatten().copied().collect();
            assert_eq!(words(accessor_bytes(idx, 4)), expected);
            for k in expected.into_iter().map(|k| k as usize) {
                let vert = mesh.vertices[k];
                assert_eq!(words(&position[k * 12..k * 12 + 12]), vert.position.map(f32::to_bits));
                assert_eq!(words(&normal[k * 12..k * 12 + 12]), vert.normal.map(f32::to_bits));
                assert_eq!(words(&uv[k * 8..k * 8 + 8]), [vert.uv[0].to_bits(), (1.0 - vert.uv[1]).to_bits()]);
            }
        }
        let material = &doc["materials"][0]["pbrMetallicRoughness"];
        let png_bytes = |key: &str| {
            let texture = material[key]["index"].as_u64().unwrap() as usize;
            let source = doc["textures"][texture]["source"].as_u64().unwrap() as usize;
            assert_eq!(doc["images"][source]["mimeType"], "image/png");
            view_bytes(doc["images"][source]["bufferView"].as_u64().unwrap() as usize)
        };
        for key in ["baseColorTexture", "metallicRoughnessTexture"] {
            let mut reader = png::Decoder::new(std::io::Cursor::new(png_bytes(key))).read_info().unwrap();
            assert_eq!((reader.info().width, reader.info().height), (64, 64));
            let mut px = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut px).unwrap();
            assert!(px.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
            if key == "metallicRoughnessTexture" {
                assert!(px.as_chunks::<4>().0.iter().all(|p| p[1] == 255 && p[2] == 0));
            }
        }
        assert_eq!(s.model_info().unwrap(), before);
        eprintln!("NATIVE GLB SHARED OBJECTS EXECUTED: exact flat runs, corners, shared material and image buffers");
    }

    #[test]
    fn actual_usdz_export_and_reopen_retains_authored_polygon_corner_normals() {
        let source = "v -1 -1 0
v 0 -1 0
v -1 0 0
v 0 0 0
v 1 0 0
v 1 2 0
v 0 1 0
vt 0 0
vt 0.25 0
vt 0 0.25
vt 0.5 0.5
vt 0.75 0.5
vt 0.75 1
vt 0.5 0.75
vn 0 0 1
vn 0 1 0
usemtl Shared
o Lower
f 1/1/1 2/2/1 3/3/1
o Tall
f 4/4/2 5/5/2 6/6/2 7/7/2
";
        let original = menrva_engine::mesh::read_obj(source, None).unwrap();
        let s = CanvasSession::open_model(
            source.as_bytes().to_vec(),
            "shared.obj".into(),
            Vec::new(),
            "Authored normals".into(),
            64,
        )
        .unwrap();
        let before = s.model_info().unwrap();
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE USDZ AUTHORED NORMALS GPU");
        }
        frame(&s, 200);
        let path = std::env::temp_dir().join(format!("menrva-usdz-authored-normals-{}.usdz", std::process::id()));
        s.export_model_usdz(path.to_string_lossy().into_owned()).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let reopened = CanvasSession::open_model(bytes, "own.usdz".into(), Vec::new(), "Reopened".into(), 64).unwrap();
        let guard = reopened.shared.lock();
        let mesh = &guard.scene.as_ref().unwrap().mesh;
        assert_eq!(mesh.parts, original.parts);
        assert_eq!(mesh.triangles.len(), original.triangles.len());
        for (a, b) in mesh.triangles.iter().zip(&original.triangles) {
            let corners = |m: &menrva_engine::mesh::Mesh, t: &[u32; 3]| t.map(|i| m.vertices[i as usize]);
            assert_eq!(corners(mesh, a), corners(&original, b));
        }
        assert_eq!(mesh.vertices[mesh.triangles[1][0] as usize].normal, [0.0, 1.0, 0.0]);
        assert_eq!(s.model_info().unwrap(), before);
        eprintln!("NATIVE USDZ AUTHORED NORMALS EXECUTED: real export and model reopen retain exact corner attributes");
    }

    #[test]
    fn a_model_exports_as_a_glb_for_viewers() {
        let two = CUBE.replacen("f 1/1", "usemtl front\nf 1/1", 1).replacen("f 1/1 2/2", "usemtl sides\nf 1/1 2/2", 1);
        let s = CanvasSession::open_model(two.into_bytes(), "two.obj".into(), Vec::new(), "Two".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        let path = std::env::temp_dir().join(format!("procraft-glb-{}.glb", std::process::id()));
        s.export_model_glb(path.to_string_lossy().into_owned()).unwrap();
        let glb = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(&glb[0..4], b"glTF");
        let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let doc: serde_json::Value = serde_json::from_slice(&glb[20..20 + json_len]).unwrap();
        let bin = &glb[20 + json_len + 8..];
        assert_eq!(doc["materials"].as_array().unwrap().len(), 2);
        assert_eq!(doc["materials"][0]["name"], "front");
        // the roughness (1, as nothing says otherwise) in green and the metalness (0) in blue
        let texture =
            doc["materials"][0]["pbrMetallicRoughness"]["metallicRoughnessTexture"]["index"].as_u64().unwrap();
        let source = doc["textures"][texture as usize]["source"].as_u64().unwrap() as usize;
        let view = &doc["bufferViews"][doc["images"][source]["bufferView"].as_u64().unwrap() as usize];
        let offset = view["byteOffset"].as_u64().unwrap() as usize;
        let png = &bin[offset..offset + view["byteLength"].as_u64().unwrap() as usize];
        let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
        let mut px = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut px).unwrap();
        assert!(px.chunks(4).all(|p| p[1] == 255 && p[2] == 0), "{:?}", &px[..4]);
    }

    #[test]
    fn a_saved_model_exports_once_opened_again() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        dab(&s);
        let dir = std::env::temp_dir().join(format!("procraft-reopen-model-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        s.save(dir.join("a").to_string_lossy().into_owned()).unwrap();
        let again = CanvasSession::open(dir.join("a").to_string_lossy().into_owned()).unwrap();
        assert!(shown(&again));
        frame(&again, 200);
        let zip = dir.join("cube.zip").to_string_lossy().into_owned();
        again.export_model_obj(zip).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_model_saves_with_each_texture_set_and_how_it_was_seen() {
        // the cube's front, top and back in one material, its bottom and sides in another
        let two = CUBE.replacen("f 1/1", "usemtl front\nf 1/1", 1).replacen("f 1/1 2/2", "usemtl sides\nf 1/1 2/2", 1);
        let s = CanvasSession::open_model(two.into_bytes(), "two.OBJ".into(), Vec::new(), "Two".into(), 128).unwrap();
        assert_eq!(s.model_info().unwrap().texture_sets, ["front", "sides"]);
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        dab(&s);
        let front = painted(&s);
        assert!(front > 20, "{front}");
        // the right side turned to face the camera, painted in its own set
        s.choose_texture_set(1);
        assert_eq!(s.texture_set(), 1);
        assert_eq!(painted(&s), 0);
        s.turn_model(-100.0, 0.0);
        frame(&s, 200);
        dab(&s);
        let side = painted(&s);
        assert!(side > 20, "{side}");

        let dir = std::env::temp_dir().join(format!("procraft-model-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!s.paint_through());
        s.set_paint_through(true);
        let sky = menrva_engine::environment::write_hdr(&menrva_engine::environment::Equirect::uniform([0.5; 3]));
        assert!(s.set_model_environment("coast".into(), sky));
        assert_eq!(s.model_exposure(), 1.0);
        s.set_model_exposure(9.0);
        assert_eq!(s.model_exposure(), 5.0);
        s.set_model_exposure(0.4);
        assert!(s.model_environment_shown());
        s.set_model_environment_shown(false);
        frame(&s, 200);
        s.save(dir.to_string_lossy().into_owned()).unwrap();
        for file in ["model.obj", "thumbnail.png", "artwork.json", "sets/0"] {
            assert!(dir.join(file).exists(), "{file}");
        }
        let again = CanvasSession::open(dir.to_string_lossy().into_owned()).unwrap();
        assert_eq!(again.model_info().unwrap().texture_sets, ["front", "sides"]);
        assert_eq!(again.texture_set(), 1);
        assert!(shown(&again));
        assert_eq!(painted(&again), side);
        assert!(again.paint_through());
        assert_eq!(again.model_environment().as_deref(), Some("coast"));
        assert_eq!(again.model_exposure(), 0.4);
        assert!(!again.model_environment_shown());
        // seen as it was left: the side still faces the camera
        let turn = |s: &CanvasSession| s.shared.lock().scene.as_ref().and_then(|sc| sc.orbit()).unwrap().rotation;
        assert!(turn(&again).iter().zip(turn(&s)).all(|(a, b)| (a - b).abs() < 1e-6));
        frame(&again, 200);
        // and painted on again, elsewhere
        again.stroke_begin(PointerKind::Stylus, vec![sample(80.0, 80.0, 0.0)]);
        again.stroke_end(vec![sample(120.0, 80.0, 50.0)]);
        frame(&again, 200);
        let more = painted(&again);
        assert!(more > side, "{more} after {side}");
        again.choose_texture_set(0);
        assert_eq!(painted(&again), front);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_texture_set_gone_back_to_and_not_painted_on_is_saved_as_itself() {
        // the cube's front, top and back in one material, its bottom and sides in another
        let two = CUBE.replacen("f 1/1", "usemtl front\nf 1/1", 1).replacen("f 1/1 2/2", "usemtl sides\nf 1/1 2/2", 1);
        let s = CanvasSession::open_model(two.into_bytes(), "two.obj".into(), Vec::new(), "Two".into(), 128).unwrap();
        if !shown(&s) {
            return;
        }
        let dir = std::env::temp_dir().join(format!("procraft-model-sets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let save = || s.save(dir.to_string_lossy().into_owned()).unwrap();
        let base = |s: &CanvasSession| {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let id = st.doc.layers().first().unwrap().id;
            let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
            canvas.render(gpu, &mut st.doc, None);
            canvas.read_layer(gpu, id).unwrap()
        };
        frame(&s, 200);
        dab(&s);
        let front = base(&s);
        save();
        // the other set painted on, and saved
        let edits = s.edits();
        s.choose_texture_set(1);
        assert!(s.edits() > edits, "something to save");
        s.turn_model(-100.0, 0.0);
        frame(&s, 200);
        dab(&s);
        let side = base(&s);
        assert!(side != front);
        save();
        // back to the first, only looked at
        let (edits, revision) = (s.edits(), s.info().revision);
        s.choose_texture_set(0);
        assert!(s.edits() > edits && s.info().revision > revision, "something to save, and newly counted");
        frame(&s, 200);
        save();
        let again = CanvasSession::open(dir.to_string_lossy().into_owned()).unwrap();
        assert!(shown(&again));
        frame(&again, 200);
        assert_eq!(again.texture_set(), 0);
        assert!(base(&again) == front, "the first set is still its own");
        again.choose_texture_set(1);
        assert!(base(&again) == side, "and the other");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A document rename can fail after the model's main Color PNG has really
    /// been placed. Its old hash is not a receipt for that file; an actual Undo
    /// to the former color must rewrite it even when Roughness is active at save.
    #[test]
    fn actual_partial_model_document_publication_retries_undone_color() {
        use std::path::PathBuf;
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Partial model save".into(), 64)
            .unwrap();
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE PARTIAL MODEL DOCUMENT PUBLICATION");
        }
        frame(&s, 200);
        let id = s.shared.lock().doc.current();
        let old_color = [210, 31, 57, 255].repeat(64 * 64);
        let next_color = [21, 173, 97, 255].repeat(64 * 64);
        let rough = [83, 83, 83, 255].repeat(64 * 64);
        let replace = |channel, rgba: &Vec<u8>| {
            assert!(s.replace_material_map(
                id.0,
                channel,
                crate::layers::ThumbnailImage { width: 64, height: 64, rgba: rgba.clone() },
            ));
        };
        replace(0, &old_color);
        replace(1, &rough);
        frame(&s, 200);
        let dir = std::env::temp_dir().join(format!(
            "menrva-model-partial-document-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let path = dir.to_string_lossy().into_owned();
        let color_path = crate::project::layer_path(&dir, id);
        let file = || std::fs::read(&color_path).unwrap();
        let raw = || crate::project::layer_png(&file(), 64, 64).unwrap();
        let known = || s.shared.saving.lock().unwrap_or_else(std::sync::PoisonError::into_inner).known(&dir);
        s.save(path.clone()).unwrap();
        assert_eq!(raw(), old_color);
        let old_file = file();
        let old_known = known();
        let old_edits = s.edits_saved();
        let rough_file = dir.join("sets/0/c1").join(format!("{}.png", id.0));
        let old_rough = std::fs::read(&rough_file).unwrap();
        replace(0, &next_color);
        s.set_model_channel(1);
        frame(&s, 200);
        let steps = s.steps_ahead();
        let doc = dir.join("artwork.json");
        let held = dir.join("fixture-held-document.json");
        let old_doc = std::fs::read(&doc).unwrap();
        std::fs::rename(&doc, &held).unwrap();
        std::fs::create_dir(&doc).unwrap();

        assert!(s.save(path.clone()).is_err());
        assert_eq!(raw(), next_color, "the main Color rename really preceded the failing document rename");
        assert!(doc.is_dir());
        assert_eq!(std::fs::read(&held).unwrap(), old_doc);
        assert_eq!(s.model_channel(), 1);
        assert_eq!(s.steps_ahead(), steps);
        assert_eq!(s.edits_saved(), old_edits);
        let mut expected = old_known.clone();
        expected.remove(&id);
        assert_eq!(known(), expected);
        std::fs::remove_dir(&doc).unwrap();
        std::fs::rename(&held, &doc).unwrap();

        s.set_model_channel(0);
        assert!(s.undo().is_some(), "undo real map replacement, not a channel choice");
        assert_eq!(s.model_channel(), 0);
        {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap().clone();
            let c = st.canvas.as_mut().unwrap();
            c.render_finished(&gpu, &mut st.doc);
            assert_eq!(c.read_layer(&gpu, id).unwrap(), old_color);
        }
        s.set_model_channel(1);
        s.save(path.clone()).unwrap();
        assert_eq!(s.model_channel(), 1);
        assert_eq!(raw(), old_color);
        assert_eq!(file(), old_file);
        assert_eq!(std::fs::read(&rough_file).unwrap(), old_rough);
        assert_eq!(known(), old_known);
    }

    /// A real corrupted write must not consume the parked Color canvas's dirty ledger.
    /// Retry both explicit save and the idle save path without an intervening paint or
    /// channel change. Equal layer IDs in the other maps are deliberately not dirty.
    #[test]
    fn actual_failed_model_save_retries_parked_color_owner_without_another_edit() {
        use menrva_engine::document::{Document, LayerId};
        use menrva_gpu::Canvas;
        use std::collections::HashSet;
        use std::path::PathBuf;

        type History = (u64, u64, (usize, usize), Option<u64>, Option<u64>);
        #[derive(Debug, PartialEq)]
        struct Map {
            owner: u64,
            raw: Vec<u8>,
            history: History,
            changed: HashSet<LayerId>,
        }
        fn read(c: &mut Canvas, doc: &mut Document, gpu: &Gpu, id: LayerId) -> Map {
            c.render_finished(gpu, doc);
            Map {
                owner: c.id(),
                raw: c.read_layer(gpu, id).unwrap(),
                history: (c.steps_made(), c.strokes_ended(), c.steps_ahead(), c.undo_step(), c.redo_step()),
                changed: c.changed().clone(),
            }
        }
        #[derive(Debug, PartialEq)]
        struct State {
            channel: usize,
            tile: bool,
            current: LayerId,
            revision: u64,
            edits: u64,
            maps: Vec<Map>,
        }
        fn captured(s: &CanvasSession, id: LayerId) -> State {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap().clone();
            let scene = st.scene.as_ref().unwrap();
            let (part, channel, tile) = (scene.current, scene.channel, scene.tile_chosen);
            let mut active = Some(read(st.canvas.as_mut().unwrap(), &mut st.doc, &gpu, id));
            let mut maps = Vec::new();
            for k in 0..3 {
                if k == channel {
                    maps.push(active.take().unwrap());
                } else {
                    let set = st.scene.as_mut().unwrap().slot(part, k).unwrap().as_mut().unwrap();
                    maps.push(read(set.canvas.as_mut().unwrap(), &mut set.doc, &gpu, id));
                }
            }
            assert_eq!(gpu.errors(), 0);
            State { channel, tile, current: st.doc.current(), revision: st.revision, edits: st.edits(), maps }
        }
        let s =
            CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Dirty Color".into(), 64).unwrap();
        if !shown(&s) {
            return eprintln!("SKIPPED NATIVE MODEL DIRTY COLOR RETRY");
        }
        frame(&s, 200);
        let id = s.shared.lock().doc.current();
        let replace = |channel, color: [u8; 4]| {
            assert!(s.replace_material_map(
                id.0,
                channel,
                crate::layers::ThumbnailImage { width: 64, height: 64, rgba: color.repeat(64 * 64) },
            ));
        };
        // Actual distinct layers and undo steps on every material channel.
        replace(0, [210, 31, 57, 255]);
        replace(1, [57, 57, 57, 255]);
        replace(2, [137, 137, 137, 255]);
        replace(2, [172, 172, 172, 255]);
        assert!(s.undo().is_some(), "retain a genuine independent Metallic redo");
        assert_eq!(s.model_channel(), 2);
        s.set_model_channel(1);
        frame(&s, 200);
        let dir = std::env::temp_dir().join(format!(
            "menrva-model-dirty-color-{}-{}",
            std::process::id(),
            crate::gallery::fresh_name()
        ));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let path = dir.to_string_lossy().into_owned();
        s.save(path.clone()).unwrap();
        let color_path = crate::project::layer_path(&dir, id);
        let disk_bytes = || std::fs::read(&color_path).unwrap();
        let disk_raw = || crate::project::layer_png(&disk_bytes(), 64, 64).unwrap();
        let known = || s.shared.saving.lock().unwrap_or_else(std::sync::PoisonError::into_inner).known(&dir);

        // Waiting maps normally keep their dirty sets even after success. The initial
        // save really wrote them; clear only those test ledgers now so marking a wrong
        // equal LayerId would be visible, without touching their pixels or histories.
        {
            let mut st = s.shared.lock();
            let _ = st.canvas.as_mut().unwrap().take_changed();
            let scene = st.scene.as_mut().unwrap();
            let part = scene.current;
            let waiting = scene.slot(part, 2).unwrap().as_mut().unwrap();
            let _ = waiting.canvas.as_mut().unwrap().take_changed();
        }
        for (idle, color) in [(false, [8, 174, 92, 255]), (true, [45, 83, 231, 255])] {
            let old_file = disk_bytes();
            let old_doc = std::fs::read(dir.join("artwork.json")).unwrap();
            let old_known = known();
            let old_revision = s.edits_saved();
            replace(0, color);
            // The actual active owner has different pixels but the same numeric LayerId.
            s.set_model_channel(1);
            frame(&s, 200);
            let before = captured(&s, id);
            assert_eq!(before.channel, 1);
            assert_eq!(before.maps[0].raw, color.repeat(64 * 64));
            assert_ne!(disk_raw(), before.maps[0].raw);
            assert!(before.maps[0].changed.contains(&id));
            assert!(!before.maps[1].changed.contains(&id) && !before.maps[2].changed.contains(&id));
            assert!(before.maps[0].history.0 > 0 && before.maps[1].history.0 > 0 && before.maps[2].history.0 > 0);
            assert!(before.maps[2].history.4.is_some(), "unrelated real redo must remain reachable");
            let failed = {
                let _damaged = crate::project::damaged_writes::in_folder(&dir);
                if idle { s.save_if_idle(path.clone()).map(|_| ()) } else { s.save(path.clone()) }
            };
            assert!(failed.is_err(), "a genuinely corrupted staged layer failed publication (idle={idle})");
            assert_eq!(disk_bytes(), old_file, "the original Color PNG survived the failed write");
            assert_eq!(std::fs::read(dir.join("artwork.json")).unwrap(), old_doc);
            assert_eq!(known(), old_known, "old stored hashes are still correct before renames");
            assert_eq!(s.edits_saved(), old_revision);
            assert_eq!(captured(&s, id), before, "owner, dirty sets, bytes, and history all survive failure");

            // Other maps must not be touched even if an old snapshot names a canvas
            // that has been retired (no equivalent owner can be found).
            s.shared.lock().restore_save_changed(u64::MAX, vec![id]);
            assert_eq!(captured(&s, id), before);
            if idle {
                assert!(s.save_if_idle(path.clone()).unwrap());
            } else {
                s.save(path.clone()).unwrap();
            }
            assert_eq!(disk_raw(), before.maps[0].raw, "retry saved the actual parked Color bytes");
            assert_eq!(known().get(&id), Some(&crate::project::pixels_hash(&before.maps[0].raw)));
            assert_eq!(s.edits_saved(), Some(before.edits));
            let mut expected = before;
            expected.maps[0].changed.clear();
            assert_eq!(captured(&s, id), expected, "only the successfully saved Color dirty ledger was consumed");
        }
    }

    /// A save temporarily switches a material channel to Color, but is not an interactive
    /// layer-panel choice. Verify the real document, raw texture layers, history and saved
    /// owner IDs on both save paths, including a genuinely open-to-read session's refusal.
    #[test]
    fn actual_model_save_and_autosave_keep_material_layer_panel_owners() {
        use menrva_engine::document::{Document, Layer, LayerId, LayerKind, LayerPanelChoices};
        use menrva_gpu::Canvas;
        use std::path::{Path, PathBuf};
        type Raw = Vec<(LayerId, Vec<u8>)>;
        type History = (u64, u64, (usize, usize), Option<u64>, Option<u64>);
        fn read(c: &mut Canvas, doc: &mut Document, gpu: &Gpu) -> (Raw, History) {
            c.render_finished(gpu, doc);
            let raw = doc.pixel_layer_ids().map(|id| (id, c.read_layer(gpu, id).unwrap())).collect();
            (raw, (c.steps_made(), c.strokes_ended(), c.steps_ahead(), c.undo_step(), c.redo_step()))
        }
        #[derive(PartialEq)]
        struct Snapshot {
            channel: usize,
            tile: bool,
            choices: LayerPanelChoices,
            layers: Vec<Layer>,
            all: Vec<(Raw, History)>,
            composite: Vec<u8>,
            revision: u64,
            edits: u64,
        }
        fn snapshot(s: &CanvasSession) -> Snapshot {
            let mut locked = s.shared.lock();
            let st = &mut *locked;
            let gpu = st.gpu.as_ref().unwrap().clone();
            let scene = st.scene.as_ref().unwrap();
            let (channel, part, tile) = (scene.channel, scene.current, scene.tile_chosen);
            let canvas = st.canvas.as_mut().unwrap();
            let mut active = Some(read(canvas, &mut st.doc, &gpu));
            let composite = canvas.read_composite(&gpu).unwrap();
            let mut all = Vec::new();
            for i in 0..3 {
                if i == channel {
                    all.push(active.take().unwrap());
                } else {
                    let set = st.scene.as_mut().unwrap().slot(part, i).unwrap().as_mut().unwrap();
                    let c = set.canvas.as_mut().expect("real canvas for every model material channel");
                    all.push(read(c, &mut set.doc, &gpu));
                }
            }
            assert_eq!(gpu.errors(), 0);
            Snapshot {
                channel,
                tile,
                choices: st.doc.layer_panel_choices(),
                layers: st.doc.layers().to_vec(),
                all,
                composite,
                revision: st.revision,
                edits: st.edits(),
            }
        }
        fn persisted(dir: &Path, channel: usize, current: u64, solo: u64) {
            let bytes = std::fs::read(dir.join("artwork.json")).unwrap();
            let file: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            let color = &file["document"];
            let material = &file["model"]["channels"][0][channel - 1];
            for d in [color, material] {
                assert_eq!(d["current"].as_u64(), Some(current), "exact document current group/mask");
                assert_eq!(d["solo"].as_u64(), Some(solo), "exact saved solo owner");
                assert!(d.get("picked").is_none(), "picked is deliberately session-only, no format change");
            }
        }
        fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
            fn visit(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
                for entry in std::fs::read_dir(dir).unwrap() {
                    let p = entry.unwrap().path();
                    if p.is_dir() {
                        visit(root, &p, out);
                    } else {
                        out.push((p.strip_prefix(root).unwrap().to_path_buf(), std::fs::read(p).unwrap()));
                    }
                }
            }
            let mut out = Vec::new();
            visit(dir, dir, &mut out);
            out.sort_by(|a, b| a.0.cmp(&b.0));
            out
        }
        let s =
            CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Panel owners".into(), 64).unwrap();
        if !shown(&s) {
            return eprintln!("SKIPPED MODEL SAVE PANEL OWNERS NATIVE");
        }
        frame(&s, 200);
        let base = s.shared.lock().doc.current().0;
        let a = s.add_layer();
        let b = s.add_layer();
        assert!(a != 0 && b != 0 && a != b);
        assert!(s.select_layer(a));
        dab(&s);
        assert!(s.pick_layer(b));
        let group = s.group_picked();
        assert_ne!(group, 0);
        let mask = s.add_mask(a).unwrap();
        // Construct genuine grids/layer history in both material channels.
        // All channel structures are synchronized before taking a comparison.
        for channel in [1, 2] {
            s.set_model_channel(channel);
            assert!(s.select_layer(a));
            dab(&s);
        }
        s.choose_channel_tile(1);
        let choose = |s: &CanvasSession, current, solo| {
            assert!(s.select_layer(current));
            // Deliberately pick the upper child before the lower base.
            assert!(s.pick_layer(b));
            assert!(s.pick_layer(base));
            assert!(s.set_solo(Some(solo)));
            frame(s, 200);
            let st = s.shared.lock();
            assert_eq!(st.doc.current(), LayerId(current));
            assert_eq!(st.doc.picked(), [LayerId(base), LayerId(b)]);
            assert_eq!(st.doc.solo, Some(LayerId(solo)));
        };
        let dir = std::env::temp_dir().join(format!(
            "menrva-model-save-panel-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let path = dir.to_string_lossy().into_owned();
        choose(&s, group, mask);
        let before = snapshot(&s);
        assert_eq!((before.channel, before.tile), (1, true));
        assert!(before.all[0].0.iter().any(|(id, p)| id.0 == a && p.iter().any(|&v| v != 0)));
        assert!(before.all[1].0.iter().any(|(id, p)| id.0 == a && p.iter().any(|&v| v != 0)));
        assert!(before.all[2].0.iter().any(|(id, p)| id.0 == a && p.iter().any(|&v| v != 0)));
        // The real temporary channel owner must see the picks too (they are not
        // serialized), and a no-snapshot result must restore the original channel.
        {
            let mut st = s.shared.lock();
            let none = st.with_colour(|color| {
                assert_eq!(color.scene.as_ref().unwrap().channel, 0);
                assert_eq!(color.doc.layer_panel_choices(), before.choices);
                None::<()>
            });
            assert!(none.is_none());
        }
        assert!(snapshot(&s) == before, "no-snapshot path changed owner, raw bytes, composite, or history");
        s.save(path.clone()).unwrap();
        assert!(snapshot(&s) == before, "explicit save changed owner, raw bytes, composite, or history");
        assert_eq!(s.cursor_radius(), None);
        persisted(&dir, 1, group, mask);

        // The real interactive switch still behaves as it did: chooses a Paint layer
        // instead of the former group, and resets the picks/solo.
        s.set_model_channel(2);
        {
            let st = s.shared.lock();
            assert_eq!(st.scene.as_ref().unwrap().channel, 2);
            assert_eq!(st.doc.layer(st.doc.current()).unwrap().kind, LayerKind::Paint);
            assert!(st.doc.picked().is_empty() && st.doc.solo.is_none());
        }
        choose(&s, mask, group);
        let before = snapshot(&s);
        assert!(s.save_if_idle(path.clone()).unwrap());
        assert!(snapshot(&s) == before, "idle save changed owner, raw bytes, composite, or history");
        assert_eq!(s.cursor_radius(), None);
        persisted(&dir, 2, mask, group);
        let on_disk = tree(&dir);

        // An actual session opened only to read (not an injected return value).
        // Its snapshot refuses before the model is saved, but still must restore
        // the material channel and live owner choices.
        let read_only = CanvasSession::open_to_read(path.clone()).unwrap();
        {
            let gpu = s.shared.lock().gpu.as_ref().unwrap().clone();
            let mut st = read_only.shared.lock();
            assert!(st.opened_to_read);
            assert_eq!(st.doc.current(), LayerId(mask));
            assert_eq!(st.doc.solo, Some(LayerId(group)));
            assert!(st.doc.picked().is_empty());
            st.window_size = (200, 200);
            st.gpu = Some(gpu);
            st.ensure_canvas();
        }
        frame(&read_only, 200);
        read_only.choose_channel_tile(1);
        choose(&read_only, group, mask);
        let before = snapshot(&read_only);
        let reason = crate::tr("the artwork was opened only to be read");
        let err = read_only.save(path.clone()).unwrap_err();
        assert!(matches!(err, crate::MobileError::File { reason: ref r } if r.contains(reason)));
        assert!(snapshot(&read_only) == before, "refused save changed live owner/bytes/history");
        let err = read_only.save_if_idle(path).unwrap_err();
        assert!(matches!(err, crate::MobileError::File { reason: ref r } if r.contains(reason)));
        assert!(snapshot(&read_only) == before, "refused idle save changed live owner/bytes/history");
        assert_eq!(read_only.cursor_radius(), None);
        assert!(tree(&dir) == on_disk, "refused snapshots changed the saved artwork files");
        eprintln!(
            "ACTUAL MODEL SAVE PANEL OWNERS NATIVE: group/mask, picked/solo, channels, raw pixels, history, no-snapshot/save/idle and open-to-read refusal"
        );
    }

    #[test]
    fn choosing_a_tile_is_an_undo_step_that_chooses_again_what_was_before() {
        let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
        if !shown(&s) {
            return;
        }
        frame(&s, 200);
        let chosen = |s: &CanvasSession| (s.model_channel(), s.channel_tile_chosen());
        assert_eq!(chosen(&s), (0, false));
        assert!(!s.info().can_undo);
        // the Roughness tile, a stroke on it, the Color tile, the layer's row again
        s.choose_channel_tile(1);
        assert_eq!(chosen(&s), (1, true));
        assert!(s.info().can_undo);
        dab(&s);
        let rough = painted(&s);
        assert!(rough > 20, "{rough}");
        s.choose_channel_tile(0);
        assert_eq!(chosen(&s), (0, true));
        s.leave_channel_tiles();
        assert_eq!(chosen(&s), (0, false));
        // undone one by one, each choice taken back to what was chosen before it
        assert_eq!(s.undo().as_deref(), Some(super::ROW_CHOSEN));
        assert_eq!(chosen(&s), (0, true));
        assert_eq!(s.undo().as_deref(), Some(super::TILE_CHOSEN));
        assert_eq!(chosen(&s), (1, true));
        assert_eq!(painted(&s), rough);
        s.undo();
        assert_eq!((chosen(&s), painted(&s)), ((1, true), 0));
        assert_eq!(s.undo().as_deref(), Some(super::TILE_CHOSEN));
        assert_eq!(chosen(&s), (0, false));
        assert!(!s.info().can_undo);
        // and redone the same way
        s.redo();
        assert_eq!((chosen(&s), painted(&s)), ((1, true), 0));
        s.redo();
        assert_eq!((chosen(&s), painted(&s)), ((1, true), rough));
        s.redo();
        assert_eq!(chosen(&s), (0, true));
        s.redo();
        assert_eq!(chosen(&s), (0, false));
        assert!(!s.info().can_redo);
        // a channel switched to for a moment (as a save does) leaves the steps in order
        s.choose_channel_tile(2);
        s.set_model_channel(0);
        s.set_model_channel(2);
        assert_eq!(s.undo().as_deref(), Some(super::TILE_CHOSEN));
        assert_eq!(chosen(&s), (0, false));
        s.redo();
        assert_eq!(chosen(&s), (2, true));
    }

    /// The old global FIFO forgot a still-reachable linked A step after 512 commits on B,
    /// despite B's canvases themselves having dropped almost all of those older steps.
    /// Exercise real scene projection, linked map commits and native undo/redo, not synthetic
    /// joint records or a fabricated history. The small B history limit makes pruning explicit.
    #[test]
    fn actual_linked_model_history_survives_other_part_churn_and_retires_only_dead_owners() {
        use menrva_engine::document::Document;
        use menrva_gpu::Canvas;
        const PAIR: &str = "v -2 -1 0\nv -0.15 -1 0\nv -0.15 1 0\nv -2 1 0\n\
                            v 0.15 -1 0\nv 2 -1 0\nv 2 1 0\nv 0.15 1 0\n\
                            vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n\
                            usemtl left\nf 1/1 2/2 3/3 4/4\nusemtl right\nf 5/1 6/2 7/3 8/4\n";
        let s = CanvasSession::open_model(PAIR.as_bytes().to_vec(), "pair.obj".into(), Vec::new(), "Pair".into(), 64)
            .unwrap();
        assert_eq!(s.model_info().unwrap().texture_sets, ["left", "right"]);
        if !shown(&s) {
            return eprintln!("SKIPPED MODEL LINKED HISTORY NATIVE");
        }
        s.shared.lock().window_size = (64, 64);
        frame(&s, 64);
        // The actual chosen brush stamps six screen pixels, small enough to stay
        // inside the ray-tested part; suppress unrelated pressure taper/dynamics.
        let slider = {
            let mut st = s.shared.lock();
            let (set, index) = st.brush_ref(st.tool);
            let b = &mut st.library[set].brushes[index];
            for (key, value) in [
                ("streamline", 0.0),
                ("stabilization", 0.0),
                ("pen_taper_start", 0.0),
                ("pen_taper_end", 0.0),
                ("flow", 1.0),
                ("jitter_size", 0.0),
            ] {
                b.set_setting(key, value);
            }
            b.pressure_size = 0.0;
            b.pressure_opacity = 0.0;
            b.slider_at(6.0).unwrap()
        };
        s.set_brush_size(slider);
        let hit = |part: usize| {
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            for y in 6..58 {
                for x in 6..58 {
                    let (x, y) = (x as f32, y as f32);
                    if [(0.0, 0.0), (-4.0, 0.0), (4.0, 0.0), (0.0, -4.0), (0.0, 4.0)].iter().all(|&(dx, dy)| {
                        scene.surface_at(x + dx, y + dy, st.window_size).is_some_and(|h| h.part == part)
                    }) {
                        return (x, y);
                    }
                }
            }
            panic!("no actual interior hit on part {part}");
        };
        fn view(c: &mut Canvas, doc: &mut Document, gpu: &Gpu) -> Vec<u8> {
            c.render_finished(gpu, doc);
            c.read_composite(gpu).unwrap()
        }
        fn pictures(s: &CanvasSession) -> [Vec<u8>; 3] {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let gpu = st.gpu.as_ref().unwrap().clone();
            let (part, channel) = st.scene.as_ref().map(|m| (m.current, m.channel)).unwrap();
            let mut result: [Vec<u8>; 3] = std::array::from_fn(|_| Vec::new());
            result[channel] = view(st.canvas.as_mut().unwrap(), &mut st.doc, &gpu);
            for (k, px) in result.iter_mut().enumerate().filter(|(k, _)| *k != channel) {
                let set = st.scene.as_mut().unwrap().slot(part, k).unwrap().as_mut().unwrap();
                *px = view(set.canvas.as_mut().unwrap(), &mut set.doc, &gpu);
            }
            assert_eq!(gpu.errors(), 0);
            result
        }
        let make_channels = || {
            s.set_model_channel(1);
            s.set_model_channel(2);
            s.set_model_channel(0);
        };
        let paint = |at: (f32, f32), i: usize| {
            let alternate = i.is_multiple_of(2);
            let (rgb, rough, metal) =
                if alternate { ((0.8, 0.15, 0.1), 0.2, 0.8) } else { ((0.12, 0.2, 0.85), 0.8, 0.2) };
            s.set_color(rgb.0, rgb.1, rgb.2);
            {
                let mut st = s.shared.lock();
                let (set, index) = st.brush_ref(st.tool);
                let brush = &mut st.library[set].brushes[index];
                brush.set_setting("roughness_amount", rough);
                brush.set_setting("metallic_amount", metal);
            }
            let t = i as f64 * 100.0;
            s.stroke_begin(PointerKind::Stylus, vec![sample(at.0 - 1.0, at.1, t)]);
            // A real lift carries/commits all three maps synchronously. No separate model
            // frame per stroke is needed for this history stress test.
            s.stroke_end(vec![sample(at.0 + 1.0, at.1, t + 30.0)]);
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            assert!(!scene.stroking && st.stroke.is_none());
            let latest = *scene.joint_steps.get(&scene.current).and_then(|joints| joints.last()).unwrap();
            assert!(latest.steps.iter().all(Option::is_some));
            for (k, step) in latest.steps.iter().enumerate() {
                let want = step.unwrap();
                let c = if k == 0 {
                    st.canvas.as_deref().unwrap()
                } else {
                    scene.channels[scene.current][k - 1].as_ref().unwrap().canvas.as_deref().unwrap()
                };
                assert!(want.kept_by(c));
                assert_eq!(c.undo_step(), Some(want.made));
            }
            latest
        };
        make_channels();
        let a_at = hit(0);
        let a0 = pictures(&s);
        let a_first = paint(a_at, 0);
        let a1 = pictures(&s);
        let a_second = paint(a_at, 1);
        let a2 = pictures(&s);
        assert!((0..3).all(|k| a0[k] != a1[k] && a1[k] != a2[k]));
        // Keep one link in undo and a second link only in redo while visiting B.
        assert_model_history_move(&s, true, true);
        assert!(pictures(&s) == a1, "all three maps undid the second A stroke");

        s.choose_texture_set(1);
        make_channels();
        let b_at = hit(1);
        {
            let mut st = s.shared.lock();
            st.canvas.as_mut().unwrap().keep_steps(3);
            let scene = st.scene.as_mut().unwrap();
            for set in scene.channels[1].iter_mut().flatten() {
                set.canvas.as_mut().unwrap().keep_steps(3);
            }
        }
        let mut previous = None;
        let mut b_prior = None;
        let mut b_last = None;
        // 513 genuine three-channel strokes, more than the former global 512
        // receipt cap. Only three links can remain in B's actual histories.
        for i in 0..513 {
            let link = paint(b_at, i + 2);
            if let Some(old) = previous {
                assert_ne!(old, link, "each B stroke made a new real linked step");
            }
            previous = Some(link);
            let st = s.shared.lock();
            let scene = st.scene.as_ref().unwrap();
            assert!(scene.joint_steps[&1].len() <= 3);
            assert!(scene.joint_steps[&0].contains(&a_first));
            assert!(scene.joint_steps[&0].contains(&a_second));
            drop(st);
            if i == 511 {
                b_prior = Some(pictures(&s));
            }
            if i == 512 {
                b_last = Some(pictures(&s));
            }
        }
        let (b_prior, b_last) = (b_prior.unwrap(), b_last.unwrap());
        assert!((0..3).all(|k| b_prior[k] != b_last[k]));
        assert_model_history_move(&s, true, true);
        assert!(pictures(&s) == b_prior, "B's own linked history remains intact");
        assert_model_history_move(&s, false, true);
        assert!(pictures(&s) == b_last);

        s.choose_texture_set(0);
        assert!(pictures(&s) == a1);
        assert_model_history_move(&s, false, true);
        assert!(pictures(&s) == a2, "A's retained redo still follows both material maps after B churn");
        assert_model_history_move(&s, true, true);
        assert!(pictures(&s) == a1);
        assert_model_history_move(&s, true, true);
        assert!(pictures(&s) == a0, "A's retained undo still follows both material maps");
        assert_model_history_move(&s, false, true);
        assert!(pictures(&s) == a1);
        // No additional step was inserted by retaining or following the links.
        assert_model_history_move(&s, false, true);
        assert!(pictures(&s) == a2);
        assert!(!s.info().can_redo);

        s.choose_texture_set(1);
        assert!(pictures(&s) == b_last);
        // Actual owner lifetime discriminator. One missing canvas is not enough
        // to retire a receipt: a material owner can still undo or redo its step.
        // When all three histories lose the steps, the part's records are removed.
        {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let c = st.canvas.as_mut().unwrap();
            let scene = st.scene.as_mut().unwrap();
            let last = *scene.joint_steps[&1].last().unwrap();
            let color = last.steps[0].unwrap();
            let rough = last.steps[1].unwrap();
            // Recombining an actual other canvas ID with this canvas's retained
            // step number is a collision, not a history owner.
            let collision = super::JointChannelStep { canvas: rough.canvas, made: color.made };
            assert!(c.keeps_step(color.made));
            assert!(!collision.matches(c, color.made));
            assert!(!collision.kept_by(c));
            assert!(color.kept_by(c));
            c.forget_undo();
            c.forget_redo();
            assert!(!color.kept_by(c));
            scene.prune_joint_steps(1, Some(c));
            assert!(scene.joint_steps[&1].contains(&last));
            for set in scene.channels[1].iter_mut().flatten() {
                let c = set.canvas.as_mut().unwrap();
                c.forget_undo();
                c.forget_redo();
            }
            scene.prune_joint_steps(1, Some(c));
            assert!(!scene.joint_steps.contains_key(&1));
            assert!(scene.joint_steps[&0].contains(&a_first));
            assert!(scene.joint_steps[&0].contains(&a_second));
            assert_eq!(st.gpu.as_ref().unwrap().errors(), 0);
        }
        eprintln!(
            "ACTUAL MODEL LINKED HISTORY NATIVE: two parts, 513 genuine B commits, A undo+redo, all three maps, exact owner retirement"
        );
    }

    #[test]
    fn model_painting_undoes_redoes_and_saves_whole() {
        for seed in [2u32, 30] {
            let s = CanvasSession::open_model(CUBE.into(), "cube.obj".into(), Vec::new(), "Cube".into(), 64).unwrap();
            if !shown(&s) {
                return;
            }
            frame(&s, 200);
            let mut state = seed;
            let mut next = |n: u32| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 8) % n.max(1)
            };
            // every channel's texture as composited, the channel painted on kept
            let all = |s: &CanvasSession| {
                let kept = s.model_channel();
                let out: Vec<Vec<u8>> = (0..3)
                    .map(|c| {
                        s.set_model_channel(c);
                        let mut guard = s.shared.lock();
                        let st = &mut *guard;
                        let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
                        canvas.render_finished(gpu, &mut st.doc);
                        assert_eq!(gpu.errors(), 0, "GPU validation errors");
                        canvas.read_composite(gpu).unwrap()
                    })
                    .collect();
                s.set_model_channel(kept);
                out
            };
            let can = |s: &CanvasSession, undo: bool| {
                let info = s.info();
                if undo { info.can_undo } else { info.can_redo }
            };
            // each channel keeps its own history (a stroke on the colour steps in all three):
            // every channel's undone (or redone) in turn until none has any left; how many
            let through = |s: &CanvasSession, undo: bool| {
                let mut count = 0;
                loop {
                    let before = count;
                    for c in 0..3 {
                        s.set_model_channel(c);
                        while can(s, undo) && count < 400 {
                            if undo {
                                s.undo();
                            } else {
                                s.redo();
                            }
                            count += 1;
                        }
                    }
                    if count == before {
                        break count;
                    }
                }
            };
            let start = all(&s);
            let mut done = Vec::new();
            let mut t = 0.0;
            for _ in 0..30 {
                let op = next(10);
                done.push(op);
                let (x, y) = (60.0 + next(80) as f32, 60.0 + next(80) as f32);
                let (dx, dy) = (next(60) as f32 - 30.0, next(60) as f32 - 30.0);
                t += 1000.0;
                match op {
                    0..=3 => {
                        s.set_tool(
                            [
                                crate::ToolKind::Paint,
                                crate::ToolKind::Paint,
                                crate::ToolKind::Erase,
                                crate::ToolKind::Smudge,
                            ][next(4) as usize],
                        );
                        s.set_brush_size(0.2 + next(60) as f32 / 100.0);
                        s.set_color(next(255) as f32 / 255.0, next(255) as f32 / 255.0, next(255) as f32 / 255.0);
                        s.stroke_begin(PointerKind::Stylus, vec![sample(x, y, t)]);
                        frame(&s, 200);
                        s.stroke_add(
                            (1..8)
                                .map(|k| {
                                    sample(x + dx * k as f32 / 7.0, y + dy * k as f32 / 7.0, t + f64::from(k) * 8.0)
                                })
                                .collect(),
                        );
                        s.stroke_end(vec![]);
                    }
                    4 => {
                        // a finger turns it
                        s.touch_down(1, PointerKind::Finger, vec![sample(x, y, t)]);
                        s.touch_move(1, vec![sample(x + dx, y + dy, t + 16.0)]);
                        s.touch_up(1, vec![sample(x + dx, y + dy, t + 32.0)]);
                    }
                    5 => match next(3) {
                        0 => s.set_model_channel(next(3)),
                        1 => s.choose_channel_tile(next(3)),
                        _ => s.leave_channel_tiles(),
                    },
                    // from whichever channel is painted on (the others follow its layers)
                    6 => _ = s.add_layer(),
                    7 => {
                        let layers = s.layers();
                        if let Some(l) = layers.get(next(layers.len() as u32) as usize) {
                            _ = s.select_layer(l.id);
                        }
                    }
                    8 => materials(&s, next(100) as f32 / 100.0, next(100) as f32 / 100.0),
                    _ => {
                        if next(2) == 0 {
                            _ = s.undo();
                        } else {
                            _ = s.redo();
                        }
                    }
                }
                frame(&s, 200);
            }
            through(&s, false);
            let end = all(&s);
            let steps = through(&s, true);
            assert!(all(&s) == start, "seed {seed}: undone {steps} steps of {done:?}");
            let again = through(&s, false);
            assert!(all(&s) == end, "seed {seed}: redone {again} steps of {done:?}");
            // saved and opened again
            let dir = std::env::temp_dir().join(format!("procraft-model-work-{}-{seed}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            s.save(dir.to_string_lossy().into_owned()).unwrap();
            let opened = CanvasSession::open(dir.to_string_lossy().into_owned()).unwrap();
            assert!(shown(&opened));
            let _ = std::fs::remove_dir_all(&dir);
            assert!(all(&opened) == end, "seed {seed}: reopened, after {done:?}");
        }
    }

    /// Models of every awkward shape (no texture coordinates, none of a triangle's area, a flat
    /// one, ones far too big or small, coordinates that are no numbers, texture coordinates far
    /// outside the texture, several materials with no file for them) opened and then turned,
    /// pinched, held, painted with the pen, a finger, the mouse and the eraser, on each channel and
    /// texture set, undone, redone and saved, a frame drawn after each: on this GPU, and as an old
    /// GPU's. Each either opens and takes all of it, or is refused as it opens; none fails.
    #[test]
    fn models_of_every_shape_take_turning_and_painting_without_failing() {
        const SQUARE: &str = "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n";
        let models: Vec<(&str, String)> = vec![
            ("cube", CUBE.to_owned()),
            ("no texture coordinates", "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nf 1 2 3 4\n".to_owned()),
            ("normals", format!("{SQUARE}vn 0 0 1\nf 1/1/1 2/2/1 3/3/1 4/4/1\n")),
            ("facing away", format!("{SQUARE}f 4/4 3/3 2/2 1/1\n")),
            ("one point", "v 0 0 0\nv 0 0 0\nv 0 0 0\nvt 0 0\nvt 0 0\nvt 0 0\nf 1/1 2/2 3/3\n".to_owned()),
            ("a line", "v 0 0 0\nv 1 0 0\nv 2 0 0\nvt 0 0\nvt 1 0\nvt 1 1\nf 1/1 2/2 3/3\n".to_owned()),
            (
                "huge",
                "v -1e30 -1e30 0\nv 1e30 -1e30 0\nv 1e30 1e30 0\nvt 0 0\nvt 1 0\nvt 1 1\nf 1/1 2/2 3/3\n".to_owned(),
            ),
            ("past f32", "v -1e39 -1 0\nv 1e39 -1 0\nv 1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nf 1/1 2/2 3/3\n".to_owned()),
            (
                "tiny",
                "v -1e-30 -1e-30 0\nv 1e-30 -1e-30 0\nv 1e-30 1e-30 0\nvt 0 0\nvt 1 0\nvt 1 1\nf 1/1 2/2 3/3\n"
                    .to_owned(),
            ),
            ("no numbers", format!("{SQUARE}v nan inf 0\nvt nan inf\nf 1/1 2/2 3/3 4/4\nf 5/5 1/1 2/2\n")),
            (
                "far texture coordinates",
                "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt -3 -2\nvt 5 -2\nvt 5 7\nvt -3 7\nf 1/1 2/2 3/3 4/4\n"
                    .to_owned(),
            ),
            (
                "huge texture coordinates",
                "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nvt -1e30 0\nvt 1e30 0\nvt 0 1e30\nf 1/1 2/2 3/3\n".to_owned(),
            ),
            (
                "two materials",
                format!("{SQUARE}v -1 -1 1\nv 1 -1 1\nv 1 1 1\nusemtl a\nf 1/1 2/2 3/3 4/4\nusemtl b\nf 5/1 6/2 7/3\n"),
            ),
            ("no faces", "v 0 0 0\nv 1 0 0\nv 0 1 0\n".to_owned()),
            ("nothing", String::new()),
        ];
        let (Ok(_), Ok(_)) = (Gpu::headless(), Gpu::headless_old()) else { return eprintln!("skipped: no GPU") };
        let mut failed = Vec::new();
        for old in [false, true] {
            for (name, text) in &models {
                for side in [64, 2048].into_iter().filter(|&side| side == 64 || *name == "cube") {
                    let gpu = if old { Gpu::headless_old() } else { Gpu::headless() }.unwrap();
                    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        work_a_model(text, gpu.clone(), side);
                    }));
                    let errors = gpu.errors();
                    let what = format!("{name} at {side}{}", if old { ", old GPU" } else { "" });
                    if let Err(panic) = run {
                        failed.push(format!("{what}: {}", menrva_gpu::panic_message(panic.as_ref())));
                    } else if errors > 0 {
                        failed.push(format!("{what}: {errors} GPU errors"));
                    }
                }
            }
        }
        assert!(failed.is_empty(), "{failed:#?}");
    }

    /// `text`, an OBJ, opened with `side` texture sets on `gpu` and put through what a hand does
    /// to a model (see `models_of_every_shape_take_turning_and_painting_without_failing`).
    fn work_a_model(text: &str, gpu: Gpu, side: u32) {
        let Ok(s) = CanvasSession::open_model(text.into(), "model.obj".into(), Vec::new(), "Model".into(), side) else {
            return;
        };
        {
            let mut st = s.shared.lock();
            st.window_size = (200, 200);
            st.gpu = Some(gpu);
            st.ensure_canvas();
        }
        let draw = |s: &CanvasSession| {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let format = wgpu::TextureFormat::Rgba8Unorm;
            let target = st.gpu.as_ref().unwrap().device.create_texture(&wgpu::TextureDescriptor {
                label: Some("test frame"),
                size: wgpu::Extent3d { width: 200, height: 200, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let view = target.create_view(&wgpu::TextureViewDescriptor::default());
            st.render_scene(&view, format, (200, 200), None);
        };
        let settings =
            crate::TouchSettings { hold: Some(crate::GestureAction::Eyedropper), ..crate::TouchSettings::default() };
        s.set_touch_settings(settings.clone());
        draw(&s);
        let mut t = 0.0;
        // a finger turns it, a long way
        s.touch_down(1, PointerKind::Finger, vec![sample(70.0, 100.0, t)]);
        for i in 1..12 {
            t += 16.0;
            s.touch_move(1, vec![sample(70.0 + i as f32 * 25.0, 100.0 + i as f32 * 9.0, t)]);
            draw(&s);
        }
        t += 16.0;
        s.touch_up(1, vec![sample(345.0, 199.0, t)]);
        s.turn_model(5000.0, -3000.0);
        draw(&s);
        // two fingers pinch it nearer, then far away, and move it
        for (from, to) in [(40.0, 5.0), (5.0, 400.0)] {
            t += 100.0;
            s.touch_down(2, PointerKind::Finger, vec![sample(100.0 - from, 100.0, t)]);
            t += 5.0;
            s.touch_down(3, PointerKind::Finger, vec![sample(100.0 + from, 100.0, t)]);
            for i in 1..=8 {
                t += 16.0;
                let gap = from + (to - from) * i as f32 / 8.0;
                s.touch_moves(vec![
                    crate::touch::TouchMove { id: 2, samples: vec![sample(100.0 - gap, 100.0 + i as f32, t)] },
                    crate::touch::TouchMove { id: 3, samples: vec![sample(100.0 + gap, 100.0 + i as f32, t)] },
                ]);
                draw(&s);
            }
            t += 16.0;
            s.touch_up(3, vec![sample(100.0 + to, 108.0, t)]);
            s.touch_up(2, vec![sample(100.0 - to, 108.0, t)]);
        }
        draw(&s);
        // a finger held still picks a colour off it
        t += 100.0;
        s.touch_down(4, PointerKind::Finger, vec![sample(100.0, 100.0, t)]);
        t += settings.hold_ms + 10.0;
        for c in s.touch_tick(t) {
            if let crate::TouchCommand::Pick { x, y } = c {
                let _ = s.pick(x, y, 11);
            }
        }
        t += 16.0;
        s.touch_up(4, vec![sample(100.0, 100.0, t)]);
        draw(&s);
        // painted across the middle by the pen (pausing long enough to snap a shape), a finger set
        // to paint the model, the mouse, and the pen's eraser end, on each channel
        let across = |s: &CanvasSession, id: u64, kind: PointerKind, t: &mut f64| {
            s.touch_down(id, kind, vec![sample(20.0, 100.0, *t)]);
            draw(s);
            for i in 1..20 {
                *t += 8.0;
                s.touch_move(id, vec![sample(20.0 + i as f32 * 8.0, 100.0 + (i % 5) as f32 * 4.0, *t)]);
                if i == 10 {
                    *t += 1000.0;
                    let _ = s.touch_tick(*t);
                }
                draw(s);
            }
            *t += 8.0;
            s.touch_up(id, vec![sample(180.0, 100.0, *t)]);
            draw(s);
        };
        // (a panel open over half of it, frosted)
        s.shared.lock().backdrops = vec![[0.0, 0.0, 100.0, 200.0, 0.0, 1.0]];
        for channel in 0..3 {
            s.set_model_channel(channel);
            across(&s, 5, PointerKind::Stylus, &mut t);
            across(&s, 6, PointerKind::Mouse, &mut t);
            s.set_touch_settings(crate::TouchSettings { model_finger_paint: true, ..settings.clone() });
            across(&s, 7, PointerKind::Finger, &mut t);
            s.set_touch_settings(settings.clone());
            across(&s, 8, PointerKind::StylusEraser, &mut t);
            s.set_tool(crate::ToolKind::Smudge);
            across(&s, 9, PointerKind::Stylus, &mut t);
            s.set_tool(crate::ToolKind::Paint);
        }
        s.set_model_channel(0);
        // on each texture set
        let sets = s.model_info().map_or(0, |info| info.texture_sets.len());
        for set in 0..sets {
            s.choose_texture_set(set as u32);
            draw(&s);
            across(&s, 10, PointerKind::Stylus, &mut t);
        }
        for _ in 0..4 {
            let _ = s.undo();
            draw(&s);
        }
        for _ in 0..2 {
            let _ = s.redo();
            draw(&s);
        }
        // saved (as the autosave does) and opened again
        let dir = std::env::temp_dir().join(format!("procraft-awkward-model-{}-{side}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let gpu = s.shared.lock().gpu.clone();
        if s.save(dir.to_string_lossy().into_owned()).is_ok()
            && let (Ok(opened), Some(gpu)) = (CanvasSession::open(dir.to_string_lossy().into_owned()), gpu)
        {
            // and turned and painted there too
            {
                let mut st = opened.shared.lock();
                st.window_size = (200, 200);
                st.gpu = Some(gpu);
                st.ensure_canvas();
            }
            opened.set_touch_settings(settings.clone());
            draw(&opened);
            t += 100.0;
            opened.touch_down(1, PointerKind::Finger, vec![sample(70.0, 100.0, t)]);
            t += 16.0;
            opened.touch_move(1, vec![sample(150.0, 130.0, t)]);
            draw(&opened);
            t += 16.0;
            opened.touch_up(1, vec![sample(150.0, 130.0, t)]);
            across(&opened, 11, PointerKind::Stylus, &mut t);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What a model holds on the GPU as it is turned and painted (two texture sets at the default
    /// size, in a window of a tablet's size): turning it a hundred frames takes nothing more after
    /// the first few (a frame left anything behind, a tablet would soon run out as a finger turns
    /// it); the first stroke makes the screen's canvas and the roughness and metalness it paints,
    /// and later strokes keep only their undo steps. How much each takes is printed.
    #[test]
    fn turning_a_model_holds_no_more_gpu_memory_and_painting_it_little() {
        let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let held = || {
            gpu.flush();
            gpu.device.generate_allocator_report().map_or(0, |r| r.total_allocated_bytes)
        };
        if held() == 0 {
            return eprintln!("skipped: the device can't say what it holds");
        }
        const TWO_PARTS: &str = "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nv -1 -1 1\nv 1 -1 1\nv 1 1 1\n\
                                 vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n\
                                 usemtl a\nf 1/1 2/2 3/3 4/4\nusemtl b\nf 5/1 6/2 7/3\n";
        let s = CanvasSession::open_model(TWO_PARTS.into(), "two.obj".into(), Vec::new(), "Two".into(), 0).unwrap();
        let window = (1600u32, 1000u32);
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test window"),
            size: wgpu::Extent3d { width: window.0, height: window.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        {
            let mut st = s.shared.lock();
            st.window_size = window;
            st.gpu = Some(gpu.clone());
            st.ensure_canvas();
        }
        let draw = || s.shared.lock().render_scene(&view, format, window, None);
        let mut t = 0.0;
        let turn = |frames: usize, t: &mut f64| {
            *t += 100.0;
            s.touch_down(1, PointerKind::Finger, vec![sample(600.0, 500.0, *t)]);
            for i in 0..frames {
                *t += 16.0;
                s.touch_move(1, vec![sample(600.0 + (i % 40) as f32 * 10.0, 500.0 + (i % 7) as f32 * 3.0, *t)]);
                draw();
            }
            s.touch_up(1, vec![sample(600.0, 500.0, *t + 16.0)]);
        };
        let stroke = |t: &mut f64| {
            *t += 100.0;
            s.touch_down(2, PointerKind::Stylus, vec![sample(500.0, 500.0, *t)]);
            for i in 1..30 {
                *t += 8.0;
                s.touch_move(2, vec![sample(500.0 + i as f32 * 8.0, 500.0, *t)]);
                if i % 5 == 0 {
                    draw();
                }
            }
            s.touch_up(2, vec![sample(740.0, 500.0, *t + 8.0)]);
            draw();
        };
        let mb = |b: u64| b as f64 / 1e6;
        let more = |after: u64, before: u64| (after as f64 - before as f64) / 1e6;
        draw();
        let opened = held();
        turn(10, &mut t);
        let settled = held();
        turn(100, &mut t);
        let turned = held();
        stroke(&mut t);
        let first_stroke = held();
        turn(100, &mut t);
        let turned_after = held();
        for _ in 0..5 {
            stroke(&mut t);
        }
        let five_more = held();
        eprintln!(
            "model on the GPU: opened {:.1} MB, turned {:+.1}, then 100 frames {:+.1}; first stroke {:+.1}, 100 frames {:+.1}, five strokes {:+.1}",
            mb(opened),
            more(settled, opened),
            more(turned, settled),
            more(first_stroke, turned),
            more(turned_after, first_stroke),
            more(five_more, turned_after),
        );
        // (but the few KB the log's own timings are read back into, made as frames overlap)
        let log = menrva_gpu::PASS_TIMES_BYTES;
        assert!(log < 1 << 20, "the log's timings take {:.1} MB", mb(log));
        assert!(turned <= settled + log, "turning held {:.1} MB more", more(turned, settled));
        assert!(
            turned_after <= first_stroke + log,
            "turning after a stroke held {:.1} MB more",
            more(turned_after, first_stroke)
        );
        assert_eq!(gpu.errors(), 0);
    }
}
