//! 3D painting's view of a model: its triangles drawn textured (each part's albedo over its base
//! colour) and lit, seen by a camera orbiting it, into a target with a depth buffer of its own.

use std::sync::{Arc, OnceLock};

use menrva_engine::geom::{IRect, apart};
use menrva_engine::mesh::Mesh;

use crate::canvas::{draw_within, read_rendered_texture, scissor};
use crate::lighting::{CUBE_LEVELS, Lighting};
use crate::{Gpu, GpuError, SelectionLook, SurroundGrid};
use menrva_engine::environment::Equirect;

const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const ALBEDO: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// A projected stroke's pixels, as a canvas keeps a stroke (on a GPU that can't draw into half
/// floats, 8 bits a channel: it is kept by a blend by max, never built up).
const STROKE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// What a layer is drawn into as the camera sees it: as a layer is held.
const SEEN: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// What coverage carried onto a texture is read back from.
const COVERAGE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Each screen pixel's distance to the nearest surface (on a GPU that can't draw into floats, or
/// reads what it draws into them back as nothing, a float's bytes in 8 bits a channel: see
/// `project.wgsl` and [`distance_format`]).
const DISTANCE: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
/// How far the distances start: none nearer than this.
const FAR: f32 = 1e30;
/// Where a part's triangles lie in its texture.
const ISLANDS: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
/// A stroke's grain in a part's texture's space: one grey per texel.
const GRAIN: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
/// How far past its islands a projected stroke is grown (texels; as the shader's `DILATE`).
const DILATE: i32 = 2;
/// The samples a pixel of the model as it shows takes, its edges the average of theirs (see
/// [`live_samples`]).
const SAMPLES: u32 = 4;
/// How many texels in a row, at most, a pixel of a slanting surface takes the average of.
const ANISOTROPY: u16 = 8;
/// A stroke is carried on again where it reaches in squares of a texture, this many to its side.
const CARRY_TILES: u32 = 64;
/// The most parts of a texture a stroke is carried on again in at once, and the most triangles
/// drawn for them all: past it, once in the rectangle about them.
const CARRY_PARTS: usize = 16;
const CARRY_TRIANGLES: usize = 400_000;
/// How far round what changed on the screen its surfaces are looked for (pixels): what is carried
/// is read between pixels.
const CARRY_ROUND: f32 = 2.0;
/// A stroke's footprint is told in tiles: this many across a texture at most, each a multiple
/// of 8 texels (as the shader's groups are) and 8 at least.
const FOOTPRINT_TILES: u32 = 32;
/// A brush's tiling is in canvas pixels; on a model each pixel counts as this many framing units
/// (the model's largest side counted as 4).
const TILE_UNITS_PER_PIXEL: f32 = 0.00225;

/// What a stroke on a model's colour lays down in its roughness or metalness: the brush's
/// `amount` (0..1), through its `source` if it has one (grey, white taking the amount, made with
/// [`material_source`]), one tile of it every `tile` canvas pixels, seen from the model's three
/// axes: fixed to the model, or (`follows_camera`) to the camera, as a stroke's grain is.
pub struct MaterialLook<'a> {
    pub amount: f32,
    pub source: Option<&'a wgpu::TextureView>,
    pub tile: f32,
    pub follows_camera: bool,
}

/// A stroke's grain on a model: its image (grey, made with [`material_source`]), one tile of it
/// every `tile` canvas pixels, read along the model's three axes, fixed to the model or (as
/// brushes have it unless set otherwise) to the camera.
pub struct GrainLook<'a> {
    pub source: &'a wgpu::TextureView,
    pub tile: f32,
    pub follows_camera: bool,
}

/// A brush's material source (`side` square grey pixels) as [`MaterialLook`] takes it; none if
/// the pixels aren't that size.
pub fn material_source(gpu: &Gpu, side: u32, pixels: &[u8]) -> Option<wgpu::TextureView> {
    (side > 0 && pixels.len() == (side as usize) * (side as usize)).then(|| grey_view(gpu, side, pixels))
}

/// Admit the exact bounded brush material image once, at a changed
/// source owner's stroke start. The CPU-mapped upload, actual R8 texture
/// copy, exact readback and mandatory marker belong to one submission.
/// No later successful unrelated queue command can certify these bytes.
/// The ordinary cached draw path does not call this or read pixels.
pub fn material_source_proved(gpu: &Gpu, side: u32, pixels: &[u8]) -> Result<wgpu::TextureView, crate::GpuError> {
    let count = u64::from(side) * u64::from(side);
    if side == 0
        || side > menrva_engine::textures::TEXTURE_SIZE as u32
        || side > gpu.max_texture_size()
        || usize::try_from(count).ok() != Some(pixels.len())
    {
        return Err(crate::GpuError::Readback("invalid linked material source extent".into())); // i18n: literal
    }
    let row = side.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let bytes = u64::from(row) * u64::from(side);
    if gpu.marked_size(bytes) == bytes || bytes > gpu.device.limits().max_buffer_size {
        return Err(crate::GpuError::Readback("no room for linked material source proof".into())); // i18n: literal
    }
    gpu.checked(|| -> Result<_, crate::GpuError> {
        let size = wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 };
        let texture = gpu.texture(&wgpu::TextureDescriptor {
            label: Some("proved material source"), // i18n: literal
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let upload = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("material source upload"), // i18n: literal
            size: bytes,
            usage: wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: true,
        });
        {
            let mut mapped =
                upload.slice(..).get_mapped_range_mut().map_err(|e| crate::GpuError::Readback(e.to_string()))?;
            for (y, src) in pixels.chunks_exact(side as usize).enumerate() {
                let at = y * row as usize;
                mapped.slice(at..at + side as usize).copy_from_slice(src);
            }
        }
        upload.unmap();
        let read = gpu.readback_buffer(bytes);
        let mut encoder =
            gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("exact material source") }); // i18n: literal
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(side) };
        gpu.copy_buffer_to_texture(
            &mut encoder,
            wgpu::TexelCopyBufferInfo { buffer: &upload, layout },
            texture.as_image_copy(),
            size,
        );
        gpu.copy_texture_to_buffer(
            &mut encoder,
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &read, layout },
            size,
        );
        let mark = gpu
            .mark(&mut encoder, &read, bytes)
            .ok_or_else(|| crate::GpuError::Readback("no room for linked material source proof".into()))?; // i18n: literal
        gpu.queue.submit([encoder.finish()]);
        let actual =
            crate::canvas::Readback::started(gpu, read, bytes, side as usize, row as usize, Some(mark)).pixels()?;
        if actual.as_slice() != pixels {
            return Err(crate::GpuError::Readback("linked material source pixels did not match".into())); // i18n: literal
        }
        Ok(texture.create_view(&Default::default()))
    })?
}

/// `side` square grey `pixels` as a texture.
fn grey_view(gpu: &Gpu, side: u32, pixels: &[u8]) -> wgpu::TextureView {
    let texture = gpu.texture_with_data(
        &wgpu::TextureDescriptor {
            label: Some("material source"),
            size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        pixels,
    );
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// A model is framed as if its largest side were this long, seen from this far off, with this
/// field of view (radians) across the screen's shorter side.
const FRAMED_SIDE: f32 = 4.0;
const FRAMED_DISTANCE: f32 = 8.0;
const FIELD_OF_VIEW: f32 = 0.8727;
/// The most lights a model is lit by.
pub const MOST_LIGHTS: usize = 4;
/// The Lighting Studio's camera as it first opens: tilted this far down (radians) and this far
/// back (in the framing's units, the model's largest side counted as 4).
const STUDIO_PITCH: f32 = 0.716;
const STUDIO_DISTANCE: f32 = 22.0;
/// The studio's floor under the model: its radius and a grid cell's side, and each light's cube
/// (framing units).
const FLOOR_RADIUS: f32 = 9.5;
const FLOOR_CELL: f32 = 1.0;
const CUBE_SIDE: f32 = 0.8;

/// A light shining on the model: its place (in the framing's units from the model's middle, along
/// the studio's axes: see [`MeshView::light_turn`]), its colour (linear RGB) and its intensity (0 to 1; its radiance is the
/// intensity^4 x 50 of its colour).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub place: [f32; 3],
    pub color: [f32; 3],
    pub intensity: f32,
}

impl Light {
    /// The lights a model starts with: white, one high on the left in front, one high on the right.
    pub const DEFAULTS: [Light; 2] = [
        Light { place: [-2.0, 5.0, 2.0], color: [1.0; 3], intensity: 0.36 },
        Light { place: [3.0, 4.0, 0.0], color: [1.0; 3], intensity: 0.30 },
    ];
}
/// The light of a model before it is given an environment: the same soft grey all round.
const NEUTRAL_LIGHT: f32 = 0.6;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct VertexGpu {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ViewUniform {
    view_proj: [[f32; 4]; 4],
    view: [[f32; 4]; 4],
    /// Each light's place in the camera's space, and its radiance; how many there are.
    lights: [[f32; 4]; MOST_LIGHTS],
    radiances: [[f32; 4]; MOST_LIGHTS],
    sh: [[f32; 4]; 9],
    params: [f32; 4],
    projection: [f32; 4],
    convert: [[f32; 4]; 3],
    counts: [f32; 4],
    /// The environment's axes from the camera's (rows).
    turn: [[f32; 4]; 3],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct StudioUniform {
    view_proj: [[f32; 4]; 4],
    floor: [f32; 4],
    cubes: [[f32; 4]; MOST_LIGHTS],
    colors: [[f32; 4]; MOST_LIGHTS],
    target: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ProjectUniform {
    view_proj: [[f32; 4]; 4],
    screen: [f32; 4],
    eye: [f32; 4],
    picture: [[f32; 4]; 2],
}

/// What is carried onto a part.
#[derive(Clone, Copy)]
enum Carried<'a> {
    /// A stroke as drawn on the screen.
    Stroke,
    /// Screen coverage, read back as bytes.
    Coverage,
    /// A picture: its pixels from the window's, x then y (a·x + b·y + c).
    Picture([[f32; 3]; 2]),
    /// The layer as seen on the screen, changed there: this was how it looked.
    Laid(&'a wgpu::TextureView),
}

/// A stroke on the screen to carry onto a model (see [`MeshView::carry_stroke`]).
#[derive(Clone, Copy, Debug)]
pub struct StrokeCarry<'a> {
    /// The part it goes on.
    pub part: usize,
    /// The stroke as drawn so far, premultiplied, on a screen of `size`; or with `was`, the
    /// part's layer as the camera sees it, changed since it was `was` ([`MeshView::draw_seen`]).
    pub stroke: &'a wgpu::TextureView,
    pub was: Option<&'a wgpu::TextureView>,
    pub size: (u32, u32),
    /// Where all of it lies on the screen.
    pub bounds: IRect,
    /// Where it has changed since it was last carried; none for a stroke's first time.
    pub fresh: Option<IRect>,
}

/// What an admitted incremental stroke encoded. An unchanged empty
/// fresh region can legitimately encode nothing, whereas a failed
/// projection returns no receipt.
pub struct ProjectedCarry {
    pub parts: Vec<IRect>,
    pub drew: bool,
}

/// A checked projection's same ordered changed rectangles, owned once
/// by a pending producer and, where they equal the cumulative footprint,
/// by the exact retained landing. The existing Vec API remains available.
pub struct SharedProjectedCarry {
    pub parts: Arc<Vec<IRect>>,
    pub drew: bool,
}

fn share_regions(parts: Vec<IRect>) -> Arc<Vec<IRect>> {
    static EMPTY: OnceLock<Arc<Vec<IRect>>> = OnceLock::new();
    if parts.is_empty() { EMPTY.get_or_init(|| Arc::new(Vec::new())).clone() } else { Arc::new(parts) }
}

/// Where a stroke is carried on, not to all of the texture: `parts` of it (none meeting another),
/// the rest left as it is, or cleared if it is carried `afresh`.
#[derive(Clone, Copy)]
struct Only<'a> {
    parts: &'a [IRect],
    afresh: bool,
}

/// The existing ordered draw regions, or their one inline union at the
/// former triangle-work limit. Never copy a region list on the native
/// production path.
enum DrawnParts<'a> {
    Borrowed(&'a [IRect]),
    Union([IRect; 1]),
    #[cfg(test)]
    Former(Vec<IRect>),
}
impl<'a> DrawnParts<'a> {
    fn choose(parts: &'a [IRect], painted: &[std::ops::Range<u32>], _former: bool) -> Self {
        let triangles: usize = painted.iter().map(|r| r.len() / 3).sum();
        let collapse = parts.len() > 1 && triangles.saturating_mul(parts.len()) > CARRY_TRIANGLES;
        let union = || parts.iter().fold(IRect::EMPTY, |all, part| all.union(*part));
        #[cfg(test)]
        if _former {
            return Self::Former(if collapse { vec![union()] } else { parts.to_vec() });
        }
        if collapse { Self::Union([union()]) } else { Self::Borrowed(parts) }
    }
}
impl std::ops::Deref for DrawnParts<'_> {
    type Target = [IRect];

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Borrowed(parts) => parts,
            Self::Union(parts) => parts,
            #[cfg(test)]
            Self::Former(parts) => parts,
        }
    }
}

/// The former dilation margin for one ordered region, clipped to the
/// same admitted texture. Round twice rather than retaining a vector:
/// all scratch clears must precede every indexed draw.
fn expanded_draw_part(r: &IRect, full: IRect) -> IRect {
    IRect::new(r.x0 - DILATE, r.y0 - DILATE, r.x1 + DILATE, r.y1 + DILATE).intersect(full)
}

/// What a camera makes of a model's points: clip space from the model's.
type Seen = [[f32; 4]; 4];
/// Vertices as a camera sees them, and runs of indices, with that camera.
type SeenVertices = (Seen, Vec<[f32; 4]>);
type SeenRuns = (Seen, Vec<std::ops::Range<u32>>);

/// What decides where a stroke on the screen lands: carried on again where only the stroke has
/// changed, all of this is as it was.
#[derive(Clone, PartialEq)]
struct Landing {
    view_proj: Seen,
    size: (u32, u32),
    part: usize,
    painted: Vec<std::ops::Range<u32>>,
    shown: Vec<std::ops::Range<u32>>,
    through: bool,
    within: Option<wgpu::TextureView>,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MaterialUniform {
    /// Grain space from the model's (columns): framing units about its middle, or about the
    /// camera.
    space: [[f32; 4]; 4],
    /// The amount, a source tile's side (grain space units), 1 with a source,
    /// and 1 to keep the scalar for selected material's destination coverage.
    look: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PartUniform {
    base: [f32; 4],
    /// Roughness and metalness, and whether it has a normal map and an occlusion map (1 or 0).
    material: [f32; 4],
}

/// The maps a model's file brings for a part and that are shown as they are (not painted).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceMap {
    /// Tangent-space normals (RGB, 0.5 the middle; green up the texture's v).
    Normal,
    /// Ambient occlusion: how much of the environment's light reaches each point (grey).
    Occlusion,
}

/// Where the camera is: turned by `rotation` about `target`, `distance` from it, seeing `fov`
/// (radians) across the screen's shorter side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    pub target: [f32; 3],
    /// A unit quaternion (i, j, k, real); unturned, the camera sits on +z looking along -z, up +y.
    pub rotation: [f32; 4],
    pub distance: f32,
    pub fov: f32,
}

impl Orbit {
    /// Facing the model's front (from +z) square on, its middle in the middle, as far back as a
    /// model scaled to a largest side of 4 is seen from 8 off.
    pub fn framing(mesh: &Mesh) -> Orbit {
        let bounds = mesh.bounds();
        Self::framing_from_bounds(bounds, Self::unit_from_bounds(bounds))
    }

    /// Framing from the same whole-mesh bounds used to derive `unit`.
    fn framing_from_bounds(bounds: Option<([f32; 3], [f32; 3])>, unit: f32) -> Orbit {
        let (lo, hi) = bounds.unwrap_or(([-1.0; 3], [1.0; 3]));
        let target = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        Orbit { target, rotation: UNTURNED, distance: FRAMED_DISTANCE * unit, fov: FIELD_OF_VIEW }
    }

    /// The camera turned `yaw` about the upright axis, then tilted `pitch` up (radians).
    pub fn rotation_of(yaw: f32, pitch: f32) -> [f32; 4] {
        quaternion_mul(axis_angle([0.0, 1.0, 0.0], yaw), axis_angle([1.0, 0.0, 0.0], -pitch))
    }

    /// Turns the model under a drag of (`dx`, `dy`) (right and down; any length) by `angle`
    /// radians, like a trackball: about the axis across the drag, the camera the other way.
    pub fn turn(&mut self, dx: f32, dy: f32, angle: f32) {
        let length = (dx * dx + dy * dy).sqrt();
        if !(length > 0.0 && length.is_finite() && angle.is_finite()) {
            return;
        }
        let axis = [dy / length, dx / length, 0.0];
        self.rotation = normalized_quaternion(quaternion_mul(self.rotation, axis_angle(axis, -angle)));
    }

    /// The camera carried `angle` radians round the world's upright axis through the target (the
    /// model seen spinning the other way), as a turntable does.
    pub fn spun(&self, angle: f32) -> Orbit {
        let turn = axis_angle([0.0, 1.0, 0.0], angle);
        Orbit { rotation: normalized_quaternion(quaternion_mul(turn, self.rotation)), ..*self }
    }

    /// The camera's right and up, in the world.
    pub fn right(&self) -> [f32; 3] {
        rotate_by(self.rotation, [1.0, 0.0, 0.0])
    }

    pub fn up(&self) -> [f32; 3] {
        rotate_by(self.rotation, [0.0, 1.0, 0.0])
    }

    /// The model's length that counts as one in framing: its largest side over 4.
    pub fn unit(mesh: &Mesh) -> f32 {
        Self::unit_from_bounds(mesh.bounds())
    }

    fn unit_from_bounds(bounds: Option<([f32; 3], [f32; 3])>) -> f32 {
        let (lo, hi) = bounds.unwrap_or(([-1.0; 3], [1.0; 3]));
        let largest = hi.iter().zip(lo).map(|(h, l)| h - l).fold(0.0f32, f32::max);
        (largest / FRAMED_SIDE).max(1e-6)
    }

    /// The field of view top to bottom on a view `aspect` wide to its height.
    pub fn fov_y(&self, aspect: f32) -> f32 {
        if aspect >= 1.0 { self.fov } else { 2.0 * ((self.fov / 2.0).tan() / aspect.max(1e-3)).atan() }
    }

    /// The line of sight through window point (`x`, `y`) of a `width` × `height` view: from the
    /// camera, along a unit direction.
    pub fn sight(&self, x: f32, y: f32, width: u32, height: u32) -> ([f32; 3], [f32; 3]) {
        let (w, h) = (width.max(1) as f32, height.max(1) as f32);
        let aspect = w / h;
        let reach = (self.fov_y(aspect) / 2.0).tan();
        let (across, up) = ((x / w * 2.0 - 1.0) * reach * aspect, (1.0 - y / h * 2.0) * reach);
        let along = rotate_by(self.rotation, [across, up, -1.0]);
        (self.eye(), normalize(along))
    }

    /// The camera's place.
    pub fn eye(&self) -> [f32; 3] {
        let back = rotate_by(self.rotation, [0.0, 0.0, self.distance]);
        let t = self.target;
        [t[0] + back[0], t[1] + back[1], t[2] + back[2]]
    }

    /// Clip space from world space, for a view `aspect` wide to its height.
    pub fn view_proj(&self, aspect: f32) -> [[f32; 4]; 4] {
        mul(self.projection(aspect), look_at(self.eye(), self.target, self.up()))
    }

    fn projection(&self, aspect: f32) -> [[f32; 4]; 4] {
        let near = (self.distance * 0.01).max(1e-4);
        let far = self.distance * 10.0 + 1.0;
        let aspect = aspect.max(1e-3);
        perspective(self.fov_y(aspect), aspect, near, far)
    }
}

/// One draw's effective camera (the Studio's own orbit when present).
/// Lighting, the model, selection and Studio overlays share exactly the
/// same view and clip transforms. Nothing is retained across draws.
struct DrawCamera {
    view: [[f32; 4]; 4],
    view_proj: [[f32; 4]; 4],
    backdrop_projection: [f32; 4],
}

impl DrawCamera {
    fn new(orbit: Orbit, aspect: f32) -> Self {
        let view = look_at(orbit.eye(), orbit.target, orbit.up());
        let clip = orbit.projection(aspect);
        // The former backdrop's fov_y(raw aspect) has the very same
        // vertical factor: fov_y clamps its narrow aspect itself. Its
        // horizontal factor still uses the raw positive viewport aspect,
        // not the clip matrix's minimum aspect, even for a very narrow view.
        let f = clip[1][1];
        Self { view, view_proj: mul(clip, view), backdrop_projection: [f / aspect, f, 0.0, 0.0] }
    }

    #[cfg(test)]
    fn former(orbit: Orbit, aspect: f32) -> Self {
        // Actual former model draw calculations; an overlay separately
        // requests orbit.view_proj in the paired native test.
        let view = look_at(orbit.eye(), orbit.target, orbit.up());
        let f = 1.0 / (orbit.fov_y(aspect) / 2.0).tan();
        Self { view, view_proj: orbit.view_proj(aspect), backdrop_projection: [f / aspect, f, 0.0, 0.0] }
    }
}

struct PartGpu {
    first: u32,
    count: u32,
    /// Its own albedo texture, while it shows one given as pixels ([`MeshView::set_albedo`]).
    texture: Option<wgpu::Texture>,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    /// What it shows: its albedo, its roughness and metalness painted over the material's, and
    /// its normal and occlusion maps.
    views: [wgpu::TextureView; 5],
    /// The normal and occlusion maps, once given.
    maps: [Option<wgpu::Texture>; 2],
    /// The albedo with its smaller levels, once given, so a far or slanting surface shows it
    /// filtered rather than speckled.
    mips: Option<Levels>,
}

/// One immutable accumulated bitset at one exact landing. Cumulative
/// rectangles are only materialized when consumed, or are the very
/// same already-produced changed rectangles at a fresh/full landing.
struct CarriedLanding {
    landing: Landing,
    squares: Vec<u32>,
    regions: OnceLock<Arc<Vec<IRect>>>,
}

/// One immutable destination subresource in an albedo chain, and at most
/// one binding of the exact source view that copies/filters into it.
struct MipLevel {
    target: wgpu::TextureView,
    from: Option<(wgpu::TextureView, wgpu::BindGroup)>,
}

/// An albedo's copy with its smaller levels: each level's view, all of them, and the albedo they
/// were last made from.
struct Levels {
    each: Vec<MipLevel>,
    all: wgpu::TextureView,
    of: Option<wgpu::TextureView>,
    // Only native tests need direct subresource readback of the real chain.
    #[cfg(test)]
    texture: wgpu::Texture,
}

/// Exact destination texels whose area support intersects a source dirty rectangle.
/// Clip in source coordinates first: an invalid/off-edge rect cannot acquire pixels.
fn mip_dirty(rect: IRect, src: u32, dst: u32) -> IRect {
    if src == 0 || dst == 0 {
        return IRect::EMPTY;
    }
    let r = rect.intersect(IRect::from_size(src, src));
    if r.is_empty() {
        return IRect::EMPTY;
    }
    let s = i64::from(src);
    let d = i64::from(dst);
    let lo = |x: i32| (i64::from(x) * d / s) as i32;
    let hi = |x: i32| ((i64::from(x) * d + s - 1) / s) as i32;
    IRect::new(lo(r.x0), lo(r.y0), hi(r.x1), hi(r.y1)).intersect(IRect::from_size(dst, dst))
}

/// What the model is drawn with beside its target, for a size of it: the depth, and the samples
/// that are averaged into the target (none where a pixel is one sample).
struct Attachments {
    size: (u32, u32),
    depth: wgpu::TextureView,
    samples: Option<wgpu::TextureView>,
}

/// How many samples a pixel of the model takes drawn into `format` on `gpu`: [`SAMPLES`] where it
/// draws and averages that many in the format, with depth; else one. A weak GPU's one too, unless
/// the samples never leave its tiles' own memory: written out and read back, they are four times
/// a frame's bytes.
fn live_samples(gpu: &Gpu, format: wgpu::TextureFormat) -> u32 {
    let flags = |format| gpu.adapter.get_texture_format_features(format).flags;
    samples_of(flags(format), flags(DEPTH), gpu.is_weak(), stays_in_tiles(gpu))
}

fn samples_of(
    colour: wgpu::TextureFormatFeatureFlags,
    depth: wgpu::TextureFormatFeatureFlags,
    weak: bool,
    in_tiles: bool,
) -> u32 {
    use wgpu::TextureFormatFeatureFlags as Flags;
    let drawn = colour.contains(Flags::MULTISAMPLE_X4 | Flags::MULTISAMPLE_RESOLVE);
    if drawn && depth.contains(Flags::MULTISAMPLE_X4) && (in_tiles || !weak) { SAMPLES } else { 1 }
}

/// Whether what a pass alone uses takes no memory on `gpu` (a tablet's, which draws in tiles).
fn stays_in_tiles(gpu: &Gpu) -> bool {
    gpu.adapter.get_info().transient_saves_memory == Some(true)
}

fn multisample(samples: u32) -> wgpu::MultisampleState {
    wgpu::MultisampleState { count: samples, ..Default::default() }
}

impl Attachments {
    fn new(gpu: &Gpu, size: (u32, u32), format: wgpu::TextureFormat, samples: u32) -> Attachments {
        let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        if stays_in_tiles(gpu) {
            usage |= wgpu::TextureUsages::TRANSIENT_ATTACHMENT;
        }
        let make = |label, format| {
            gpu.texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default())
        };
        Attachments {
            size,
            depth: make("mesh depth", DEPTH),
            samples: (samples > 1).then(|| make("mesh samples", format)),
        }
    }
}

/// Exact flat index runs and their per-part spans for one immutable MeshView
/// topology. The full visibility slice is the only changing input: even a
/// submesh picture's temporary isolation and restoration are recognized by
/// their actual flags, not by a caller remembering to invalidate a cache.
#[derive(Default)]
struct DrawRanges {
    spans: Vec<std::ops::Range<usize>>,
    runs: Vec<std::ops::Range<u32>>,
    visibility: Option<Vec<bool>>,
    #[cfg(test)]
    source_visits: usize,
}

impl DrawRanges {
    /// Reuse the runs only for the very same flags and length on this view.
    /// The part and submesh runs are installed at MeshView construction and
    /// never changed; a different model has a different DrawRanges owner.
    fn ensure(
        &mut self,
        parts: impl Iterator<Item = (u32, u32)>,
        submeshes: &[(usize, u32, u32)],
        hidden: &[bool],
    ) -> bool {
        if self.visibility.as_deref() == Some(hidden) {
            #[cfg(test)]
            {
                self.source_visits = 0;
            }
            return false;
        }
        self.refill(parts, submeshes, hidden);
        true
    }

    fn refill(&mut self, parts: impl Iterator<Item = (u32, u32)>, submeshes: &[(usize, u32, u32)], hidden: &[bool]) {
        // A failed rebuild must not leave a valid key for a partial table.
        let mut visibility = self.visibility.take().unwrap_or_default();
        self.spans.clear();
        self.runs.clear();
        #[cfg(test)]
        let visits = std::cell::Cell::new(0);
        for (part, (first, count)) in parts.enumerate() {
            let start = self.runs.len();
            // Exactly MeshView::shown_ranges's admission: one whole part when
            // none of its submeshes is hidden, otherwise its shown runs in their
            // existing order. Never merge or re-sort index runs.
            let mine = || {
                let rows = submeshes.iter().zip(hidden);
                #[cfg(test)]
                let rows = rows.inspect(|_| visits.set(visits.get() + 1));
                rows.filter(|((at, _, _), _)| *at == part)
            };
            if !mine().any(|(_, &h)| h) {
                self.runs.push(first..first + count);
            } else {
                self.runs.extend(mine().filter(|(_, h)| !**h).map(|((_, first, count), _)| *first..*first + *count));
            }
            self.spans.push(start..self.runs.len());
        }
        visibility.clear();
        visibility.extend_from_slice(hidden);
        self.visibility = Some(visibility);
        #[cfg(test)]
        {
            self.source_visits = visits.get();
        }
    }

    fn part(&self, part: usize) -> &[std::ops::Range<u32>] {
        let Some(span) = self.spans.get(part) else { return &[] };
        self.runs.get(span.clone()).unwrap_or(&[])
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct DrawRangeWork {
    parts: usize,
    runs: usize,
    former_outer_capacity: usize,
    former_inner_owners: usize,
    former_inner_capacity: usize,
    spans_before: usize,
    spans_after: usize,
    runs_before: usize,
    runs_after: usize,
    snapshot_rebuilt: bool,
    snapshot_source_visits: usize,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
struct ProjectionRangeWork {
    calls: usize,
    former_flatten_calls: usize,
    snapshot_refills: usize,
    snapshot_source_visits: usize,
    locked_painted_scans: usize,
}

/// A model on the GPU, ready to draw.
pub struct MeshView {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    parts: Vec<PartGpu>,
    draw_ranges: DrawRanges,
    #[cfg(test)]
    former_draw_ranges: bool,
    #[cfg(test)]
    draw_range_work: DrawRangeWork,
    #[cfg(test)]
    former_eager_studio_worlds: bool,
    /// Actual world positions collected and nonempty temporary vector owners.
    #[cfg(test)]
    studio_world_work: (usize, usize),
    #[cfg(test)]
    former_repeated_camera_matrices: bool,
    /// Look-at, vertical projection factor, and matrix-product evaluations.
    #[cfg(test)]
    camera_matrix_work: (usize, usize, usize),
    pipeline: wgpu::RenderPipeline,
    view_buffer: wgpu::Buffer,
    view_bind: wgpu::BindGroup,
    /// The samples a pixel of it takes as it shows (see [`live_samples`]).
    samples: u32,
    /// The depth and samples for the two most recently used model-picture sizes, oldest first.
    attachments: Vec<Attachments>,
    #[cfg(test)]
    former_attachment_fifo: bool,
    #[cfg(test)]
    attachment_creations: usize,
    texture_size: u32,
    part_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// The model as the CPU keeps it, to tell which texels a projected stroke can reach.
    positions: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    triangles: Vec<[u32; 3]>,
    projector: Option<Projector>,
    #[cfg(test)]
    former_eager_seen_depth: bool,
    /// Fresh seen depth textures and uses of the existing screen depth.
    #[cfg(test)]
    seen_depth_work: (usize, usize),
    /// Actual screen distance passes encoded by project_into.
    #[cfg(test)]
    distance_measurements: usize,
    #[cfg(test)]
    former_unproved_projection_geometry: bool,
    /// Its vertices as a camera last saw them (clip space), for telling so.
    on_screen: Option<SeenVertices>,
    /// How the stroke being carried on was last carried, and the squares it has reached so far (a
    /// bit each: see [`carry_tiles`]).
    carried: Option<CarriedLanding>,
    #[cfg(test)]
    former_cumulative_region_recompute: bool,
    #[cfg(test)]
    cumulative_region_builds: std::cell::Cell<usize>,
    #[cfg(test)]
    former_tile_rects: bool,
    #[cfg(test)]
    former_corner_clip: bool,
    #[cfg(test)]
    corner_clip_work: CornerClipWork,
    #[cfg(test)]
    former_projection_ranges: bool,
    #[cfg(test)]
    former_seen_hiding_ranges: bool,
    #[cfg(test)]
    former_draw_region_vectors: bool,
    #[cfg(test)]
    reach_corner_transforms: std::cell::Cell<usize>,
    #[cfg(test)]
    projection_range_work: ProjectionRangeWork,
    /// Strokes are carried on whole each time, and an albedo's levels all made again: for tests
    /// comparing the two.
    carries_whole: bool,
    /// The texels drawn as strokes were carried on and levels made, all told.
    texels_drawn: u64,
    #[cfg(test)]
    former_mip_rect_duplicates: bool,
    #[cfg(test)]
    mip_region_draws: usize,
    /// What builds the albedos' smaller levels.
    mipper: Option<Mipper>,
    /// What finds which tiles of a texture a stroke reaches.
    footprint: Option<Footprint>,
    /// The same in a fragment pass, on a GPU without compute passes.
    footprint_marks: Option<FootprintMarks>,
    /// The environment it is lit by, and the layout and samplers to bind it with.
    lighting: Lighting,
    view_layout: wgpu::BindGroupLayout,
    cube_sampler: wgpu::Sampler,
    table_sampler: wgpu::Sampler,
    /// The environment drawn behind the model, and how bright the light is taken.
    backdrop: Option<wgpu::RenderPipeline>,
    exposure: f32,
    /// Without the environment behind it, the canvas's surround grid is, if given; and what draws it.
    grid: Option<SurroundGrid>,
    grid_draw: Option<GridDraw>,
    /// The model's middle and the height of its lowest point (the studio's floor), in the world.
    middle: [f32; 3],
    floor: f32,
    /// What draws the Lighting Studio's floor and lights.
    studio_draw: Option<StudioDraw>,
    /// The lights it is lit by (at most [`MOST_LIGHTS`]).
    pub lights: Vec<Light>,
    /// The light (the lights and the environment) stays with the camera as the model is turned:
    /// it shines as it did seen from the studio's camera turned so (a unit quaternion).
    pub light_turn: [f32; 4],
    /// A channel with nothing painted in it.
    blank: wgpu::TextureView,
    /// Each submesh's part and its run of indices, and whether it is hidden.
    submeshes: Vec<(usize, u32, u32)>,
    hidden: Vec<bool>,
    /// The submeshes that take no strokes (see [`MeshView::set_painted`]).
    unpainted: Vec<bool>,
    /// The framing's unit (the model's largest side over 4): the lights stand that far apart.
    unit: f32,
    /// What it draws into.
    format: wgpu::TextureFormat,
    /// The textures' colours to the target's (rows, in linear light), if they differ.
    convert: Option<[[f32; 3]; 3]>,
    pub orbit: Orbit,
    /// Strokes reach every surface under them, not only the nearest.
    pub paint_through: bool,
    /// Strokes reach only this (the selection, in the texture's space) if given.
    pub within: Option<wgpu::TextureView>,
    /// The selection shown on the model, if there is one.
    pub selection: Option<ShownSelection>,
    selection_draw: Option<SelectionDraw>,
}

/// The surround grid's pipeline and its uniform.
struct GridDraw {
    pipeline: wgpu::RenderPipeline,
    buffer: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GridUniform {
    v0: [f32; 4],
    v1: [f32; 4],
    v2: [f32; 4],
}

impl GridDraw {
    fn new(gpu: &Gpu, format: wgpu::TextureFormat, samples: u32) -> GridDraw {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh surround"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/surround.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh surround"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh surround"),
            size: std::mem::size_of::<GridUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mesh surround"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh surround"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh surround"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_surround"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: multisample(samples),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_surround"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        GridDraw { pipeline, buffer, bind }
    }
}

/// The Lighting Studio's floor and lights' pipelines and their uniform.
struct StudioDraw {
    floor: wgpu::RenderPipeline,
    cubes: wgpu::RenderPipeline,
    buffer: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

impl StudioDraw {
    fn new(gpu: &Gpu, format: wgpu::TextureFormat, samples: u32) -> StudioDraw {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("studio"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/studio.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("studio"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("studio"),
            size: std::mem::size_of::<StudioUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("studio"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("studio"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |label: &str, vs: &str, fs: &str, write: bool, blend: Option<wgpu::BlendState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(write),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: multisample(samples),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let floor = pipeline(
            "studio floor",
            "vs_floor",
            "fs_floor",
            false,
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        );
        let cubes = pipeline("studio lights", "vs_cube", "fs_cube", true, None);
        StudioDraw { floor, cubes, buffer, bind }
    }
}

/// What the distances to the nearest surface are kept in on `gpu`: floats where it draws into them
/// and reads them back as drawn, else 8 bits a channel holding a float's bytes. (On OpenGL ES
/// without filtering for 32-bit floats, as a PowerVR Rogue GE8320's, the floats read as nothing:
/// every surface would seem behind something nearer, and a stroke lay nothing. See
/// `float_reads.rs`.)
fn distance_format(gpu: &Gpu) -> wgpu::TextureFormat {
    if gpu.draws(DISTANCE) && gpu.reads_floats_back(DISTANCE) { DISTANCE } else { wgpu::TextureFormat::Rgba8Unorm }
}

// A map callback alone says only that wgpu considers the command done.
// Its own same-command marker must also be present before a retained
// geometry texture becomes reusable. No callback calls into wgpu; the
// current owner checks the mapped bytes on its next nonblocking look.
const GEOMETRY_WAITING: u8 = 0;
const GEOMETRY_MAPPED: u8 = 1;
const GEOMETRY_FAILED: u8 = 2;
type GeometryMapState = std::sync::Arc<std::sync::atomic::AtomicU8>;

struct GeometryMapTicket(GeometryMapState);

impl Drop for GeometryMapTicket {
    fn drop(&mut self) {
        use std::sync::atomic::Ordering;
        // Dropping an unsubmitted encoder or a refused command buffer
        // can drop its callback without ever invoking it.
        let _ = self.0.compare_exchange(GEOMETRY_WAITING, GEOMETRY_FAILED, Ordering::Release, Ordering::Relaxed);
    }
}

impl GeometryMapTicket {
    fn complete(self, mapped: bool) {
        use std::sync::atomic::Ordering;
        self.0.store(if mapped { GEOMETRY_MAPPED } else { GEOMETRY_FAILED }, Ordering::Release);
    }
}

enum GeometryProof {
    Pending { buffer: wgpu::Buffer, mark: crate::proof::Mark, state: GeometryMapState },
    Proven,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GeometryStatus {
    Pending,
    Proven,
    Failed,
}

impl GeometryProof {
    /// Encode the proof immediately behind the geometry draw, in the
    /// caller's own encoder. A new attempt has its own buffer and
    /// callback state: a late callback cannot certify another owner.
    fn record(gpu: &Gpu, encoder: &mut wgpu::CommandEncoder) -> Self {
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("projected geometry proof"),
            size: crate::proof::MARK_BYTES,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let Some(mark) = gpu.mark(encoder, &buffer, 0) else { return Self::Failed };
        let state = GeometryMapState::new(std::sync::atomic::AtomicU8::new(GEOMETRY_WAITING));
        let ticket = GeometryMapTicket(state.clone());
        encoder.map_buffer_on_submit(&buffer, wgpu::MapMode::Read, 0..mark.end(), move |r| ticket.complete(r.is_ok()));
        Self::Pending { buffer, mark, state }
    }

    fn status(&mut self, gpu: &Gpu) -> GeometryStatus {
        use std::sync::atomic::Ordering;
        if gpu.is_lost() {
            *self = Self::Failed;
            return GeometryStatus::Failed;
        }
        let Self::Pending { buffer, mark, state } = self else {
            return if matches!(self, Self::Proven) { GeometryStatus::Proven } else { GeometryStatus::Failed };
        };
        if state.load(Ordering::Acquire) == GEOMETRY_WAITING && crate::poll(&gpu.device, wgpu::PollType::Poll).is_err()
        {
            *self = Self::Failed;
            return GeometryStatus::Failed;
        }
        match state.load(Ordering::Acquire) {
            GEOMETRY_WAITING => GeometryStatus::Pending,
            GEOMETRY_MAPPED => {
                let proven = buffer.get_mapped_range(0..mark.end()).is_ok_and(|bytes| mark.found(&bytes));
                buffer.unmap();
                // No retained readback buffer after the owner has its answer.
                *self = if proven { Self::Proven } else { Self::Failed };
                if proven { GeometryStatus::Proven } else { GeometryStatus::Failed }
            }
            _ => {
                *self = Self::Failed;
                GeometryStatus::Failed
            }
        }
    }
}

/// An exact part's immutable UV island view. Its unselected dilation
/// binds only resources already owned by this same Projector: the
/// shared scratch, this island and the everywhere mask.
struct ProjectIsland {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    unselected_dilate: std::sync::OnceLock<wgpu::BindGroup>,
    proof: Option<GeometryProof>,
}

/// What carrying strokes onto the model takes: its pipelines, and the nearest surface's distance
/// for each screen pixel (with a depth buffer to find it), the screen's size.
struct Projector {
    /// What projected strokes and the distances are drawn in here (see [`STROKE`], [`DISTANCE`]).
    stroke_format: wgpu::TextureFormat,
    distance_format: wgpu::TextureFormat,
    distance_pipeline: wgpu::RenderPipeline,
    project_pipeline: wgpu::RenderPipeline,
    picture_pipeline: wgpu::RenderPipeline,
    laid_pipeline: wgpu::RenderPipeline,
    seen_pipeline: wgpu::RenderPipeline,
    seen_hiding_pipeline: wgpu::RenderPipeline,
    islands_pipeline: wgpu::RenderPipeline,
    dilate_pipeline: wgpu::RenderPipeline,
    material_dilate_pipeline: wgpu::RenderPipeline,
    coverage_pipeline: wgpu::RenderPipeline,
    /// What may be reached when there is no selection: everywhere.
    everywhere: wgpu::TextureView,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    /// What carries a stroke's coverage into a roughness or metalness: its pipeline, the layout
    /// of its look, a uniform for each of the two (so both can be drawn in one submission), the
    /// sources' sampler (tiling) and white for no source.
    material_pipeline: wgpu::RenderPipeline,
    material_layout: wgpu::BindGroupLayout,
    material_uniforms: [wgpu::Buffer; 2],
    /// Plain roughness and metalness each have their own live uniform.
    /// A retained group here binds only this Projector's own white texel,
    /// sampler and that exact uniform, never an external brush source.
    plain_material_looks: [std::sync::OnceLock<wgpu::BindGroup>; 2],
    source_sampler: wgpu::Sampler,
    white: wgpu::TextureView,
    #[cfg(test)]
    former_eager_material_look: bool,
    #[cfg(test)]
    former_material_destination_coverage: bool,
    #[cfg(test)]
    material_look_calls: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    material_look_creations: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    sourced_material_look_creations: std::sync::atomic::AtomicUsize,
    /// What reads a stroke's grain along the model's axes into the texture's space: its pipeline,
    /// the dilation into the grain's own format, its uniform, and the picture it makes (the
    /// texture's size; viewed whole and as an array of one, as a canvas reads grains).
    grain_pipeline: wgpu::RenderPipeline,
    grain_dilate_pipeline: wgpu::RenderPipeline,
    grain_uniform: wgpu::Buffer,
    grain: Option<(wgpu::TextureView, wgpu::TextureView)>,
    screen: Option<(wgpu::Texture, wgpu::TextureView, wgpu::TextureView)>,
    /// The camera and the runs of indices the screen's distances were last found for.
    seen: Option<SeenRuns>,
    seen_proof: Option<GeometryProof>,
    /// What clears a part of a projected stroke, before it is projected there again.
    clear_pipeline: wgpu::RenderPipeline,
    /// The stroke as projected, before it is grown past the islands (the texture's size).
    scratch: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// Each part's islands, once drawn.
    islands: Vec<Option<ProjectIsland>>,
    #[cfg(test)]
    former_eager_dilation: bool,
    #[cfg(test)]
    dilate_calls: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    dilate_creations: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    external_dilate_creations: std::sync::atomic::AtomicUsize,
}

impl MeshView {
    fn mesh_pipeline(
        gpu: &Gpu,
        view_layout: &wgpu::BindGroupLayout,
        part_layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        samples: u32,
        source: &str,
    ) -> wgpu::RenderPipeline {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh"),
            bind_group_layouts: &[Some(view_layout), Some(part_layout)],
            immediate_size: 0,
        });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<VertexGpu>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: multisample(samples),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &crate::lighting::radiance_constants(gpu),
                    ..Default::default()
                },
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    /// Triangle arrays are contiguous u32 indices with no inter-element
    /// padding. Borrow their native-endian bytes for the synchronous upload
    /// rather than allocating another flattened array of the same indices.
    fn triangle_index_bytes(triangles: &[[u32; 3]]) -> &[u8] {
        bytemuck::cast_slice(triangles)
    }

    /// `mesh` on the GPU, each part with an albedo texture `texture_size` square (empty: its base
    /// colour shows, white to begin with), to draw into targets of `format`.
    pub fn new(gpu: &Gpu, mesh: &Mesh, texture_size: u32, format: wgpu::TextureFormat) -> MeshView {
        MeshView::with_samples(gpu, mesh, texture_size, format, live_samples(gpu, format))
    }

    /// [`MeshView::new`] drawing `samples` (1 or 4) a pixel, whatever the GPU does; with 1, its
    /// textures read once a pixel however it slants: for tests.
    #[doc(hidden)]
    pub fn with_samples(
        gpu: &Gpu,
        mesh: &Mesh,
        texture_size: u32,
        format: wgpu::TextureFormat,
        samples: u32,
    ) -> MeshView {
        let device = &gpu.device;
        let vertices: Vec<VertexGpu> =
            mesh.vertices.iter().map(|v| VertexGpu { position: v.position, normal: v.normal, uv: v.uv }).collect();
        let vertex_buffer = crate::canvas::buffer_init(
            device,
            "mesh vertices",
            bytemuck::cast_slice(&vertices),
            wgpu::BufferUsages::VERTEX,
        );
        let index_buffer = crate::canvas::buffer_init(
            device,
            "mesh indices",
            Self::triangle_index_bytes(&mesh.triangles),
            wgpu::BufferUsages::INDEX,
        );
        let texture_entry = |binding, view_dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension,
                multisampled: false,
            },
            count: None,
        };
        let sampler_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let view_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh view"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture_entry(1, wgpu::TextureViewDimension::Cube),
                sampler_entry(2),
                texture_entry(3, wgpu::TextureViewDimension::D2),
                sampler_entry(4),
            ],
        });
        let part_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh part"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                map_entry(3),
                map_entry(4),
                map_entry(5),
                map_entry(6),
            ],
        });
        // nothing painted in a channel: the material's own value shows
        let blank = gpu
            .texture_with_data(
                &wgpu::TextureDescriptor {
                    label: Some("mesh blank map"),
                    size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: ALBEDO,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                &[0, 0, 0, 0],
            )
            .create_view(&wgpu::TextureViewDescriptor::default());
        let view_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh view"),
            size: std::mem::size_of::<ViewUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let cube_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("environment radiance"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let table_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("brdf table"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let lighting = Lighting::new(gpu, &Equirect::uniform([NEUTRAL_LIGHT; 3]));
        let view_bind = view_bind(device, &view_layout, &view_buffer, &lighting, &cube_sampler, &table_sampler);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mesh albedo"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            // (one where the GPU has none: wgpu sees to it)
            anisotropy_clamp: if samples == 1 || gpu.is_weak() { 1 } else { ANISOTROPY },
            ..Default::default()
        });
        let side = texture_size.clamp(1, gpu.max_texture_size());
        let parts = mesh
            .parts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                // the material's own colour, roughness and metalness under what is painted
                let ([r, g, b], roughness, metallic) = mesh.surface(i);
                let uniform = crate::canvas::buffer_init(
                    device,
                    "mesh part",
                    bytemuck::bytes_of(&PartUniform {
                        base: [r, g, b, 1.0],
                        material: [roughness, metallic, 0.0, 0.0],
                    }),
                    wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                );
                // nothing painted yet: its base colour shows through a clear albedo
                let views = [blank.clone(), blank.clone(), blank.clone(), blank.clone(), blank.clone()];
                let bind = part_bind(device, &part_layout, &sampler, &views, &uniform);
                PartGpu {
                    first: (p.first * 3) as u32,
                    count: (p.count * 3) as u32,
                    texture: None,
                    uniform,
                    bind,
                    views,
                    maps: [None, None],
                    mips: None,
                }
            })
            .collect();
        let pipeline =
            Self::mesh_pipeline(gpu, &view_layout, &part_layout, format, samples, include_str!("shaders/mesh.wgsl"));
        // the environment behind the model: drawn first, over everything, under the model
        let backdrop = MeshView::backdrop_pipeline(gpu, &view_layout, format, samples);
        // One immutable whole-mesh bounds snapshot serves the camera, studio
        // center/floor and lighting unit. Framing's empty default box has
        // the same +0 center as the studio's old empty fallback.
        let bounds = mesh.bounds();
        let unit = Orbit::unit_from_bounds(bounds);
        let orbit = Orbit::framing_from_bounds(bounds, unit);
        MeshView {
            vertices: vertex_buffer,
            indices: index_buffer,
            parts,
            draw_ranges: DrawRanges::default(),
            #[cfg(test)]
            former_draw_ranges: false,
            #[cfg(test)]
            draw_range_work: DrawRangeWork::default(),
            #[cfg(test)]
            former_eager_studio_worlds: false,
            #[cfg(test)]
            studio_world_work: (0, 0),
            #[cfg(test)]
            former_repeated_camera_matrices: false,
            #[cfg(test)]
            camera_matrix_work: (0, 0, 0),
            pipeline,
            view_buffer,
            view_bind,
            samples,
            attachments: Vec::new(),
            #[cfg(test)]
            former_attachment_fifo: false,
            #[cfg(test)]
            attachment_creations: 0,
            texture_size: side,
            part_layout,
            sampler,
            positions: mesh.vertices.iter().map(|v| v.position).collect(),
            uvs: mesh.vertices.iter().map(|v| v.uv).collect(),
            triangles: mesh.triangles.clone(),
            projector: None,
            #[cfg(test)]
            former_eager_seen_depth: false,
            #[cfg(test)]
            seen_depth_work: (0, 0),
            #[cfg(test)]
            distance_measurements: 0,
            #[cfg(test)]
            former_unproved_projection_geometry: false,
            on_screen: None,
            carried: None,
            #[cfg(test)]
            former_cumulative_region_recompute: false,
            #[cfg(test)]
            cumulative_region_builds: std::cell::Cell::new(0),
            #[cfg(test)]
            former_tile_rects: false,
            #[cfg(test)]
            former_corner_clip: false,
            #[cfg(test)]
            corner_clip_work: CornerClipWork::default(),
            #[cfg(test)]
            former_projection_ranges: false,
            #[cfg(test)]
            former_seen_hiding_ranges: false,
            #[cfg(test)]
            former_draw_region_vectors: false,
            #[cfg(test)]
            reach_corner_transforms: std::cell::Cell::new(0),
            #[cfg(test)]
            projection_range_work: ProjectionRangeWork::default(),
            carries_whole: false,
            texels_drawn: 0,
            #[cfg(test)]
            former_mip_rect_duplicates: false,
            #[cfg(test)]
            mip_region_draws: 0,
            mipper: None,
            footprint: None,
            footprint_marks: None,
            lighting,
            view_layout,
            cube_sampler,
            table_sampler,
            backdrop: Some(backdrop),
            exposure: 1.0,
            grid: None,
            grid_draw: None,
            middle: orbit.target,
            floor: bounds.map_or(-1.0, |(lo, _)| lo[1]),
            studio_draw: None,
            lights: Light::DEFAULTS.to_vec(),
            light_turn: UNTURNED,
            blank,
            submeshes: mesh.submeshes.iter().map(|m| (m.part, (m.first * 3) as u32, (m.count * 3) as u32)).collect(),
            hidden: vec![false; mesh.submeshes.len()],
            unpainted: Vec::new(),
            unit,
            format,
            convert: None,
            orbit,
            paint_through: false,
            within: None,
            selection: None,
            selection_draw: None,
        }
    }

    /// Takes the textures' colours into the target's (rows of a matrix in linear light) from now
    /// on, or none when they are the same.
    pub fn set_convert(&mut self, convert: Option<[[f32; 3]; 3]>) {
        self.convert = convert;
    }

    /// The model as [`MeshView::render`] draws it, `width` × `height`, read back as RGBA8 in the
    /// textures' own colours (for a thumbnail). Waits for the GPU.
    pub fn picture(&mut self, gpu: &Gpu, width: u32, height: u32, clear: [f64; 4]) -> Result<Vec<u8>, GpuError> {
        let (width, height) = (width.max(1), height.max(1));
        let target = gpu.texture(&wgpu::TextureDescriptor {
            label: Some("model picture"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder =
            gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("model picture") });
        let convert = self.convert.take();
        self.render(gpu, &mut encoder, &view, width, height, clear);
        self.convert = convert;
        let mut rgba = read_rendered_texture(gpu, &target, width, height, encoder)?;
        if matches!(self.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb) {
            for px in rgba.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
        }
        Ok(rgba)
    }

    /// The submesh's corners' middle and their greatest distance from that middle.
    /// Two immutable passes over the same valid corner order avoid expanding
    /// every indexed triangle into a temporary vector for its row picture.
    fn submesh_framing(positions: &[[f32; 3]], tris: &[[u32; 3]]) -> ([f32; 3], f32) {
        let corners = || tris.iter().flatten().filter_map(move |&i| positions.get(i as usize));
        let (lo, hi) = corners().fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), p| {
            ([lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])], [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])])
        });
        let middle = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        let reach = corners()
            .map(|p| ((p[0] - middle[0]).powi(2) + (p[1] - middle[1]).powi(2) + (p[2] - middle[2]).powi(2)).sqrt())
            .fold(0.0f32, f32::max)
            .max(1e-6);
        (middle, reach)
    }

    /// Submesh `index` on its own, seen from where the camera looks at the model now, filling a
    /// `side` square with a little room round it, on nothing (RGBA8): its row's picture.
    pub fn submesh_picture(&mut self, gpu: &Gpu, index: usize, side: u32) -> Result<Vec<u8>, GpuError> {
        self.submesh_picture_from(gpu, index, side, self.orbit)
    }

    /// The same isolated row picture from a retained camera orientation and field of
    /// view. The row still frames its own corners, not the retained target or distance.
    pub fn submesh_picture_from(
        &mut self,
        gpu: &Gpu,
        index: usize,
        side: u32,
        orbit: Orbit,
    ) -> Result<Vec<u8>, GpuError> {
        let Some(&(_, first, count)) = self.submeshes.get(index) else {
            return Ok(vec![0; (side * side * 4) as usize]);
        };
        // its corners' middle and how far they reach from it
        let tris = self.triangles.get(first as usize / 3..(first + count) as usize / 3).unwrap_or(&[]);
        let (middle, reach) = Self::submesh_framing(&self.positions, tris);
        let kept = (self.orbit, self.hidden.clone(), self.backdrop.take(), self.grid.take());
        self.orbit = Orbit { target: middle, distance: reach * 1.15 / (orbit.fov / 2.0).sin(), ..orbit };
        for (k, h) in self.hidden.iter_mut().enumerate() {
            *h = k != index;
        }
        let picture = self.picture(gpu, side, side, [0.0; 4]);
        (self.orbit, self.hidden, self.backdrop, self.grid) = kept;
        picture
    }

    pub fn part_count(&self) -> usize {
        self.parts.len()
    }

    /// The side of each part's texture.
    pub fn texture_size(&self) -> u32 {
        self.texture_size
    }

    /// The model's framing unit, computed once from the whole mesh when this
    /// view was made. Camera zoom uses the same unit as its studio and lights.
    pub fn framing_unit(&self) -> f32 {
        self.unit
    }

    /// Part `part`'s albedo: premultiplied RGBA8, the texture's size square, rows top down.
    /// False if there is no such part or the pixels aren't that size.
    pub fn set_albedo(&mut self, gpu: &Gpu, part: usize, rgba: &[u8]) -> bool {
        let side = self.texture_size;
        let Some(p) = self.parts.get_mut(part) else { return false };
        if rgba.len() != (side as usize) * (side as usize) * 4 {
            return false;
        }
        // its own texture, made the first time and shown from now on in place of any other
        let texture = p.texture.get_or_insert_with(|| {
            gpu.texture(&wgpu::TextureDescriptor {
                label: Some("mesh albedo"),
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: ALBEDO,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        });
        p.views[0] = texture.create_view(&wgpu::TextureViewDescriptor::default());
        p.mips = None;
        p.bind = part_bind(&gpu.device, &self.part_layout, &self.sampler, &p.views, &p.uniform);
        gpu.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 4), rows_per_image: Some(side) },
            wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
        );
        true
    }

    /// Part `part` shows `albedo` from now on (premultiplied, any size): a texture set's canvas
    /// as composited, say, so the model shows its layers and the stroke being drawn.
    pub fn set_albedo_view(&mut self, gpu: &Gpu, part: usize, albedo: &wgpu::TextureView) {
        let Some(p) = self.parts.get_mut(part) else { return };
        p.views[0] = albedo.clone();
        p.texture = None;
        // (its levels no longer kept as the albedo changes)
        if let Some(levels) = p.mips.as_mut() {
            levels.of = None;
            // No longer showing a filtered copy of that external source.
            // Release its binding too; the internal mip views remain owned
            // by this same chain for its eventual reuse.
            if let Some(first) = levels.each.first_mut() {
                first.from = None;
            }
        }
        p.bind = part_bind(&gpu.device, &self.part_layout, &self.sampler, &p.views, &p.uniform);
    }

    /// Part `part`'s roughness (`channel` 1) or metalness (2) painted over its material's from
    /// now on: `map` premultiplied, its grey taking the place of the material's value as far as
    /// it covers (any size); none, the material's own everywhere.
    pub fn set_channel_view(&mut self, gpu: &Gpu, part: usize, channel: usize, map: Option<&wgpu::TextureView>) {
        self.set_channel_view_with_health(gpu, part, channel, map, || !gpu.is_lost() && gpu.errors() == 0);
    }

    fn set_channel_view_with_health(
        &mut self,
        gpu: &Gpu,
        part: usize,
        channel: usize,
        map: Option<&wgpu::TextureView>,
        healthy: impl FnOnce() -> bool,
    ) {
        let Some(p) = self.parts.get_mut(part) else { return };
        let Some(slot) = p.views.get_mut(channel).filter(|_| channel == 1 || channel == 2) else { return };
        let wanted = map.unwrap_or(&self.blank);
        // A canvas redraw often changes the pixels of the very same
        // composite view. Its current bind already reads those live pixels;
        // leave the entire part's bindings alone unless the view changes.
        // If the device is known unhealthy, preserve the prior attempted
        // rebind rather than treating an earlier binding as a valid hit.
        if &*slot == wanted && healthy() {
            return;
        }
        *slot = wanted.clone();
        p.bind = part_bind(&gpu.device, &self.part_layout, &self.sampler, &p.views, &p.uniform);
    }

    /// Shades part `part` by its `kind` of map from now on: `rgba` (`side` square, RGBA8); none,
    /// without one.
    pub fn set_surface_map(&mut self, gpu: &Gpu, part: usize, kind: SurfaceMap, map: Option<(u32, &[u8])>) {
        let Some(p) = self.parts.get_mut(part) else { return };
        let k = match kind {
            SurfaceMap::Normal => 0,
            SurfaceMap::Occlusion => 1,
        };
        let texture =
            map.filter(|(side, rgba)| *side > 0 && rgba.len() == (*side as usize).pow(2) * 4).map(|(side, rgba)| {
                gpu.texture_with_data(
                    &wgpu::TextureDescriptor {
                        label: Some("mesh surface map"),
                        size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    },
                    rgba,
                )
            });
        let view = texture
            .as_ref()
            .map_or_else(|| self.blank.clone(), |t| t.create_view(&wgpu::TextureViewDescriptor::default()));
        let shown = if texture.is_some() { 1.0f32 } else { 0.0 };
        if let (Some(v), Some(slot)) = (p.views.get_mut(3 + k), p.maps.get_mut(k)) {
            *v = view;
            *slot = texture;
        }
        // its flag: the material's third or fourth number
        gpu.queue.write_buffer(&p.uniform, 24 + 4 * k as u64, bytemuck::bytes_of(&shown));
        p.bind = part_bind(&gpu.device, &self.part_layout, &self.sampler, &p.views, &p.uniform);
    }

    /// Shows `albedo` (premultiplied RGBA8, the texture size square) on part `part` through
    /// smaller copies of itself made now, so a far or slanting surface shows it filtered. Called
    /// again whenever the albedo changes: only within `changed` where that is all that has since
    /// it was last given, all of them for none (or another albedo than the last).
    pub fn set_albedo_filtered(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        albedo: &wgpu::TextureView,
        changed: Option<&[IRect]>,
    ) {
        let side = self.texture_size;
        let mipper = self.mipper.get_or_insert_with(|| Mipper::new(gpu));
        let Some(p) = self.parts.get_mut(part) else { return };
        let levels = p.mips.get_or_insert_with(|| {
            let count = u32::BITS - side.max(1).leading_zeros();
            let texture = gpu.texture(&wgpu::TextureDescriptor {
                label: Some("albedo levels"),
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                mip_level_count: count,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | if cfg!(test) { wgpu::TextureUsages::COPY_SRC } else { wgpu::TextureUsages::empty() },
                view_formats: &[],
            });
            let each = (0..count)
                .map(|level| MipLevel {
                    target: texture.create_view(&wgpu::TextureViewDescriptor {
                        base_mip_level: level,
                        mip_level_count: Some(1),
                        ..Default::default()
                    }),
                    from: None,
                })
                .collect();
            Levels {
                each,
                all: texture.create_view(&wgpu::TextureViewDescriptor::default()),
                of: None,
                #[cfg(test)]
                texture,
            }
        });
        let shown = levels.of.as_ref() == Some(albedo);
        let mut rects = match changed.filter(|_| shown && !self.carries_whole) {
            Some(changed) => changed.to_vec(),
            None => vec![IRect::from_size(side, side)],
        };
        // Copy level zero, then area-filter the previous level. A dirty source
        // texel can overlap two target texels when either extent is odd.
        let mut source = albedo;
        let mut previous_size = side;
        for (level, MipLevel { target, from }) in levels.each.iter_mut().enumerate() {
            let size = side.checked_shr(level as u32).unwrap_or(0).max(1);
            let full = IRect::from_size(size, size);
            for r in &mut rects {
                if level > 0 {
                    *r = mip_dirty(*r, previous_size, size);
                }
                *r = r.intersect(full);
            }
            previous_size = size;
            rects.retain(|r| !r.is_empty());
            // Adjacent equal destination scissors may arise after
            // several source rectangles contract onto the same texels.
            // Every mip pass replaces pixels from its distinct,
            // immutable previous level (no blend): repeating an exact
            // rectangle gives the same values. Removing only adjacent
            // equality keeps all other original draw order and bounds.
            #[cfg(test)]
            let former = self.former_mip_rect_duplicates;
            #[cfg(not(test))]
            let former = false;
            if !former {
                rects.dedup();
            }
            if rects.is_empty() {
                break;
            }
            #[cfg(test)]
            {
                self.mip_region_draws += rects.len();
            }
            self.texels_drawn += rects.iter().map(|r| r.area()).sum::<u64>();
            let load =
                if rects.contains(&full) { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) } else { wgpu::LoadOp::Load };
            let bind = mipper.keep_bind(gpu, from, source);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("albedo level"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(if level == 0 { &mipper.copy } else { &mipper.halve });
            pass.set_bind_group(0, bind, &[]);
            draw_within(&mut pass, &rects);
            drop(pass);
            source = target;
        }
        if shown {
            return;
        }
        p.views[0] = levels.all.clone();
        levels.of = Some(albedo.clone());
        // its own texture, if it had one, is shown no more
        p.texture = None;
        p.bind = part_bind(&gpu.device, &self.part_layout, &self.sampler, &p.views, &p.uniform);
    }

    /// The colour part `part` shows where nothing is painted.
    pub fn set_base(&mut self, gpu: &Gpu, part: usize, color: [f32; 3]) {
        if let Some(p) = self.parts.get(part) {
            gpu.queue.write_buffer(&p.uniform, 0, bytemuck::bytes_of(&[color[0], color[1], color[2], 1.0]));
        }
    }

    /// Part `part`'s roughness and metalness (0..1).
    pub fn set_material(&mut self, gpu: &Gpu, part: usize, roughness: f32, metallic: f32) {
        if let Some(p) = self.parts.get(part) {
            let m = [roughness.clamp(0.0, 1.0), metallic.clamp(0.0, 1.0)];
            gpu.queue.write_buffer(&p.uniform, 16, bytemuck::bytes_of(&m));
        }
    }

    /// Lights the model by `lighting` from now on.
    pub fn set_lighting(&mut self, gpu: &Gpu, lighting: Lighting) {
        self.view_bind = view_bind(
            &gpu.device,
            &self.view_layout,
            &self.view_buffer,
            &lighting,
            &self.cube_sampler,
            &self.table_sampler,
        );
        self.lighting = lighting;
    }

    /// Replace the explicitly authored panorama only after its prefilter
    /// command and the candidate binding have been checked. Neither an
    /// allocation failure nor a silently refused command may retire
    /// the view's previously installed environment. The ordinary raw
    /// lighting setter and neutral/sphere routes are unchanged.
    pub fn set_environment_proved(&mut self, gpu: &Gpu, panorama: &Equirect) -> Result<(), crate::GpuError> {
        let (lighting, bind) = gpu.checked(|| {
            let lighting = Lighting::candidate_produced(gpu, panorama)?;
            let bind = view_bind(
                &gpu.device,
                &self.view_layout,
                &self.view_buffer,
                &lighting,
                &self.cube_sampler,
                &self.table_sampler,
            );
            Ok::<_, crate::GpuError>((lighting, bind))
        })??;
        self.view_bind = bind;
        self.lighting = lighting;
        Ok(())
    }

    /// Relative diffuse environment light at six camera-facing plane normals
    /// (+X, -X, +Y, -Y, +Z, -Z). Read the applied coefficients, using the same
    /// transform as the mesh shader. No point lights, reflectance, exposure or
    /// GPU drawing/readback. Refuse invalid inputs rather than report black.
    pub fn environment_diffuse_axes(&self, turn: [f32; 4]) -> Option<[[f32; 3]; 6]> {
        let sh = self.lighting.sh.map(|c| [c[0], c[1], c[2]]);
        let length = turn.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>();
        // These directions share the actual unit quaternion used in rendering.
        if !length.is_finite() || (length - 1.0).abs() > 1e-4 {
            return None;
        }
        // A deliberately conservative finite bound for all nine basis terms,
        // so even a malformed/extreme SH record cannot overflow before the
        // shared irradiance evaluator's nonnegative clamp.
        let sums = sh.iter().fold([0.0f64; 3], |[r, g, b], &[cr, cg, cb]| {
            [r + f64::from(cr).abs(), g + f64::from(cg).abs(), b + f64::from(cb).abs()]
        });
        if sums.into_iter().any(|sum| {
            let bound = sum * 2.0;
            !bound.is_finite() || bound > f64::from(f32::MAX)
        }) {
            return None;
        }
        let rows = environment_turn_rows(turn);
        let axes = [[1., 0., 0.], [-1., 0., 0.], [0., 1., 0.], [0., -1., 0.], [0., 0., 1.], [0., 0., -1.]];
        let values = axes.map(|axis| menrva_engine::environment::irradiance(&sh, rows.map(|row| dot(row, axis))));
        values.iter().flatten().all(|v| v.is_finite()).then_some(values)
    }

    /// How bright the light is taken (1 as it is).
    pub fn set_exposure(&mut self, exposure: f32) {
        if exposure.is_finite() {
            self.exposure = exposure.max(0.0);
        }
    }

    /// The grid drawn over the clear colour while the environment doesn't show behind the model.
    pub fn set_grid(&mut self, grid: Option<SurroundGrid>) {
        self.grid = grid;
    }

    /// Whether the environment shows behind the model (else the clear colour does).
    pub fn show_environment(&mut self, gpu: &Gpu, shown: bool) {
        if shown == self.backdrop.is_some() {
            return;
        }
        // made again when wanted: the pipeline is cheap beside the frame
        self.backdrop = shown.then(|| MeshView::backdrop_pipeline(gpu, &self.view_layout, self.format, self.samples));
    }

    fn backdrop_pipeline(
        gpu: &Gpu,
        view_layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        samples: u32,
    ) -> wgpu::RenderPipeline {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/mesh.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh backdrop"),
            bind_group_layouts: &[Some(view_layout)],
            immediate_size: 0,
        });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh backdrop"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_backdrop"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: multisample(samples),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_backdrop"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    /// Draws the model into `target` (`width` × `height`), cleared to `clear` first.
    pub fn render(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        clear: [f64; 4],
    ) {
        self.draw(gpu, encoder, target, (width, height), clear, None);
    }

    /// Draws the Lighting Studio into `target` (`width` × `height`), cleared to `clear` first: the
    /// model seen through `orbit` on its round floor, each light a cube.
    #[allow(clippy::too_many_arguments)]
    pub fn render_studio(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        clear: [f64; 4],
        orbit: Orbit,
    ) {
        self.draw(gpu, encoder, target, (width, height), clear, Some(orbit));
    }

    /// Hides submesh `index` (or shows it again): not drawn, and not painted.
    pub fn set_hidden(&mut self, index: usize, hidden: bool) {
        if let Some(h) = self.hidden.get_mut(index) {
            *h = hidden;
        }
    }

    /// Whether submesh `index` takes strokes (shown or not, it still hides what is behind it).
    pub fn set_painted(&mut self, index: usize, painted: bool) {
        self.unpainted.resize(self.submeshes.len(), false);
        if let Some(u) = self.unpainted.get_mut(index) {
            *u = !painted;
        }
    }

    /// The runs of a part that take strokes when at least one submesh in
    /// the model is unpaintable. Keep this separate from shown ranges: a
    /// visible locked surface must still hide the surfaces behind it.
    fn painted_ranges_with_locks(&self, part: usize) -> Vec<std::ops::Range<u32>> {
        let shown = |k: usize| !self.hidden.get(k).copied().unwrap_or(false);
        let takes = |k: usize| !self.unpainted.get(k).copied().unwrap_or(false);
        let mine = self.submeshes.iter().enumerate().filter(|(_, (at, _, _))| *at == part);
        mine.filter(|(k, _)| shown(*k) && takes(*k)).map(|(_, (_, first, count))| *first..*first + *count).collect()
    }

    /// The runs of indices of part `part` that are shown: all of it, unless a submesh in it is
    /// hidden.
    fn shown_ranges(&self, part: usize) -> Vec<std::ops::Range<u32>> {
        let Some(p) = self.parts.get(part) else { return Vec::new() };
        let mine = || self.submeshes.iter().zip(&self.hidden).filter(move |((at, _, _), _)| *at == part);
        if !mine().any(|(_, &h)| h) {
            return std::iter::once(p.first..p.first + p.count).collect();
        }
        mine().filter(|(_, h)| !**h).map(|((_, first, count), _)| *first..*first + *count).collect()
    }

    /// Current ordered painted and shown runs. Use the same exact flat
    /// visibility snapshot as the viewport, but copy the values into each
    /// landing/seen receipt so later visibility changes cannot change it.
    fn projection_ranges(&mut self, part: usize) -> (Vec<std::ops::Range<u32>>, Vec<std::ops::Range<u32>>) {
        let locked = self.unpainted.iter().any(|u| *u);
        #[cfg(test)]
        {
            self.projection_range_work.calls += 1;
            self.projection_range_work.locked_painted_scans += usize::from(locked);
            if self.former_projection_ranges {
                self.projection_range_work.former_flatten_calls += 1;
                let painted = if locked { self.painted_ranges_with_locks(part) } else { self.shown_ranges(part) };
                let shown = (0..self.parts.len()).flat_map(|i| self.shown_ranges(i)).collect();
                return (painted, shown);
            }
        }
        let _refilled =
            self.draw_ranges.ensure(self.parts.iter().map(|p| (p.first, p.count)), &self.submeshes, &self.hidden);
        #[cfg(test)]
        {
            self.projection_range_work.snapshot_refills += usize::from(_refilled);
            self.projection_range_work.snapshot_source_visits += self.draw_ranges.source_visits;
        }
        let painted = if locked { self.painted_ranges_with_locks(part) } else { self.draw_ranges.part(part).to_vec() };
        (painted, self.draw_ranges.runs.clone())
    }

    /// The studio's camera as it first opens: the model from in front, high up and far back.
    pub fn studio_orbit(&self) -> Orbit {
        Orbit {
            target: self.middle,
            rotation: Orbit::rotation_of(0.0, STUDIO_PITCH),
            distance: STUDIO_DISTANCE * self.unit,
            fov: FIELD_OF_VIEW,
        }
    }

    /// The model upright, turned `yaw` about its upright axis, seen from `pitch` above level and
    /// `distance` back (framing units), its middle in the middle.
    pub fn upright_orbit(&self, yaw: f32, pitch: f32, distance: f32) -> Orbit {
        Orbit {
            target: self.middle,
            rotation: Orbit::rotation_of(yaw, pitch),
            distance: distance * self.unit,
            fov: FIELD_OF_VIEW,
        }
    }

    /// The picture of the model as `orbit` sees it at `width` × `height` (RGBA8), on `clear`,
    /// with or without the environment behind it (never the surround's grid).
    pub fn picture_from(
        &mut self,
        gpu: &Gpu,
        orbit: Orbit,
        width: u32,
        height: u32,
        clear: [f64; 4],
        environment: bool,
    ) -> Result<Vec<u8>, GpuError> {
        let kept = (self.orbit, self.grid.take());
        self.orbit = orbit;
        // Temporarily omit the actual viewport backdrop, as submesh_picture
        // does. Recreating its shader, layout and pipeline after every
        // background-free turntable frame would not change the picture.
        let backdrop = if environment { None } else { self.backdrop.take() };
        let picture = self.picture(gpu, width, height, clear);
        self.orbit = kept.0;
        self.grid = kept.1;
        if !environment {
            self.backdrop = backdrop;
        }
        picture
    }

    /// Where `light` stands in the world.
    fn light_world(&self, light: &Light) -> [f32; 3] {
        let m = self.middle;
        let p = light.place;
        [m[0] + p[0] * self.unit, m[1] + p[1] * self.unit, m[2] + p[2] * self.unit]
    }

    /// Light `index` on a `width` × `height` screen seen through `orbit`: its middle and about how
    /// far its cube reaches from it (pixels); none if it is behind the camera.
    pub fn light_on_screen(&self, orbit: &Orbit, index: usize, width: u32, height: u32) -> Option<[f32; 3]> {
        let light = self.lights.get(index)?;
        self.place_on_screen(orbit, light.place, width, height)
    }

    /// A light's `place` (framing units from the model's middle) on a `width` × `height` screen
    /// seen through `orbit`, as [`MeshView::light_on_screen`] gives it.
    pub fn place_on_screen(&self, orbit: &Orbit, place: [f32; 3], width: u32, height: u32) -> Option<[f32; 3]> {
        let at = self.light_world(&Light { place, color: [1.0; 3], intensity: 0.0 });
        let (w, h) = (width.max(1) as f32, height.max(1) as f32);
        let depth = orbit_depth(orbit, at);
        if depth <= orbit.distance * 0.01 {
            return None;
        }
        let m = orbit.view_proj(w / h);
        let clip = transform(m, at);
        if clip[3] <= 0.0 {
            return None;
        }
        let (x, y) = ((clip[0] / clip[3] + 1.0) / 2.0 * w, (1.0 - clip[1] / clip[3]) / 2.0 * h);
        let per_pixel = 2.0 * depth * (orbit.fov_y(w / h) / 2.0).tan() / h;
        Some([x, y, CUBE_SIDE * self.unit * 0.8 / per_pixel])
    }

    /// Moves light `index` by (`dx`, `dy`) pixels (right and down) on a `width` × `height` screen
    /// seen through `orbit`: across the plane facing the camera at the light's depth.
    pub fn move_light(&mut self, orbit: &Orbit, index: usize, dx: f32, dy: f32, width: u32, height: u32) {
        let Some(light) = self.lights.get(index).copied() else { return };
        let place = self.moved_place(orbit, light.place, dx, dy, width, height);
        if let Some(l) = self.lights.get_mut(index) {
            l.place = place;
        }
    }

    /// A light's `place` dragged by (`dx`, `dy`) pixels, as [`MeshView::move_light`] moves it.
    pub fn moved_place(&self, orbit: &Orbit, place: [f32; 3], dx: f32, dy: f32, width: u32, height: u32) -> [f32; 3] {
        let at = self.light_world(&Light { place, color: [1.0; 3], intensity: 0.0 });
        let depth = orbit_depth(orbit, at).max(orbit.distance * 0.05);
        let (w, h) = (width.max(1) as f32, height.max(1) as f32);
        let per_unit = 2.0 * depth * (orbit.fov_y(w / h) / 2.0).tan() / h / self.unit;
        let (right, up) = (orbit.right(), orbit.up());
        let mut out = place;
        for (k, p) in out.iter_mut().enumerate() {
            if let (Some(r), Some(u)) = (right.get(k), up.get(k)) {
                *p += (dx * r - dy * u) * per_unit;
            }
        }
        out
    }

    fn keep_draw_ranges(&mut self) {
        #[cfg(test)]
        let (spans_before, runs_before) = (self.draw_ranges.spans.capacity(), self.draw_ranges.runs.capacity());
        let _rebuilt =
            self.draw_ranges.ensure(self.parts.iter().map(|p| (p.first, p.count)), &self.submeshes, &self.hidden);
        #[cfg(test)]
        {
            self.draw_range_work = DrawRangeWork {
                parts: self.draw_ranges.spans.len(),
                runs: self.draw_ranges.runs.len(),
                spans_before,
                spans_after: self.draw_ranges.spans.capacity(),
                runs_before,
                runs_after: self.draw_ranges.runs.capacity(),
                snapshot_rebuilt: _rebuilt,
                snapshot_source_visits: self.draw_ranges.source_visits,
                ..Default::default()
            };
        }
    }

    fn draw(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        (width, height): (u32, u32),
        clear: [f64; 4],
        studio: Option<Orbit>,
    ) {
        let orbit = studio.unwrap_or(self.orbit);
        let (width, height) = (width.max(1), height.max(1));
        // Only the Studio's cube overlay uses these world-space positions.
        // Ordinary pictures already have their separate camera-space light
        // calculation below; do not build an unused heap array for them.
        let wants_studio_worlds = studio.is_some();
        #[cfg(test)]
        let wants_studio_worlds = wants_studio_worlds || self.former_eager_studio_worlds;
        let light_worlds = wants_studio_worlds
            .then(|| self.lights.iter().take(MOST_LIGHTS).map(|l| self.light_world(l)).collect::<Vec<_>>());
        #[cfg(test)]
        {
            self.studio_world_work = light_worlds.as_ref().map_or((0, 0), |v| (v.len(), usize::from(v.capacity() > 0)));
        }
        // The actual former render-path allocation, retained only for the paired native
        // test. Production uses the exact current visibility's flattened snapshot.
        #[cfg(test)]
        let former_shown = self.former_draw_ranges.then(|| {
            let shown: Vec<Vec<std::ops::Range<u32>>> = (0..self.parts.len()).map(|i| self.shown_ranges(i)).collect();
            self.draw_range_work = DrawRangeWork {
                parts: shown.len(),
                runs: shown.iter().map(Vec::len).sum(),
                former_outer_capacity: shown.capacity(),
                former_inner_owners: shown.iter().filter(|r| r.capacity() > 0).count(),
                former_inner_capacity: shown.iter().map(Vec::capacity).sum(),
                ..Default::default()
            };
            shown
        });
        #[cfg(not(test))]
        self.keep_draw_ranges();
        #[cfg(test)]
        if former_shown.is_none() {
            self.keep_draw_ranges();
        }
        let samples = self.samples;
        let found = self.attachments.iter().position(|a| a.size == (width, height));
        let at = if let Some(at) = found {
            #[cfg(not(test))]
            let promote = true;
            #[cfg(test)]
            let promote = !self.former_attachment_fifo;
            if promote {
                // A real hit is now the most recently used size. Alternate
                // captures should not evict a viewport which just drew.
                // Keep the same two-entry budget and the very same views.
                let Some(recent) = self.attachments.get_mut(at..) else { return };
                recent.rotate_left(1);
                self.attachments.len() - 1
            } else {
                at
            }
        } else {
            if self.attachments.len() >= 2 {
                self.attachments.remove(0);
            }
            self.attachments.push(Attachments::new(gpu, (width, height), self.format, samples));
            #[cfg(test)]
            {
                self.attachment_creations += 1;
            }
            self.attachments.len() - 1
        };
        let Some(attached) = self.attachments.get(at) else { return };
        let aspect = width as f32 / height as f32;
        #[cfg(not(test))]
        let camera = DrawCamera::new(orbit, aspect);
        #[cfg(test)]
        let former = self.former_repeated_camera_matrices;
        #[cfg(test)]
        let camera = if former { DrawCamera::former(orbit, aspect) } else { DrawCamera::new(orbit, aspect) };
        #[cfg(test)]
        let camera_work = std::cell::Cell::new(if former { (2, 2, 1) } else { (1, 1, 1) });
        let overlay_matrix = |_orbit: Orbit| {
            #[cfg(test)]
            if former {
                let (views, factors, products) = camera_work.get();
                camera_work.set((views + 1, factors + 1, products + 1));
                return _orbit.view_proj(aspect);
            }
            camera.view_proj
        };
        let view = camera.view;
        // the lights stand about the model, seen as from the studio's camera (itself, in the studio)
        let turn = studio.map_or(self.light_turn, |o| o.rotation);
        let back = [-turn[0], -turn[1], -turn[2], turn[3]];
        let middle = transform(view, self.middle);
        let mut lights = [[0.0; 4]; MOST_LIGHTS];
        let mut radiances = [[0.0; 4]; MOST_LIGHTS];
        let shown = self.lights.len().min(MOST_LIGHTS);
        for (k, light) in self.lights.iter().enumerate() {
            let radiance = light.intensity.clamp(0.0, 1.0).powi(4) * 50.0;
            if let (Some(l), Some(r)) = (lights.get_mut(k), radiances.get_mut(k)) {
                let [x, y, z] = rotate_by(back, light.place.map(|p| p * self.unit));
                *l = [middle[0] + x, middle[1] + y, middle[2] + z, 1.0];
                *r = [light.color[0] * radiance, light.color[1] * radiance, light.color[2] * radiance, 0.0];
            }
        }
        let uniform = ViewUniform {
            view_proj: camera.view_proj,
            view,
            lights,
            radiances,
            sh: self.lighting.sh,
            params: [self.exposure, (CUBE_LEVELS - 1) as f32, width as f32, height as f32],
            projection: camera.backdrop_projection,
            convert: self.convert.map_or([[0.0; 4]; 3], |m| m.map(|r| [r[0], r[1], r[2], 1.0])),
            counts: [shown as f32, 0.0, 0.0, 0.0],
            turn: {
                let [x, y, z] = environment_turn_rows(turn);
                [[x[0], y[0], z[0], 0.0], [x[1], y[1], z[1], 0.0], [x[2], y[2], z[2], 0.0]]
            },
        };
        gpu.queue.write_buffer(&self.view_buffer, 0, bytemuck::bytes_of(&uniform));
        // the surround's grid where no environment shows
        let grid = match (self.backdrop.is_none(), self.grid) {
            (true, Some(g)) => {
                let format = self.format;
                let draw = self.grid_draw.get_or_insert_with(|| GridDraw::new(gpu, format, samples));
                let srgb = if format.is_srgb() { 1.0 } else { 0.0 };
                let u = GridUniform {
                    v0: [g.spacing, g.origin[0], g.origin[1], g.width],
                    v1: [g.color[0], g.color[1], g.color[2], srgb],
                    v2: [clear[0] as f32, clear[1] as f32, clear[2] as f32, g.top],
                };
                gpu.queue.write_buffer(&draw.buffer, 0, bytemuck::bytes_of(&u));
                Some(&*draw)
            }
            _ => None,
        };
        // the studio's floor and lights, with the camera it is seen through
        let studio_draw = match studio {
            Some(o) => {
                let format = self.format;
                let mut cubes = [[0.0; 4]; MOST_LIGHTS];
                let mut colors = [[0.0; 4]; MOST_LIGHTS];
                for (k, (light, w)) in self.lights.iter().zip(light_worlds.as_deref().unwrap_or_default()).enumerate() {
                    if let (Some(c), Some(col)) = (cubes.get_mut(k), colors.get_mut(k)) {
                        *c = [w[0], w[1], w[2], CUBE_SIDE * self.unit];
                        let s = light.color.map(linear_to_srgb);
                        *col = [s[0], s[1], s[2], 1.0];
                    }
                }
                let u = StudioUniform {
                    view_proj: overlay_matrix(o),
                    floor: [self.floor, FLOOR_RADIUS * self.unit, FLOOR_CELL * self.unit, 0.0],
                    cubes,
                    colors,
                    target: [if format.is_srgb() { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
                };
                let draw = self.studio_draw.get_or_insert_with(|| StudioDraw::new(gpu, format, samples));
                gpu.queue.write_buffer(&draw.buffer, 0, bytemuck::bytes_of(&u));
                Some(&*draw)
            }
            None => None,
        };
        // the selection over its part, not in the studio
        let selection_draw = match self.selection.as_ref().filter(|_| studio.is_none()) {
            Some(shown) => {
                let format = self.format;
                let draw = self.selection_draw.get_or_insert_with(|| SelectionDraw::new(gpu, format, samples));
                let (pipeline, bind) = draw.bind(gpu, shown, overlay_matrix(orbit));
                Some((pipeline, bind, shown.part))
            }
            None => {
                // No overlay this draw. A changed or released selection
                // must not keep its previous mask alive through our cache,
                // including when viewing the Studio.
                if let Some(draw) = self.selection_draw.as_mut() {
                    draw.keep_only_mask(self.selection.as_ref().map(|s| &s.mask));
                }
                None
            }
        };
        #[cfg(test)]
        {
            self.camera_matrix_work = camera_work.get();
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mesh"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                // (the samples averaged into the target as the pass ends, and gone)
                view: attached.samples.as_ref().unwrap_or(target),
                depth_slice: None,
                resolve_target: attached.samples.as_ref().map(|_| target),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r: clear[0], g: clear[1], b: clear[2], a: clear[3] }),
                    store: if attached.samples.is_some() { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store },
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &attached.depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if let Some(draw) = grid {
            pass.set_pipeline(&draw.pipeline);
            pass.set_bind_group(0, &draw.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        pass.set_bind_group(0, &self.view_bind, &[]);
        if let Some(backdrop) = &self.backdrop {
            pass.set_pipeline(backdrop);
            pass.draw(0..3, 0..1);
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        let ranges = &self.draw_ranges;
        #[cfg(not(test))]
        let part_runs = |part| ranges.part(part);
        #[cfg(test)]
        let part_runs = |part| {
            former_shown
                .as_ref()
                .map_or_else(|| ranges.part(part), |shown| shown.get(part).map(Vec::as_slice).unwrap_or_default())
        };
        for (i, p) in self.parts.iter().enumerate() {
            pass.set_bind_group(1, &p.bind, &[]);
            for range in part_runs(i) {
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }
        if let Some((pipeline, bind, part)) = selection_draw {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind, &[]);
            for range in part_runs(part) {
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }
        if let Some(draw) = studio_draw {
            pass.set_bind_group(0, &draw.bind, &[]);
            pass.set_pipeline(&draw.floor);
            pass.draw(0..6, 0..1);
            pass.set_pipeline(&draw.cubes);
            pass.draw(0..36, 0..shown as u32);
        }
    }
}

/// The parts of run `range` outside all of `runs` (runs that lie inside it or apart from it).
fn without(range: std::ops::Range<u32>, runs: &[std::ops::Range<u32>]) -> Vec<std::ops::Range<u32>> {
    let mut sorted: Vec<&std::ops::Range<u32>> =
        runs.iter().filter(|r| r.start < range.end && r.end > range.start).collect();
    sorted.sort_by_key(|r| r.start);
    let (mut out, mut at) = (Vec::new(), range.start);
    for r in sorted {
        if r.start > at {
            out.push(at..r.start);
        }
        at = at.max(r.end);
    }
    if at < range.end {
        out.push(at..range.end);
    }
    out
}

/// Subtract only the verified, nonempty, ordered disjoint index runs
/// where each editable run lies within exactly one visible run. The
/// monotonic cursor visits at most one next-run boundary per visible
/// range plus one visit per consumed editable range. Preserve each
/// resulting run's ordering and original visible boundary; never merge.
fn subtract_contained_runs(
    shown: &[std::ops::Range<u32>],
    painted: &[std::ops::Range<u32>],
) -> Option<Vec<std::ops::Range<u32>>> {
    let ordered = |runs: &[std::ops::Range<u32>]| {
        runs.iter().all(|r| r.start < r.end)
            && runs.iter().zip(runs.iter().skip(1)).all(|(left, right)| left.end <= right.start)
    };
    if !ordered(shown) || !ordered(painted) {
        return None;
    }
    let (mut out, mut next) = (Vec::new(), 0);
    for visible in shown {
        let mut at = visible.start;
        while let Some(run) = painted.get(next) {
            if run.start >= visible.end {
                break;
            }
            if run.start < visible.start || run.end > visible.end {
                return None;
            }
            if at < run.start {
                out.push(at..run.start);
            }
            at = run.end;
            next += 1;
        }
        if at < visible.end {
            out.push(at..visible.end);
        }
    }
    (next == painted.len()).then_some(out)
}

/// Keep the original per-visible-run calculation for any unverified
/// range topology (including unusual ordering and overlaps).
fn hiding_ranges(shown: &[std::ops::Range<u32>], painted: &[std::ops::Range<u32>]) -> Vec<std::ops::Range<u32>> {
    subtract_contained_runs(shown, painted)
        .unwrap_or_else(|| shown.iter().cloned().flat_map(|r| without(r, painted)).collect())
}

/// The selection as it shows on a model: its coverage in part `part`'s texture, a byte a texel,
/// and how it looks.
#[derive(Clone, Debug)]
pub struct ShownSelection {
    pub mask: wgpu::TextureView,
    pub part: usize,
    pub look: SelectionLook,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SelectionUniform {
    view_proj: [[f32; 4]; 4],
    /// The bands' period and drift in pixels, their coverage, and 0 for bands or 1 for a colour.
    look: [f32; 4],
    /// The colour (sRGB), how much of it covers what's selected, 1 when the target encodes sRGB.
    colour: [f32; 4],
}

/// What draws the selection over its part of the model.
struct SelectionDraw {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    buffer: wgpu::Buffer,
    sampler: wgpu::Sampler,
    srgb: f32,
    /// Only the exact currently shown mask view and its immutable bindings.
    /// The mask's pixels and the uniform buffer may be updated in place.
    bound_mask: Option<(wgpu::TextureView, wgpu::BindGroup)>,
    #[cfg(test)]
    bind_creations: usize,
}

impl SelectionDraw {
    fn new(gpu: &Gpu, format: wgpu::TextureFormat, samples: u32) -> SelectionDraw {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("selection on the model"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/mesh_selection.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("selection on the model"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("selection on the model"),
            size: std::mem::size_of::<SelectionUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("selection on the model"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("selection on the model"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_over"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<VertexGpu>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: multisample(samples),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_over"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let srgb = if format.is_srgb() { 1.0 } else { 0.0 };
        SelectionDraw {
            pipeline,
            layout,
            buffer,
            sampler,
            srgb,
            bound_mask: None,
            #[cfg(test)]
            bind_creations: 0,
        }
    }

    /// Drop a different mask even when this frame does not draw the overlay.
    fn keep_only_mask(&mut self, mask: Option<&wgpu::TextureView>) {
        if self.bound_mask.as_ref().is_some_and(|(old, _)| Some(old) != mask) {
            self.bound_mask = None;
        }
    }

    /// `shown`'s bindings, seen through `view_proj`.
    fn bind(
        &mut self,
        gpu: &Gpu,
        shown: &ShownSelection,
        view_proj: [[f32; 4]; 4],
    ) -> (&wgpu::RenderPipeline, &wgpu::BindGroup) {
        // a tint can't multiply over the model here: a half cover stands in for it
        let (look, colour) = match shown.look {
            SelectionLook::Stripes(s) => ([s.period, s.drift, s.coverage, 0.0], [0.0; 3]),
            SelectionLook::Tint(c) => ([1.0, 0.0, 0.5, 1.0], c),
            SelectionLook::Fill(c) => ([1.0, 0.0, 1.0, 1.0], c),
        };
        let u = SelectionUniform { view_proj, look, colour: [colour[0], colour[1], colour[2], self.srgb] };
        gpu.queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(&u));
        self.keep_only_mask(Some(&shown.mask));
        let layout = &self.layout;
        let buffer = &self.buffer;
        let sampler = &self.sampler;
        #[cfg(test)]
        let creations = &mut self.bind_creations;
        let retained = self.bound_mask.get_or_insert_with(|| {
            let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("selection on the model"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&shown.mask) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
                ],
            });
            #[cfg(test)]
            {
                *creations += 1;
            }
            (shown.mask.clone(), bind)
        });
        (&self.pipeline, &retained.1)
    }
}

/// A part's bindings: its albedo, the sampler, its uniform, and its roughness and metalness maps.
fn part_bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    views: &[wgpu::TextureView; 5],
    uniform: &wgpu::Buffer,
) -> wgpu::BindGroup {
    let [albedo, roughness, metallic, normal, occlusion] = views;
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("mesh part"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(albedo) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
            wgpu::BindGroupEntry { binding: 2, resource: uniform.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(roughness) },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(metallic) },
            wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(normal) },
            wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(occlusion) },
        ],
    })
}

/// A part's channel map at `binding`, sampled as its albedo is.
fn map_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

/// How far in front of the camera `at` is, along its view.
fn orbit_depth(orbit: &Orbit, at: [f32; 3]) -> f32 {
    let eye = orbit.eye();
    let t = orbit.target;
    let forward = [t[0] - eye[0], t[1] - eye[1], t[2] - eye[2]];
    let length = (forward[0] * forward[0] + forward[1] * forward[1] + forward[2] * forward[2]).sqrt().max(1e-9);
    ((at[0] - eye[0]) * forward[0] + (at[1] - eye[1]) * forward[1] + (at[2] - eye[2]) * forward[2]) / length
}

/// A linear-light value as sRGB.
fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

impl MeshView {
    /// Carries `stroke` (premultiplied, drawn on a `width` × `height` screen, inside `bounds`) onto
    /// part `part` as the camera sees it, into `target` (the part's texture, its size square, the
    /// stroke format): each texel takes the stroke where its surface lands on the screen, if no
    /// other surface is nearer there. Returns the texels it can have reached.
    #[allow(clippy::too_many_arguments)]
    pub fn project_stroke(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        stroke: &wgpu::TextureView,
        bounds: IRect,
        width: u32,
        height: u32,
        target: &wgpu::TextureView,
    ) -> IRect {
        self.carry_whole(gpu, encoder, part, stroke, bounds, (width, height), target, Carried::Stroke)
    }

    /// Draws a layer of part `part` (`layer`: its texture, premultiplied) as the camera sees it into
    /// `target` (a `width` × `height` RGBA8 texture), clear where it doesn't show: where a stroke
    /// changing what's under it is drawn, to be carried back with [`MeshView::carry_stroke`].
    #[allow(clippy::too_many_arguments)]
    pub fn draw_seen(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        layer: &wgpu::TextureView,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) {
        let (width, height) = (width.max(1), height.max(1));
        let view_proj = self.orbit.view_proj(width as f32 / height as f32);
        let (painted, shown) = self.projection_ranges(part);
        // what hides it: every shown surface that isn't it, in the same order
        #[cfg(test)]
        let former = self.former_seen_hiding_ranges;
        #[cfg(not(test))]
        let former = false;
        let hiding = if former {
            shown.iter().cloned().flat_map(|r| without(r, &painted)).collect()
        } else {
            hiding_ranges(&shown, &painted)
        };
        let depth_view = self.seen_depth(gpu, width, height, !gpu.is_lost() && gpu.errors() == 0);
        let projector = self.projector.get_or_insert_with(|| Projector::new(gpu));
        gpu.queue.write_buffer(
            &projector.uniform,
            0,
            bytemuck::bytes_of(&ProjectUniform {
                view_proj,
                screen: [width as f32, height as f32, 0.0, 0.0],
                eye: [0.0; 4],
                picture: [[0.0; 4]; 2],
            }),
        );
        let bind = projector.bind(gpu, layer, None);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("seen layer"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &bind, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_pipeline(&projector.seen_hiding_pipeline);
        for range in hiding {
            pass.draw_indexed(range, 0, 0..1);
        }
        pass.set_pipeline(&projector.seen_pipeline);
        for range in painted {
            pass.draw_indexed(range, 0, 0..1);
        }
    }

    /// Seen and screen-distance passes have identical single-sample depth
    /// attachments. Both clear depth before any draw and discard it at
    /// the end. The stored distance colour texture/receipt is independent;
    /// leave it, the screen's extent and its owner entirely alone. If
    /// no exact warm depth exists, create the same temporary view as before.
    fn seen_depth(&mut self, gpu: &Gpu, width: u32, height: u32, device_healthy: bool) -> wgpu::TextureView {
        #[cfg(test)]
        let former = self.former_eager_seen_depth;
        #[cfg(not(test))]
        let former = false;
        if !former
            && device_healthy
            && let Some((_, _, depth)) = self.projector.as_ref().and_then(|p| p.screen.as_ref())
            && depth.texture().width() == width
            && depth.texture().height() == height
        {
            #[cfg(test)]
            {
                self.seen_depth_work.1 += 1;
            }
            // Retain the handle for this encoded pass, not another
            // GPU texture or any prior depth contents.
            return depth.clone();
        }
        #[cfg(test)]
        {
            self.seen_depth_work.0 += 1;
        }
        let depth = gpu.texture(&wgpu::TextureDescriptor {
            label: Some("seen depth"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        depth.create_view(&wgpu::TextureViewDescriptor::default())
    }

    /// Carries a stroke being drawn on the screen (as `carry` tells it) onto its part as the
    /// camera sees it, into `target` (the part's stroke texture, its size square), as
    /// [`MeshView::project_stroke`] does; or a layer as seen on the screen (drawn there by
    /// [`MeshView::draw_seen`] and changed since), the texels where it changed marked to take the
    /// layer's place. Where only the stroke has changed since it was last carried, only the texels
    /// under what changed are carried again, the rest of `target` left as it was, which must be as
    /// that carry left it. Returns the parts of the texture carried again, none meeting another;
    /// see [`MeshView::carried_parts`] for all the stroke has reached.
    pub fn carry_stroke(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        carry: &StrokeCarry<'_>,
        target: &wgpu::TextureView,
    ) -> Vec<IRect> {
        self.carry_stroke_checked(gpu, encoder, carry, target).map_or_else(Vec::new, |p| p.parts)
    }

    /// Same actual projection, with encoding admission and the
    /// distinction between a true no-op and a failed production.
    /// The caller must still prove the external submission before
    /// consuming the tentative carried tiles.
    pub fn carry_stroke_checked(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        carry: &StrokeCarry<'_>,
        target: &wgpu::TextureView,
    ) -> Option<ProjectedCarry> {
        let shared = self.carry_stroke_checked_shared(gpu, encoder, carry, target)?;
        let parts = Arc::try_unwrap(shared.parts).unwrap_or_else(|p| (*p).clone());
        Some(ProjectedCarry { parts, drew: shared.drew })
    }

    /// The exact same checked encoder, retaining shared ownership of
    /// changed and cumulative region receipts without changing the
    /// existing Vec-returning API.
    pub fn carry_stroke_checked_shared(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        carry: &StrokeCarry<'_>,
        target: &wgpu::TextureView,
    ) -> Option<SharedProjectedCarry> {
        let size = (carry.size.0.max(1), carry.size.1.max(1));
        let carried = carry.was.map_or(Carried::Stroke, Carried::Laid);
        let part = carry.part;
        let landing = self.stroke_landing(part, size);
        let before = self.carried.take().filter(|_| carry.fresh.is_some());
        if self.carries_whole {
            let reach =
                self.carry_whole_checked(gpu, encoder, part, carry.stroke, carry.bounds, size, target, carried)?;
            let mut squares = self.no_squares();
            self.mark_squares(&mut squares, reach);
            // The whole reference returns the conservative geometry
            // rectangle; its cumulative region still comes from the
            // tile-rounded bitset, not from that different rectangle.
            self.carried = Some(CarriedLanding { landing, squares, regions: OnceLock::new() });
            let parts = share_regions(if reach.is_empty() { Vec::new() } else { vec![reach] });
            return Some(SharedProjectedCarry { parts, drew: true });
        }
        #[cfg(test)]
        let former = self.former_cumulative_region_recompute;
        #[cfg(not(test))]
        let former = false;
        let (again, all, afresh, retained) = match (carry.fresh, before) {
            (Some(fresh), Some(CarriedLanding { landing: was, squares: reached, regions })) if was == landing => {
                let again = self.squares_under(&landing, fresh);
                let all: Vec<_> = reached.iter().zip(&again).map(|(a, b)| a | b).collect();
                // Only identical cumulative bits at the same exact
                // landing can reuse an already materialized footprint.
                let retained = (!former && all == reached).then_some(regions);
                (again, all, false, retained)
            }
            // a stroke's first time; or the model has turned under it, say: all of it as it lands
            // now, and gone from where it did
            (_, before) => {
                let mut all = self.squares_under(&landing, carry.bounds);
                if let Some(old) = before.filter(|old| old.landing.part == part) {
                    all.iter_mut().zip(&old.squares).for_each(|(a, b)| *a |= b);
                }
                (all.clone(), all, true, None)
            }
        };
        let same = !former && again == all;
        let parts = if same {
            retained
                .as_ref()
                .and_then(OnceLock::get)
                .cloned()
                .unwrap_or_else(|| share_regions(self.square_parts(&again)))
        } else {
            share_regions(self.square_parts(&again))
        };
        let drew = afresh || !parts.is_empty();
        if drew {
            let only = Only { parts: &parts, afresh };
            if !self.project_into(gpu, encoder, part, carry.stroke, size, target, carried, Some(only)) {
                return None;
            }
        }
        let regions = retained.unwrap_or_default();
        if same && regions.get().is_none() {
            let _ = regions.set(parts.clone());
        }
        self.carried = Some(CarriedLanding { landing, squares: all, regions });
        Some(SharedProjectedCarry { parts, drew })
    }

    fn stroke_landing(&mut self, part: usize, size: (u32, u32)) -> Landing {
        let size = (size.0.max(1), size.1.max(1));
        let view_proj = self.orbit.view_proj(size.0 as f32 / size.1 as f32);
        let (painted, shown) = self.projection_ranges(part);
        Landing { view_proj, size, part, painted, shown, through: self.paint_through, within: self.within.clone() }
    }

    /// Whether the completed projection still belongs to this exact
    /// current landing. A changed landing must be carried again before
    /// any linked material consumes its Color coverage.
    pub fn carried_matches_landing(&mut self, part: usize, size: (u32, u32)) -> bool {
        let landing = self.stroke_landing(part, size);
        self.carried.as_ref().is_some_and(|was| was.landing == landing)
    }

    /// A failed external producer must retire the tentative reached
    /// tiles. Its next carry starts from all current screen paint.
    pub fn invalidate_carried_stroke(&mut self) {
        self.carried = None;
    }

    /// The parts of its texture the stroke being carried on has reached so far, none meeting
    /// another (see [`MeshView::carry_stroke`]).
    pub fn carried_parts(&self) -> Vec<IRect> {
        (*self.carried_parts_shared()).clone()
    }

    /// Reuse the exact cumulative footprint for multiple consumers of the
    /// same accepted producer. The caller proves the producer before using
    /// these rectangles; invalidating carried state also retires its cache.
    pub fn carried_parts_shared(&self) -> Arc<Vec<IRect>> {
        let Some(carried) = self.carried.as_ref() else { return share_regions(Vec::new()) };
        let build = || {
            #[cfg(test)]
            self.cumulative_region_builds.set(self.cumulative_region_builds.get() + 1);
            share_regions(self.square_parts(&carried.squares))
        };
        #[cfg(test)]
        if self.former_cumulative_region_recompute {
            return build();
        }
        carried.regions.get_or_init(build).clone()
    }

    /// Carries strokes on whole each time and makes an albedo's levels all again (`on`), as before
    /// they were only where something changed: for tests comparing the two.
    #[doc(hidden)]
    pub fn carry_whole_each_time(&mut self, on: bool) {
        self.carries_whole = on;
    }

    /// The texels drawn as strokes and their materials were carried onto textures and as albedos'
    /// levels were made, all told: for tests of how much of a texture a change draws again.
    #[doc(hidden)]
    pub fn texels_drawn(&self) -> u64 {
        self.texels_drawn
    }

    /// The texels of `drawn` (none: all of a texture) drawn once more.
    fn count_drawn(&mut self, drawn: Option<&[IRect]>) {
        let side = u64::from(self.texture_size);
        let texels = drawn.map_or(side * side, |parts| parts.iter().map(|part| part.area()).sum());
        self.texels_drawn = self.texels_drawn.saturating_add(texels);
    }

    /// Carries `stroke` onto all of part `part` (see [`MeshView::project_into`]). Returns the
    /// texels it can have reached.
    #[allow(clippy::too_many_arguments)]
    fn carry_whole(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        stroke: &wgpu::TextureView,
        bounds: IRect,
        size: (u32, u32),
        target: &wgpu::TextureView,
        carried: Carried<'_>,
    ) -> IRect {
        self.carry_whole_checked(gpu, encoder, part, stroke, bounds, size, target, carried).unwrap_or(IRect::EMPTY)
    }

    /// A genuinely empty projection is different from an unavailable
    /// producer. Only callers that need the reached rectangle do this
    /// conservative CPU traversal after the common encoding.
    #[allow(clippy::too_many_arguments)]
    fn carry_whole_checked(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        stroke: &wgpu::TextureView,
        bounds: IRect,
        (width, height): (u32, u32),
        target: &wgpu::TextureView,
        carried: Carried<'_>,
    ) -> Option<IRect> {
        let (width, height) = (width.max(1), height.max(1));
        if !self.project_into(gpu, encoder, part, stroke, (width, height), target, carried, None) {
            return None;
        }
        let reach = self.reach(part, self.orbit.view_proj(width as f32 / height as f32), bounds, width, height);
        if reach.is_empty() {
            return Some(reach);
        }
        let grown = IRect::new(reach.x0 - DILATE, reach.y0 - DILATE, reach.x1 + DILATE, reach.y1 + DILATE);
        Some(grown.intersect(IRect::from_size(self.texture_size, self.texture_size)))
    }

    /// No squares of a texture marked (see [`carry_tiles`]).
    fn no_squares(&self) -> Vec<u32> {
        let (_, across) = carry_tiles(self.texture_size);
        vec![0; (across * across).div_ceil(32) as usize]
    }

    /// Marks the squares of a texture `area` (texels) lies in.
    fn mark_squares(&self, squares: &mut [u32], area: IRect) {
        let (tile, across) = carry_tiles(self.texture_size);
        let area = area.intersect(IRect::from_size(self.texture_size, self.texture_size));
        if area.is_empty() {
            return;
        }
        let at = |v: i32| v.max(0) as u32 / tile;
        for y in at(area.y0)..=at(area.y1 - 1) {
            for x in at(area.x0)..=at(area.x1 - 1) {
                let t = y * across + x;
                if let Some(word) = squares.get_mut((t / 32) as usize) {
                    *word |= 1 << (t % 32);
                }
            }
        }
    }

    /// The squares marked, as few parts of the texture as is worth it, none meeting another.
    fn square_parts(&self, squares: &[u32]) -> Vec<IRect> {
        let (tile, across) = carry_tiles(self.texture_size);
        let spare = 2 * u64::from(tile) * u64::from(tile);
        apart(self.tile_rectangles(squares, across, tile), spare, CARRY_PARTS)
    }

    fn tile_rectangles(&self, words: &[u32], across: u32, tile: u32) -> Vec<IRect> {
        // The former route is compiled only into the paired actual-GPU fixture.
        #[cfg(test)]
        if self.former_tile_rects {
            return former_tile_rects(words, across, tile, self.texture_size);
        }
        tile_rects(words, across, tile, self.texture_size)
    }

    /// The squares of the texture that what lies within `area` of the screen lands in, as
    /// `landing` has it: each triangle that takes strokes cut to `area` on the screen, the texels
    /// what is left of it covers and those strokes are grown into past them.
    fn squares_under(&mut self, landing: &Landing, area: IRect) -> Vec<u32> {
        let mut squares = self.no_squares();
        if area.is_empty() {
            return squares;
        }
        if self.on_screen.as_ref().is_none_or(|(seen, _)| *seen != landing.view_proj) {
            let clip = self.positions.iter().map(|p| transform(landing.view_proj, *p)).collect();
            self.on_screen = Some((landing.view_proj, clip));
        }
        let Some((_, clip)) = &self.on_screen else { return squares };
        let side = self.texture_size as f32;
        let (width, height) = (landing.size.0 as f32, landing.size.1 as f32);
        let across = |x: f32| x / width * 2.0 - 1.0;
        let up = |y: f32| 1.0 - y / height * 2.0;
        let (left, right) = (across(area.x0 as f32 - CARRY_ROUND), across(area.x1 as f32 + CARRY_ROUND));
        let (low, high) = (up(area.y1 as f32 + CARRY_ROUND), up(area.y0 as f32 - CARRY_ROUND));
        // how far inside each edge of the area a point is, and in front of the camera
        let inside = |c: &[f32; 4]| {
            let [x, y, _, w] = *c;
            [x - left * w, right * w - x, y - low * w, high * w - y, w - 1e-6]
        };
        let corner = |i: u32| Some(Corner { inside: inside(clip.get(i as usize)?), uv: *self.uvs.get(i as usize)? });
        let mut scratch = CornerClip::default();
        #[cfg(test)]
        let mut work = CornerClipWork::default();
        for range in &landing.painted {
            let run = (range.start / 3) as usize..(range.end / 3) as usize;
            for t in self.triangles.get(run).unwrap_or(&[]) {
                let [Some(a), Some(b), Some(c)] = t.map(corner) else { continue };
                let edges = || a.inside.iter().zip(&b.inside).zip(&c.inside);
                if edges().any(|((a, b), c)| *a < 0.0 && *b < 0.0 && *c < 0.0) {
                    continue;
                }
                let whole = edges().all(|((a, b), c)| *a >= 0.0 && *b >= 0.0 && *c >= 0.0);
                let triangle = [a, b, c];
                #[cfg(test)]
                {
                    work.whole += usize::from(whole);
                    work.partial += usize::from(!whole);
                }
                #[cfg(not(test))]
                let reached = scratch.reached(triangle, whole, side);
                #[cfg(test)]
                let reached = if self.former_corner_clip {
                    // The actual former allocation and clipping route.
                    let cut = if whole { triangle.to_vec() } else { cut_to(triangle.to_vec()) };
                    work.former_fresh_vecs += if whole { 1 } else { 6 };
                    corner_bounds(&cut, side)
                } else {
                    scratch.reached(triangle, whole, side)
                };
                if !reached.is_empty() {
                    let grown = |v: i32, by: i32| v.saturating_add(by);
                    let area = IRect::new(
                        grown(reached.x0, -DILATE),
                        grown(reached.y0, -DILATE),
                        grown(reached.x1, DILATE),
                        grown(reached.y1, DILATE),
                    );
                    self.mark_squares(&mut squares, area);
                }
            }
        }
        #[cfg(test)]
        {
            self.corner_clip_work.whole += work.whole;
            self.corner_clip_work.partial += work.partial;
            self.corner_clip_work.former_fresh_vecs += work.former_fresh_vecs;
            self.corner_clip_work.scratch_growth += scratch.growth;
        }
        squares
    }

    /// Carries `picture` (premultiplied), placed on a `width` × `height` screen by `to_picture`
    /// (its pixels from the window's: x then y, a·x + b·y + c), onto part `part` as
    /// [`MeshView::project_stroke`] carries a stroke. Returns the texels it can have reached.
    #[allow(clippy::too_many_arguments)]
    pub fn project_picture(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        picture: &wgpu::TextureView,
        to_picture: [[f32; 3]; 2],
        width: u32,
        height: u32,
        target: &wgpu::TextureView,
    ) -> IRect {
        self.project_picture_checked(gpu, encoder, part, picture, to_picture, width, height, target)
            .unwrap_or(IRect::EMPTY)
    }

    /// Encodes a whole picture projection and also returns its
    /// conservative geometry reach for callers that need that rectangle.
    /// Its caller still owns the submission and proof.
    #[allow(clippy::too_many_arguments)]
    pub fn project_picture_checked(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        picture: &wgpu::TextureView,
        to_picture: [[f32; 3]; 2],
        width: u32,
        height: u32,
        target: &wgpu::TextureView,
    ) -> Option<IRect> {
        let bounds = IRect::from_size(width, height);
        self.carry_whole_checked(
            gpu,
            encoder,
            part,
            picture,
            bounds,
            (width, height),
            target,
            Carried::Picture(to_picture),
        )
    }

    /// The same checked whole picture encoding without calculating a
    /// discarded CPU geometry rectangle. Placement intentionally dirties
    /// the whole target; an empty/offscreen picture still requires its
    /// actual encoded clear and the caller's own submission proof.
    #[allow(clippy::too_many_arguments)]
    pub fn encode_picture_checked(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        picture: &wgpu::TextureView,
        to_picture: [[f32; 3]; 2],
        width: u32,
        height: u32,
        target: &wgpu::TextureView,
    ) -> bool {
        self.project_into(gpu, encoder, part, picture, (width, height), target, Carried::Picture(to_picture), None)
    }

    /// Carries `coverage` (a byte a pixel of a `width` × `height` screen, rows top to bottom) onto
    /// part `part` as [`MeshView::project_stroke`] carries a stroke, surfaces turned away taking as
    /// much as any: a byte for each texel of its texture, its size square. Waits for the GPU.
    pub fn project_coverage(
        &mut self,
        gpu: &Gpu,
        part: usize,
        coverage: &[u8],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, GpuError> {
        let (width, height) = (width.max(1), height.max(1));
        let side = self.texture_size;
        // A failed projection is not a successful empty selection.
        // Refuse invalid owners and incomplete source bytes before
        // allocating or changing any retained projection receipt.
        if self.parts.get(part).is_none() || side == 0 {
            return Err(GpuError::Failed("no texture set for projected coverage".into()));
        }
        let maximum = gpu.max_texture_size();
        if width > maximum || height > maximum {
            return Err(GpuError::TooLarge(width, height, maximum));
        }
        if side > maximum {
            return Err(GpuError::TooLarge(side, side, maximum));
        }
        if usize::try_from(u64::from(width) * u64::from(height)).ok() != Some(coverage.len()) {
            return Err(GpuError::Failed("projected coverage has the wrong size".into()));
        }
        let had_projector = self.projector.is_some();
        let had_island = self.projector.as_ref().and_then(|p| p.islands.get(part)).is_some_and(Option::is_some);
        let make = |label, format, usage, w, h| {
            gpu.texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        let source = make("screen coverage", wgpu::TextureFormat::R8Unorm, usage, width, height);
        gpu.write_texture(
            source.as_image_copy(),
            coverage,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width), rows_per_image: None },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        let target = make("projected coverage", COVERAGE, usage, side, side);
        let (source_view, target_view) =
            (source.create_view(&Default::default()), target.create_view(&Default::default()));
        let mut encoder =
            gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("project coverage") });
        if !self.project_into(
            gpu,
            &mut encoder,
            part,
            &source_view,
            (width, height),
            &target_view,
            Carried::Coverage,
            None,
        ) {
            self.abandon_coverage_projection(part, had_projector, had_island);
            return Err(GpuError::Failed("could not project coverage".into()));
        }
        // The coverage copy's proof must also certify the projection
        // itself. A later successful copy of an unrendered mask is not
        // permission to change the user's selection.
        match read_rendered_texture(gpu, &target, side, side, encoder) {
            Ok(rgba) => {
                // The synchronous same-command readback has independently
                // proved these exact draws, including the distance and
                // any new island. No future callback is needed for them.
                if let Some(p) = self.projector.as_mut() {
                    p.seen_proof = Some(GeometryProof::Proven);
                    if let Some(Some(island)) = p.islands.get_mut(part) {
                        island.proof = Some(GeometryProof::Proven);
                    }
                }
                Ok(rgba.as_chunks::<4>().0.iter().map(|px| px[0]).collect())
            }
            Err(e) => {
                self.abandon_coverage_projection(part, had_projector, had_island);
                Err(e)
            }
        }
    }

    /// The failed coverage command may have been dropped altogether.
    /// Do not certify a newly constructed projector, its screen
    /// distance or a first island drawn by it. Already proved immutable
    /// island views and their bindings are independent; a previously
    /// unproved island still has to prove or redraw itself on next use.
    fn abandon_coverage_projection(&mut self, part: usize, had_projector: bool, had_island: bool) {
        if !had_projector {
            // Its own white/selection resources were also new and
            // have not yet been used by any proven draw.
            self.projector = None;
            return;
        }
        if let Some(p) = self.projector.as_mut() {
            p.seen = None;
            p.seen_proof = None;
            if !had_island && let Some(island) = p.islands.get_mut(part) {
                *island = None;
            }
        }
    }

    /// Carries `stroke` onto part `part` into `target`: a stroke's texture, or for
    /// [`Carried::Coverage`] a texture of the [`COVERAGE`] format. All of it, or as `only` says.
    /// Whether it could.
    #[allow(clippy::too_many_arguments)]
    fn project_into(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        stroke: &wgpu::TextureView,
        (width, height): (u32, u32),
        target: &wgpu::TextureView,
        carried: Carried<'_>,
        only: Option<Only<'_>>,
    ) -> bool {
        let coverage = matches!(carried, Carried::Coverage);
        let (width, height) = (width.max(1), height.max(1));
        if self.parts.get(part).is_none() {
            return false;
        }
        let view_proj = self.orbit.view_proj(width as f32 / height as f32);
        // what's shown of each part, copied into a receipt before the projector is borrowed
        let (painted, shown) = self.projection_ranges(part);
        let drawn = only.map(|only| self.drawn_parts(only.parts, &painted));
        self.count_drawn(drawn.as_deref());
        #[cfg(test)]
        let former = self.former_unproved_projection_geometry;
        #[cfg(not(test))]
        let former = false;
        let projector = self.projector.get_or_insert_with(|| Projector::new(gpu));
        let stale = projector.screen.as_ref().is_none_or(|(t, _, _)| t.width() != width || t.height() != height);
        if stale {
            let make = |label, format, usage| {
                gpu.texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
            };
            let distance = make(
                "screen distance",
                projector.distance_format,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            );
            let depth = make("screen depth", DEPTH, wgpu::TextureUsages::RENDER_ATTACHMENT);
            let distance_view = distance.create_view(&wgpu::TextureViewDescriptor::default());
            let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
            projector.screen = Some((distance, distance_view, depth_view));
            projector.seen = None;
            projector.seen_proof = None;
        }
        // The same camera/visibility key is not enough: its distance
        // command may not have run. Pending work may be remeasured
        // without waiting; the newest attempt owns a distinct proof.
        let seen = Some((view_proj, shown));
        let measured = only.is_some()
            && projector.seen == seen
            && (former || projector.seen_proof.as_mut().is_some_and(|p| p.status(gpu) == GeometryStatus::Proven));
        projector.seen = seen;
        if !measured {
            projector.seen_proof = None;
        }
        if self.prepare_part(gpu, encoder, part).is_none() {
            return false;
        }
        let Some(projector) = self.projector.as_mut() else { return false };
        let (Some((_, distance_view, depth_view)), Some((_, scratch)), Some(Some(_))) =
            (&projector.screen, &projector.scratch, projector.islands.get(part))
        else {
            return false;
        };
        gpu.queue.write_buffer(
            &projector.uniform,
            0,
            bytemuck::bytes_of(&ProjectUniform {
                view_proj,
                screen: [
                    width as f32,
                    height as f32,
                    if self.paint_through { 1.0 } else { 0.0 },
                    match carried {
                        Carried::Coverage => 1.0,
                        Carried::Laid(_) => 2.0,
                        _ => 0.0,
                    },
                ],
                eye: {
                    let e = self.orbit.eye();
                    [e[0], e[1], e[2], 1.0]
                },
                picture: match carried {
                    Carried::Picture([x, y]) => [[x[0], x[1], x[2], 0.0], [y[0], y[1], y[2], 0.0]],
                    _ => [[0.0; 4]; 2],
                },
            }),
        );
        // the nearest surface's distance for each screen pixel: the whole model's
        if !measured {
            #[cfg(test)]
            {
                self.distance_measurements += 1;
            }
            let bind = projector.bind(gpu, stroke, None);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("screen distance"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: distance_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(if projector.distance_format == DISTANCE {
                            wgpu::Color { r: f64::from(FAR), g: 0.0, b: 0.0, a: 1.0 }
                        } else {
                            // the float's bytes, as the shader keeps them
                            let [r, g, b, a] = FAR.to_bits().to_le_bytes().map(|v| f64::from(v) / 255.0);
                            wgpu::Color { r, g, b, a }
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&projector.distance_pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            for range in projector.seen.iter().flat_map(|(_, shown)| shown) {
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
            drop(pass);
            if !former {
                projector.seen_proof = Some(GeometryProof::record(gpu, encoder));
            }
        }
        // the part in its texture's space, taking the stroke where it is the nearest surface
        if drawn.as_ref().is_none_or(|parts| !parts.is_empty()) {
            let was = if let Carried::Laid(was) = carried { Some(was) } else { None };
            let bind = projector.bind_within(gpu, stroke, Some(distance_view), was);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("project stroke"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: scratch,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: load_for(drawn.is_none()), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let carry = match carried {
                Carried::Picture(_) => &projector.picture_pipeline,
                Carried::Laid(_) => &projector.laid_pipeline,
                _ => &projector.project_pipeline,
            };
            pass.set_bind_group(0, &bind, &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            projector.draw_in_parts(&mut pass, carry, &painted, drawn.as_ref(), self.texture_size);
        }
        // grown past the islands' edges into the target, inside what may be reached
        {
            let within = if coverage { None } else { self.within.as_ref() };
            let Some(bind) = projector.dilation_bind(gpu, part, within) else { return false };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("dilate stroke"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: load_for(only.is_none_or(|only| only.afresh)),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(if coverage { &projector.coverage_pipeline } else { &projector.dilate_pipeline });
            pass.set_bind_group(0, bind.as_ref(), &[]);
            match &drawn {
                Some(parts) => draw_within(&mut pass, parts),
                None => pass.draw(0..3, 0..1),
            }
        }
        true
    }

    /// `parts` of a texture to draw a part's triangles (its runs of indices `painted`) into, each
    /// once for each of `parts`: or the rectangle about them, once, where that is too many.
    fn drawn_parts<'a>(&self, parts: &'a [IRect], painted: &[std::ops::Range<u32>]) -> DrawnParts<'a> {
        #[cfg(test)]
        let former = self.former_draw_region_vectors;
        #[cfg(not(test))]
        let former = false;
        DrawnParts::choose(parts, painted, former)
    }

    /// Carries the coverage of a stroke projected onto part `part` (`coverage`: as
    /// [`MeshView::project_stroke`] left it in the colour's target) into `target` (the same
    /// part's roughness or metalness stroke, the texture's size square, the stroke format) as
    /// `look` says: grey, the amount through its source where the stroke covers. `slot` (0 or 1)
    /// keeps the roughness's look apart from the metalness's when both are drawn in one
    /// submission. Does nothing before the part has taken a stroke.
    pub fn project_material(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        slot: usize,
        coverage: &wgpu::TextureView,
        look: &MaterialLook<'_>,
        target: &wgpu::TextureView,
    ) {
        self.material_into(gpu, encoder, part, slot, coverage, look, target, None);
    }

    /// [`MeshView::project_material`] within `parts` of the texture alone (none meeting another),
    /// the rest of `target` cleared (`afresh`) or left as it is.
    #[allow(clippy::too_many_arguments)]
    pub fn carry_material(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        slot: usize,
        coverage: &wgpu::TextureView,
        look: &MaterialLook<'_>,
        target: &wgpu::TextureView,
        parts: &[IRect],
        afresh: bool,
    ) {
        self.carry_material_checked(gpu, encoder, part, slot, coverage, look, target, parts, afresh);
    }

    /// Whether both actual role-specific material passes were encoded.
    /// Only a proof on that submission permits adoption of its output.
    #[allow(clippy::too_many_arguments)]
    pub fn carry_material_checked(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        slot: usize,
        coverage: &wgpu::TextureView,
        look: &MaterialLook<'_>,
        target: &wgpu::TextureView,
        parts: &[IRect],
        afresh: bool,
    ) -> bool {
        let only = (!self.carries_whole).then_some(Only { parts, afresh });
        self.material_into(gpu, encoder, part, slot, coverage, look, target, only)
    }

    #[allow(clippy::too_many_arguments)]
    fn material_into(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        slot: usize,
        coverage: &wgpu::TextureView,
        look: &MaterialLook<'_>,
        target: &wgpu::TextureView,
        only: Option<Only<'_>>,
    ) -> bool {
        let shown = self.shown_ranges(part);
        let drawn = only.map(|only| self.drawn_parts(only.parts, &shown));
        self.count_drawn(drawn.as_deref());
        let space = self.grain_space(look.follows_camera);
        // As before, only a part already prepared by Color can carry
        // material. Its island, however, must not be reused from an
        // unproved command; redraw that immutable geometry if needed
        // before this material command reads it.
        if self.projector.as_ref().is_none_or(|p| {
            p.scratch.is_none()
                || !p.islands.get(part).is_some_and(Option::is_some)
                || p.material_uniforms.get(slot).is_none()
        }) || self.prepare_part(gpu, encoder, part).is_none()
        {
            return false;
        }
        let Some(projector) = self.projector.as_ref() else { return false };
        let (Some((_, scratch)), Some(Some(_)), Some(uniform)) =
            (&projector.scratch, projector.islands.get(part), projector.material_uniforms.get(slot))
        else {
            return false;
        };
        let has_source = if look.source.is_some() { 1.0 } else { 0.0 };
        let tile = (look.tile * TILE_UNITS_PER_PIXEL).max(1e-4);
        // Color has already applied its selection to destination texels,
        // after growing outside the islands. An unselected projection
        // retains the former exact scalar/coverage path and internal bind.
        let destination_coverage = self.within.is_some();
        #[cfg(test)]
        let destination_coverage = destination_coverage && !projector.former_material_destination_coverage;
        gpu.queue.write_buffer(
            uniform,
            0,
            bytemuck::bytes_of(&MaterialUniform {
                space,
                look: [look.amount.clamp(0.0, 1.0), tile, has_source, if destination_coverage { 1.0 } else { 0.0 }],
            }),
        );
        let Some(look_bind) = projector.material_look_bind(gpu, slot, look.source, !gpu.is_lost() && gpu.errors() == 0)
        else {
            return false;
        };
        // the part in its texture's space, each texel the amount where the colour has coverage
        {
            let bind = projector.bind(gpu, coverage, None);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("material stroke"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: scratch,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: load_for(drawn.is_none()), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &bind, &[]);
            pass.set_bind_group(1, look_bind.as_ref(), &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            let carry = &projector.material_pipeline;
            projector.draw_in_parts(&mut pass, carry, &shown, drawn.as_ref(), self.texture_size);
        }
        // Grow the scalar at the same nearest island as Color. On a
        // selected stroke binding 3 is the actual destination Color
        // coverage, not its selection a second time or an unrestricted
        // texel. This external view is bound for this pass only.
        let Some(bind) = projector.dilation_bind(gpu, part, destination_coverage.then_some(coverage)) else {
            return false;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("dilate material"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: load_for(only.is_none_or(|only| only.afresh)),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(if destination_coverage {
            &projector.material_dilate_pipeline
        } else {
            &projector.dilate_pipeline
        });
        pass.set_bind_group(0, bind.as_ref(), &[]);
        match &drawn {
            Some(parts) => draw_within(&mut pass, parts),
            None => pass.draw(0..3, 0..1),
        }
        true
    }

    /// Whether strokes carried onto the model find the nearest surface in floats (else in a
    /// float's bytes, 8 bits a channel: see [`distance_format`]); none before the first is
    /// carried. For tests.
    #[doc(hidden)]
    pub fn finds_distances_in_floats(&self) -> Option<bool> {
        self.projector.as_ref().map(|p| p.distance_format == DISTANCE)
    }

    /// Where `stroke` (a stroke as carried into a part's texture: the texture's size) holds
    /// anything within `reach`: rectangles of whole tiles (a 32nd of the side, 8 texels at least),
    /// each tile reached in one of them; none reached, none. Waits for the GPU to tell; none if it
    /// can't.
    pub fn footprint(&mut self, gpu: &Gpu, stroke: &wgpu::TextureView, reach: IRect) -> Option<Vec<IRect>> {
        let side = self.texture_size;
        let reach = reach.intersect(IRect::from_size(side, side));
        if reach.is_empty() {
            return Some(Vec::new());
        }
        let tile = footprint_tile(side);
        let across = side.div_ceil(tile);
        // A partial footprint is not safe for a commit's undo snapshot.
        // If admission ever changes, refuse rather than mark outside the
        // fixed storage or silently omit tiles on the fragment path.
        if !(1..=FOOTPRINT_TILES).contains(&across) {
            return None;
        }
        // from a multiple of 8 each way, so each group of the shader's lies within one tile
        let (ox, oy) = ((reach.x0.max(0) as u32) & !7, (reach.y0.max(0) as u32) & !7);
        let (w, h) = ((reach.x1.max(0) as u32).saturating_sub(ox), (reach.y1.max(0) as u32).saturating_sub(oy));
        let region = [ox, oy, w, h, tile, across, 0, 0];
        if !gpu.computes() {
            let f = self.footprint_marks.get_or_insert_with(|| FootprintMarks::new(gpu));
            let words = f.marked(gpu, stroke, &region, across)?;
            return Some(self.tile_rectangles(&words, across, tile));
        }
        let f = self.footprint.get_or_insert_with(|| Footprint::new(gpu));
        gpu.queue.write_buffer(&f.uniform, 0, bytemuck::cast_slice(&region));
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stroke footprint"),
            layout: &f.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: f.uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(stroke) },
                wgpu::BindGroupEntry { binding: 2, resource: f.marks.as_entire_binding() },
            ],
        });
        let mut encoder =
            gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("stroke footprint") });
        encoder.clear_buffer(&f.marks, 0, None);
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("stroke footprint"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&f.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        encoder.copy_buffer_to_buffer(&f.marks, 0, &f.read, 0, FOOTPRINT_BYTES);
        let mark = gpu.mark(&mut encoder, &f.read, FOOTPRINT_BYTES)?;
        gpu.queue.submit([encoder.finish()]);
        let words: Vec<u32> = read_footprint_payload(gpu, &f.read, FOOTPRINT_BYTES, mark, |payload| {
            Some(payload.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect())
        })?;
        Some(self.tile_rectangles(&words, across, tile))
    }

    /// Grain space from the model's (columns): framing units about the model's middle, or (when
    /// the grain follows the camera) about the camera, turned with it.
    fn grain_space(&self, follows_camera: bool) -> [[f32; 4]; 4] {
        let s = 1.0 / self.unit.max(1e-6);
        let scale = [[s, 0.0, 0.0, 0.0], [0.0, s, 0.0, 0.0], [0.0, 0.0, s, 0.0], [0.0, 0.0, 0.0, 1.0]];
        let [mx, my, mz] = self.middle;
        let from = if follows_camera {
            look_at(self.orbit.eye(), self.orbit.target, self.orbit.up())
        } else {
            [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [-mx, -my, -mz, 1.0]]
        };
        mul(scale, from)
    }

    /// Reads `look` along part `part`'s three axes into its texture's space: each texel the grain
    /// where its surface is, grown past the islands as strokes are. Returns the picture as an
    /// array of one (as a canvas reads grains; see [`crate::Canvas::set_stroke_grain`]); kept
    /// until the next call.
    pub fn project_grain(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        part: usize,
        look: &GrainLook<'_>,
    ) -> Option<wgpu::TextureView> {
        let shown = self.shown_ranges(part);
        let space = self.grain_space(look.follows_camera);
        self.prepare_part(gpu, encoder, part)?;
        let side = self.texture_size;
        let projector = self.projector.as_mut()?;
        if projector.grain.is_none() {
            let texture = gpu.texture(&wgpu::TextureDescriptor {
                label: Some("stroke grain"),
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: gpu.array_layers_least() },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: GRAIN,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            // drawn and read in its first layer
            let whole = texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                array_layer_count: Some(1),
                ..Default::default()
            });
            let array = texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                array_layer_count: Some(1),
                ..Default::default()
            });
            projector.grain = Some((whole, array));
        }
        let projector = self.projector.as_ref()?;
        let (Some((_, scratch)), Some(Some(island)), Some((grain, array))) =
            (&projector.scratch, projector.islands.get(part), &projector.grain)
        else {
            return None;
        };
        let tile = (look.tile * TILE_UNITS_PER_PIXEL).max(1e-4);
        gpu.queue.write_buffer(
            &projector.grain_uniform,
            0,
            bytemuck::bytes_of(&MaterialUniform { space, look: [1.0, tile, 1.0, 0.0] }),
        );
        let look_bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stroke grain"),
            layout: &projector.material_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: projector.grain_uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(look.source) },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&projector.source_sampler),
                },
            ],
        });
        // the part in its texture's space, each texel its surface's grain
        {
            let bind = projector.bind(gpu, &island.view, None);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("stroke grain"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: scratch,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&projector.grain_pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.set_bind_group(1, &look_bind, &[]);
            pass.set_vertex_buffer(0, self.vertices.slice(..));
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            for range in shown {
                pass.draw_indexed(range, 0, 0..1);
            }
        }
        // grown past the islands' edges, as strokes are
        let bind = projector.dilation_bind(gpu, part, None)?;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("dilate grain"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: grain,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&projector.grain_dilate_pipeline);
        pass.set_bind_group(0, bind.as_ref(), &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        Some(array.clone())
    }

    /// Makes what carrying strokes onto part `part` takes and doesn't change: the projector, the
    /// texture-sized scratch and the part's islands (drawn until proved).
    fn prepare_part(&mut self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, part: usize) -> Option<()> {
        let (first, count) = self.parts.get(part).map(|p| (p.first, p.count))?;
        let side = self.texture_size;
        #[cfg(test)]
        let former = self.former_unproved_projection_geometry;
        #[cfg(not(test))]
        let former = false;
        let projector = self.projector.get_or_insert_with(|| Projector::new(gpu));
        let make_square = |label, format| {
            let texture = gpu.texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            (texture, view)
        };
        if projector.scratch.is_none() {
            projector.scratch = Some(make_square("projected stroke", projector.stroke_format));
        }
        if projector.islands.len() < self.parts.len() {
            projector.islands.resize_with(self.parts.len(), || None);
        }
        // Only a completed island is immutable as drawn. A pending
        // attempt can be redrawn in its same view (even in the same
        // encoder); a failed first draw drops that exact island and
        // its internal group, not the other texture sets.
        let status = projector.islands.get_mut(part)?.as_mut().map_or(GeometryStatus::Failed, |island| {
            if former {
                GeometryStatus::Proven
            } else {
                island.proof.as_mut().map_or(GeometryStatus::Failed, |p| p.status(gpu))
            }
        });
        if status != GeometryStatus::Proven {
            if status == GeometryStatus::Failed {
                let (texture, view) = make_square("islands", ISLANDS);
                *projector.islands.get_mut(part)? = Some(ProjectIsland {
                    _texture: texture,
                    view,
                    unselected_dilate: std::sync::OnceLock::new(),
                    proof: None,
                });
            }
            {
                let (_, scratch) = projector.scratch.as_ref()?;
                let view = &projector.islands.get(part)?.as_ref()?.view;
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("islands"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&projector.islands_pipeline);
                pass.set_bind_group(0, &projector.bind(gpu, scratch, None), &[]);
                pass.set_vertex_buffer(0, self.vertices.slice(..));
                pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(first..first + count, 0, 0..1);
            }
            if !former {
                projector.islands.get_mut(part)?.as_mut()?.proof = Some(GeometryProof::record(gpu, encoder));
            }
        }
        Some(())
    }

    /// The texels of part `part` whose triangles land on the screen inside `bounds`.
    fn reach(&self, part: usize, view_proj: [[f32; 4]; 4], bounds: IRect, width: u32, height: u32) -> IRect {
        let Some(p) = self.parts.get(part) else { return IRect::EMPTY };
        let side = self.texture_size as f32;
        let tris = self.triangles.get(p.first as usize / 3..(p.first + p.count) as usize / 3).unwrap_or(&[]);
        let mut out = IRect::EMPTY;
        for t in tris {
            let mut screen = IRect::EMPTY;
            let mut behind = false;
            for &i in t {
                let Some(q) = self.positions.get(i as usize) else { continue };
                #[cfg(test)]
                self.reach_corner_transforms.set(self.reach_corner_transforms.get() + 1);
                let c = transform(view_proj, *q);
                if c[3] <= 1e-6 {
                    behind = true;
                    continue;
                }
                let (x, y) = ((c[0] / c[3] * 0.5 + 0.5) * width as f32, (0.5 - c[1] / c[3] * 0.5) * height as f32);
                screen = screen.union(pixels_round(x, y));
            }
            // a triangle reaching behind the camera may land anywhere: counted in
            if !behind && screen.intersect(bounds).is_empty() {
                continue;
            }
            for &i in t {
                if let Some(&[u, v]) = self.uvs.get(i as usize) {
                    out = out.union(pixels_round(u * side, (1.0 - v) * side));
                }
            }
        }
        out.intersect(IRect::from_size(self.texture_size, self.texture_size))
    }
}

/// At least the ceiling of side / tile-count, rounded up to a whole
/// compute workgroup (8 texels). Rounding the quotient down first used
/// to admit grids wider than the fixed marks texture and bit buffer.
fn footprint_tile(side: u32) -> u32 {
    side.div_ceil(FOOTPRINT_TILES).max(8).next_multiple_of(8)
}

/// The marks' bytes: a bit for each of the most tiles there can be.
const FOOTPRINT_BYTES: u64 = (FOOTPRINT_TILES * FOOTPRINT_TILES / 8) as u64;

/// What finds a stroke's footprint: its pipeline and layout, where it is told the region, the
/// tiles' marks (a bit each) and where they are read back.
struct Footprint {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    marks: wgpu::Buffer,
    read: wgpu::Buffer,
}

impl Footprint {
    fn new(gpu: &Gpu) -> Footprint {
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stroke footprint"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("stroke footprint"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/footprint.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("stroke footprint"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("stroke footprint"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let buffer = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage, mapped_at_creation: false })
        };
        let uniform = buffer("stroke footprint", 32, wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
        let marks = buffer(
            "stroke footprint marks",
            FOOTPRINT_BYTES,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
        );
        let read = buffer(
            "stroke footprint read",
            FOOTPRINT_BYTES + crate::proof::MARK_BYTES,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );
        Footprint { pipeline, layout, uniform, marks, read }
    }
}

/// What finds a stroke's footprint on a GPU without compute passes: a fragment a tile drawing it
/// marked or not (see `footprint_frag.wgsl`), and where the marks are read back.
struct FootprintMarks {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    marks: wgpu::Texture,
    read: wgpu::Buffer,
}

/// A row of the marks read back takes this many bytes (a copy's rows are 256-byte aligned).
const MARKS_ROW: u32 = 256;

impl FootprintMarks {
    fn new(gpu: &Gpu) -> FootprintMarks {
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stroke footprint marks"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("stroke footprint marks"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/footprint_frag.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("stroke footprint marks"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("stroke footprint marks"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_marks"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::R8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("stroke footprint marks"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let marks = gpu.texture(&wgpu::TextureDescriptor {
            label: Some("stroke footprint marks"),
            size: wgpu::Extent3d { width: FOOTPRINT_TILES, height: FOOTPRINT_TILES, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("stroke footprint marks read"),
            size: u64::from(MARKS_ROW * FOOTPRINT_TILES) + crate::proof::MARK_BYTES,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        FootprintMarks { pipeline, layout, uniform, marks, read }
    }

    /// The tiles of `stroke` that hold anything within `region` (as the shader takes it), `across`
    /// to a row, as the compute pass marks them (a bit each); none if the GPU can't tell.
    fn marked(&self, gpu: &Gpu, stroke: &wgpu::TextureView, region: &[u32; 8], across: u32) -> Option<Vec<u32>> {
        if !(1..=FOOTPRINT_TILES).contains(&across) || region[5] != across {
            return None;
        }
        gpu.queue.write_buffer(&self.uniform, 0, bytemuck::cast_slice(region));
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stroke footprint marks"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(stroke) },
            ],
        });
        let view = self.marks.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder =
            gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("stroke footprint") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("stroke footprint marks"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_scissor_rect(0, 0, across.max(1), across.max(1));
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        gpu.copy_texture_to_buffer(
            &mut encoder,
            self.marks.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.read,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(MARKS_ROW),
                    rows_per_image: Some(FOOTPRINT_TILES),
                },
            },
            wgpu::Extent3d { width: FOOTPRINT_TILES, height: FOOTPRINT_TILES, depth_or_array_layers: 1 },
        );
        let bytes = u64::from(MARKS_ROW * FOOTPRINT_TILES);
        let mark = gpu.mark(&mut encoder, &self.read, bytes)?;
        gpu.queue.submit([encoder.finish()]);
        read_footprint_payload(gpu, &self.read, bytes, mark, |payload| {
            let mut words = vec![0u32; (FOOTPRINT_TILES * FOOTPRINT_TILES).div_ceil(32) as usize];
            for y in 0..across {
                for x in 0..across {
                    let marked = payload.get((y * MARKS_ROW + x) as usize).is_some_and(|&b| b > 127);
                    let t = y * across + x;
                    if let (true, Some(w)) = (marked, words.get_mut((t / 32) as usize)) {
                        *w |= 1 << (t % 32);
                    }
                }
            }
            Some(words)
        })
    }
}

/// Like a pixel readback, the footprint is a custody receipt. A silently
/// refused command can leave this reusable buffer holding an earlier
/// stroke's marks (or zero on its first use). Require the same-command
/// proof before interpreting only the fixed-size payload. None tells
/// the caller to preserve the whole geometric stroke bounds for undo.
fn read_footprint_payload<T>(
    gpu: &Gpu,
    read: &wgpu::Buffer,
    bytes: u64,
    mark: crate::proof::Mark,
    decode: impl FnOnce(&[u8]) -> Option<T>,
) -> Option<T> {
    let end = mark.end();
    if end != bytes.checked_add(crate::proof::MARK_BYTES)? || end > read.size() {
        return None;
    }
    let bytes = usize::try_from(bytes).ok()?;
    let (tx, rx) = std::sync::mpsc::channel();
    read.slice(..end).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    gpu.wait().ok()?;
    rx.recv().ok()?.ok()?;
    let decoded = read.slice(..end).get_mapped_range().ok().and_then(|mapped| {
        if !mark.found(&mapped) {
            return None;
        }
        decode(mapped.get(..bytes)?)
    });
    // This owner keeps the buffer for the next stroke, including after
    // a refused proof. Release the successful map even on a mismatch.
    read.unmap();
    decoded
}

/// The tiles marked in `words` (a bit each, row by row, `across` to a row; each `tile` texels
/// square) as rectangles of texels within a `side` square: each row's runs of marked tiles, a run
/// joined to the one above when they span the same tiles.
fn tile_rects(words: &[u32], across: u32, tile: u32, side: u32) -> Vec<IRect> {
    let marked = |x: u32, y: u32| {
        let t = y * across + x;
        words.get((t / 32) as usize).is_some_and(|w| w & (1 << (t % 32)) != 0)
    };
    let px = |t: u32| (t * tile).min(side) as i32;
    let mut out: Vec<IRect> = Vec::new();
    // Both rows' disjoint runs are in ascending start order, and only an exact
    // matching span can continue a rectangle. Reuse these two frontiers and
    // never materialize a second copy of the current row's runs.
    let mut open: Vec<(u32, u32, usize)> = Vec::new();
    let mut still = Vec::new();
    for y in 0..across {
        still.clear();
        let mut above = 0;
        let mut x = 0;
        while x < across {
            if !marked(x, y) {
                x += 1;
                continue;
            }
            let a = x;
            x += 1;
            while x < across && marked(x, y) {
                x += 1;
            }
            let b = x;
            // Starts already passed cannot match this or any later run.
            while open.get(above).is_some_and(|&(oa, _, _)| oa < a) {
                above += 1;
            }
            match open.get(above).filter(|&&(oa, ob, _)| (oa, ob) == (a, b)) {
                Some(&(_, _, i)) => {
                    if let Some(r) = out.get_mut(i) {
                        r.y1 = px(y + 1);
                    }
                    still.push((a, b, i));
                }
                None => {
                    out.push(IRect::new(px(a), px(y), px(b), px(y + 1)));
                    still.push((a, b, out.len() - 1));
                }
            }
        }
        std::mem::swap(&mut open, &mut still);
    }
    out.retain(|r| !r.is_empty());
    out
}

/// Literal former row vectors and match search for the exact native comparison.
#[cfg(test)]
fn former_tile_rects(words: &[u32], across: u32, tile: u32, side: u32) -> Vec<IRect> {
    let marked = |x: u32, y: u32| {
        let t = y * across + x;
        words.get((t / 32) as usize).is_some_and(|w| w & (1 << (t % 32)) != 0)
    };
    let px = |t: u32| (t * tile).min(side) as i32;
    let mut out: Vec<IRect> = Vec::new();
    // the rectangles still growing down, by the run of tiles they span
    let mut open: Vec<(u32, u32, usize)> = Vec::new();
    for y in 0..across {
        let mut runs = Vec::new();
        let mut x = 0;
        while x < across {
            if marked(x, y) {
                let start = x;
                while x < across && marked(x, y) {
                    x += 1;
                }
                runs.push((start, x));
            } else {
                x += 1;
            }
        }
        let mut still = Vec::new();
        for (a, b) in runs {
            match open.iter().find(|(oa, ob, _)| (*oa, *ob) == (a, b)) {
                Some(&(_, _, i)) => {
                    if let Some(r) = out.get_mut(i) {
                        r.y1 = px(y + 1);
                    }
                    still.push((a, b, i));
                }
                None => {
                    out.push(IRect::new(px(a), px(y), px(b), px(y + 1)));
                    still.push((a, b, out.len() - 1));
                }
            }
        }
        open = still;
    }
    out.retain(|r| !r.is_empty());
    out
}

/// What makes an albedo's smaller levels: a copy into the first, then an
/// area average of the actual previous-level support (including odd edges).
struct Mipper {
    copy: wgpu::RenderPipeline,
    halve: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    #[cfg(test)]
    bind_creations: usize,
}

impl Mipper {
    fn new(gpu: &Gpu) -> Mipper {
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("albedo levels"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("albedo levels"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/mips.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("albedo levels"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |fs| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("albedo levels"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_full"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        Mipper {
            copy: pipeline("fs_copy"),
            halve: pipeline("fs_halve"),
            layout,
            #[cfg(test)]
            bind_creations: 0,
        }
    }

    /// The same Mipper layout and source view have exactly the same
    /// binding, even as ordered writes change the source's pixels. Only
    /// the first level may have an external source; the following levels
    /// always read their same preceding subresource in this chain.
    fn keep_bind<'a>(
        &mut self,
        gpu: &Gpu,
        slot: &'a mut Option<(wgpu::TextureView, wgpu::BindGroup)>,
        source: &wgpu::TextureView,
    ) -> &'a wgpu::BindGroup {
        if slot.as_ref().is_some_and(|(held, _)| held != source) {
            *slot = None;
        }
        &slot
            .get_or_insert_with(|| {
                let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("albedo level"),
                    layout: &self.layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(source),
                    }],
                });
                #[cfg(test)]
                {
                    self.bind_creations += 1;
                }
                (source.clone(), bind)
            })
            .1
    }
}

/// The view's bindings: its uniform, and the lighting's radiance cube and table.
fn view_bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform: &wgpu::Buffer,
    lighting: &Lighting,
    cube_sampler: &wgpu::Sampler,
    table_sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("mesh view"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&lighting.cube_view) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(cube_sampler) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&lighting.table_view) },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(table_sampler) },
        ],
    })
}

/// Keeps the most of what is there and what is drawn, in each channel.
const MAX: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Max,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Max,
    },
};

impl Projector {
    fn new(gpu: &Gpu) -> Projector {
        let device = &gpu.device;
        let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("project"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture_entry(1),
                texture_entry(2),
                texture_entry(3),
            ],
        });
        let everywhere = gpu.texture_with_data(
            &wgpu::TextureDescriptor {
                label: Some("reach everywhere"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            &[255],
        );
        let everywhere = everywhere.create_view(&wgpu::TextureViewDescriptor::default());
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("project"),
            size: std::mem::size_of::<ProjectUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("project"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/project.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("project"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        // floats where the GPU draws into them, else 8 bits a channel (see STROKE and DISTANCE)
        let stroke_format = if gpu.draws_half_floats() { STROKE } else { wgpu::TextureFormat::Rgba8Unorm };
        let distance_format = distance_format(gpu);
        let bytes = if distance_format == DISTANCE { 0.0 } else { 1.0 };
        let halved = if stroke_format == STROKE { 0.0 } else { 1.0 };
        let distances = [("DISTANCE_BYTES", bytes)];
        let laid = [("DISTANCE_BYTES", bytes), ("LAID_HALVED", halved)];
        let pipeline = |label, vs, fs, format, depth: bool, blend: Option<wgpu::BlendState>| {
            // (those that read or draw the distances told how they are kept, and the laid how they lay)
            let constants: &[(&str, f64)] = match fs {
                "fs_project_laid" => &laid,
                "fs_distance" | "fs_project" | "fs_project_picture" => &distances,
                _ => &[],
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<VertexGpu>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
                    })],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: depth.then(|| wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: wgpu::PipelineCompilationOptions { constants, ..Default::default() },
                    targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        // drawn over the whole texture, with no model
        let dilation = |label, fragment| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_full"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: stroke_format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let dilate_pipeline = dilation("dilate stroke", "fs_dilate");
        let material_dilate_pipeline = dilation("dilate selected material", "fs_dilate_material");
        // nothing, over what was there
        let clear_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("clear stroke"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_seen_hiding"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: stroke_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        // the dilation into bytes, to be read back
        let coverage_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("dilate coverage"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_dilate"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COVERAGE,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        // a roughness or metalness from the colour's coverage: the look in a group of its own
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material look"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let material_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("material"),
            bind_group_layouts: &[Some(&layout), Some(&material_layout)],
            immediate_size: 0,
        });
        let material_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("material stroke"),
            layout: Some(&material_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_material"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<VertexGpu>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_material"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: stroke_format,
                    blend: Some(MAX),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let material_uniform = || {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("material look"),
                size: std::mem::size_of::<MaterialUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let source_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("material source"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let white = grey_view(gpu, 1, &[255]);
        // a stroke's grain: read as the materials' sources are, then grown into its own format
        let grain_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("stroke grain"),
            layout: Some(&material_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_material"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<VertexGpu>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_grain"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: stroke_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let grain_dilate_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("dilate grain"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_dilate"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: GRAIN,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Projector {
            stroke_format,
            distance_format,
            distance_pipeline: pipeline("screen distance", "vs_distance", "fs_distance", distance_format, true, None),
            project_pipeline: pipeline("project stroke", "vs_project", "fs_project", stroke_format, false, Some(MAX)),
            picture_pipeline: pipeline(
                "project picture",
                "vs_project",
                "fs_project_picture",
                stroke_format,
                false,
                Some(MAX),
            ),
            laid_pipeline: pipeline("project laid", "vs_project", "fs_project_laid", stroke_format, false, Some(MAX)),
            seen_pipeline: pipeline("seen layer", "vs_seen", "fs_seen", SEEN, true, None),
            seen_hiding_pipeline: pipeline("seen hiding", "vs_seen", "fs_seen_hiding", SEEN, true, None),
            islands_pipeline: pipeline("islands", "vs_islands", "fs_islands", ISLANDS, false, None),
            dilate_pipeline,
            material_dilate_pipeline,
            coverage_pipeline,
            everywhere,
            layout,
            uniform,
            material_pipeline,
            material_layout,
            material_uniforms: [material_uniform(), material_uniform()],
            plain_material_looks: std::array::from_fn(|_| std::sync::OnceLock::new()),
            #[cfg(test)]
            former_eager_material_look: false,
            #[cfg(test)]
            former_material_destination_coverage: false,
            #[cfg(test)]
            material_look_calls: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            material_look_creations: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            sourced_material_look_creations: std::sync::atomic::AtomicUsize::new(0),
            source_sampler,
            white,
            grain_pipeline,
            grain_dilate_pipeline,
            grain_uniform: material_uniform(),
            grain: None,
            screen: None,
            seen: None,
            seen_proof: None,
            clear_pipeline,
            scratch: None,
            islands: Vec::new(),
            #[cfg(test)]
            former_eager_dilation: false,
            #[cfg(test)]
            dilate_calls: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            dilate_creations: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            external_dilate_creations: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    /// Draws the runs of indices `runs` with `carry` in the scratch (`side` square), its groups and
    /// buffers set: all of it, cleared as the pass began, or for `parts` of it to be grown past the
    /// islands, them and as far round them as they are grown from, cleared first.
    fn draw_in_parts(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        carry: &wgpu::RenderPipeline,
        runs: &[std::ops::Range<u32>],
        parts: Option<&DrawnParts<'_>>,
        side: u32,
    ) {
        let draw = |pass: &mut wgpu::RenderPass<'_>| {
            for run in runs {
                pass.draw_indexed(run.clone(), 0, 0..1);
            }
        };
        let Some(parts) = parts else {
            pass.set_pipeline(carry);
            return draw(pass);
        };
        let full = IRect::from_size(side, side);
        let round = |r: &IRect| expanded_draw_part(r, full);
        #[cfg(test)]
        if matches!(parts, DrawnParts::Former(_)) {
            let rounds: Vec<_> = parts.iter().map(round).collect();
            pass.set_pipeline(&self.clear_pipeline);
            draw_within(pass, &rounds);
            pass.set_pipeline(carry);
            for part in rounds {
                scissor(pass, part);
                draw(pass);
            }
            return;
        }
        pass.set_pipeline(&self.clear_pipeline);
        for part in parts.iter().map(round) {
            scissor(pass, part);
            pass.draw(0..3, 0..1);
        }
        // (where two meet it is drawn twice, keeping the most of the same)
        pass.set_pipeline(carry);
        for part in parts.iter().map(round) {
            scissor(pass, part);
            draw(pass);
        }
    }

    /// The plain look's resources are invariant for this slot for the
    /// Projector's lifetime. Its uniform contents are still written on
    /// every admitted draw by material_into, exactly as for a sourced look.
    /// A supplied texture (even a white or same-byte image) is a different
    /// owner and follows the former temporary binding path.
    fn material_look_bind<'a>(
        &'a self,
        gpu: &Gpu,
        slot: usize,
        source: Option<&wgpu::TextureView>,
        device_healthy: bool,
    ) -> Option<std::borrow::Cow<'a, wgpu::BindGroup>> {
        let uniform = self.material_uniforms.get(slot)?;
        let plain = self.plain_material_looks.get(slot)?;
        #[cfg(test)]
        {
            self.material_look_calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        #[cfg(test)]
        let former = self.former_eager_material_look;
        #[cfg(not(test))]
        let former = false;
        let make = || {
            #[cfg(test)]
            {
                self.material_look_creations.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if source.is_some() {
                    self.sourced_material_look_creations.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
            }
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("material look"),
                layout: &self.material_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(source.unwrap_or(&self.white)),
                    },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.source_sampler) },
                ],
            })
        };
        if source.is_some() || former || !device_healthy {
            Some(std::borrow::Cow::Owned(make()))
        } else {
            Some(std::borrow::Cow::Borrowed(plain.get_or_init(make)))
        }
    }

    /// Unselected dilation of colour, projected material or grain always
    /// uses the very same resources for one part: get both from this owner,
    /// not from an arbitrary caller. The Projector's scratch and islands
    /// are made once, and the mask here is its own everywhere texel.
    /// Neither a real external selection nor the selected material's
    /// destination Color coverage enters the retained group.
    fn dilation_bind<'a>(
        &'a self,
        gpu: &Gpu,
        part: usize,
        within: Option<&wgpu::TextureView>,
    ) -> Option<std::borrow::Cow<'a, wgpu::BindGroup>> {
        let (_, scratch) = self.scratch.as_ref()?;
        let island = self.islands.get(part)?.as_ref()?;
        #[cfg(test)]
        {
            self.dilate_calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        #[cfg(test)]
        let former = self.former_eager_dilation;
        #[cfg(not(test))]
        let former = false;
        let make = || {
            #[cfg(test)]
            {
                self.dilate_creations.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if within.is_some() {
                    self.external_dilate_creations.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
            }
            self.bind_within(gpu, scratch, Some(&island.view), within)
        };
        // Keep the former actual attempted binding on a device already
        // known unhealthy; do not certify an earlier group as reusable.
        if within.is_some() || former || gpu.is_lost() || gpu.errors() != 0 {
            Some(std::borrow::Cow::Owned(make()))
        } else {
            Some(std::borrow::Cow::Borrowed(island.unselected_dilate.get_or_init(make)))
        }
    }

    /// Its bindings: the uniform, the stroke and the screen's distances (the stroke standing in
    /// while the distances are being drawn).
    fn bind(&self, gpu: &Gpu, stroke: &wgpu::TextureView, distance: Option<&wgpu::TextureView>) -> wgpu::BindGroup {
        self.bind_within(gpu, stroke, distance, None)
    }

    /// The same, reaching only `within` (the selection) if given.
    fn bind_within(
        &self,
        gpu: &Gpu,
        stroke: &wgpu::TextureView,
        distance: Option<&wgpu::TextureView>,
        within: Option<&wgpu::TextureView>,
    ) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("project"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(stroke) },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(distance.unwrap_or(stroke)),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(within.unwrap_or(&self.everywhere)),
                },
            ],
        })
    }
}

/// How a pass begins with what it draws into: cleared, or as it is.
fn load_for(clear: bool) -> wgpu::LoadOp<wgpu::Color> {
    if clear { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) } else { wgpu::LoadOp::Load }
}

/// The squares a texture `side` square is carried onto in: how many texels to a side of one, and
/// how many of them to the texture's.
fn carry_tiles(side: u32) -> (u32, u32) {
    let tile = (side / CARRY_TILES).max(8);
    (tile, side.div_ceil(tile))
}

/// A corner of a triangle seen on the screen, or of what is left of it: how far inside each of
/// five edges it is (below 0, outside), and where it lies in the texture. Both run evenly along
/// the triangle's sides.
#[derive(Clone, Copy)]
struct Corner {
    inside: [f32; 5],
    uv: [f32; 2],
}

fn corner_bounds(corners: &[Corner], side: f32) -> IRect {
    corners.iter().fold(IRect::EMPTY, |all, k| {
        let [u, v] = k.uv;
        all.union(pixels_round(u * side, (1.0 - v) * side))
    })
}

/// Two local scratch vectors for one footprint calculation. A whole
/// triangle uses its original three stack corners; crossing triangles
/// ping-pong the same vectors for the five ordered clipping edges.
/// Lengths are reset on every triangle/edge, without ever truncating an
/// unusual polygon to a guessed geometric bound.
#[derive(Default)]
struct CornerClip {
    corners: Vec<Corner>,
    left: Vec<Corner>,
    #[cfg(test)]
    growth: usize,
}

impl CornerClip {
    fn reached(&mut self, triangle: [Corner; 3], whole: bool, side: f32) -> IRect {
        if whole { corner_bounds(&triangle, side) } else { corner_bounds(self.cut(triangle), side) }
    }

    fn cut(&mut self, triangle: [Corner; 3]) -> &[Corner] {
        #[cfg(test)]
        let before = self.corners.capacity();
        self.corners.clear();
        self.corners.extend_from_slice(&triangle);
        #[cfg(test)]
        {
            self.growth += usize::from(self.corners.capacity() > before);
        }
        for edge in 0..5 {
            let from = |k: &Corner| k.inside.get(edge).copied().unwrap_or(0.0);
            #[cfg(test)]
            let before = self.left.capacity();
            self.left.clear();
            self.left.reserve(self.corners.len() + 1);
            for (a, b) in self.corners.iter().zip(self.corners.iter().cycle().skip(1)) {
                let (da, db) = (from(a), from(b));
                if da >= 0.0 {
                    self.left.push(*a);
                }
                if (da >= 0.0) != (db >= 0.0) {
                    let t = da / (da - db);
                    let between = |a: f32, b: f32| a + (b - a) * t;
                    let mut met = *a;
                    met.inside.iter_mut().zip(&b.inside).for_each(|(a, b)| *a = between(*a, *b));
                    met.uv.iter_mut().zip(&b.uv).for_each(|(a, b)| *a = between(*a, *b));
                    self.left.push(met);
                }
            }
            #[cfg(test)]
            {
                self.growth += usize::from(self.left.capacity() > before);
            }
            std::mem::swap(&mut self.corners, &mut self.left);
        }
        &self.corners
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
struct CornerClipWork {
    whole: usize,
    partial: usize,
    /// The former route made these many fresh, nonempty-capacity vectors.
    former_fresh_vecs: usize,
    /// Scratch capacity increases observed after each fill (not allocator telemetry).
    scratch_growth: usize,
}

/// Former exact clipping traversal, for comparison with the scratch route.
#[cfg(test)]
fn cut_to(mut corners: Vec<Corner>) -> Vec<Corner> {
    for edge in 0..5 {
        let from = |k: &Corner| k.inside.get(edge).copied().unwrap_or(0.0);
        let mut left = Vec::with_capacity(corners.len() + 1);
        for (a, b) in corners.iter().zip(corners.iter().cycle().skip(1)) {
            let (da, db) = (from(a), from(b));
            if da >= 0.0 {
                left.push(*a);
            }
            if (da >= 0.0) != (db >= 0.0) {
                let t = da / (da - db);
                let between = |a: f32, b: f32| a + (b - a) * t;
                let mut met = *a;
                met.inside.iter_mut().zip(&b.inside).for_each(|(a, b)| *a = between(*a, *b));
                met.uv.iter_mut().zip(&b.uv).for_each(|(a, b)| *a = between(*a, *b));
                left.push(met);
            }
        }
        corners = left;
    }
    corners
}

/// The pixels round a point, one to spare each way (a point past the integers' reach, as texture
/// coordinates far out of the texture put one, kept at its edge).
fn pixels_round(x: f32, y: f32) -> IRect {
    let (low, high) = (|v: f32| (v.floor() as i32).saturating_sub(1), |v: f32| (v.ceil() as i32).saturating_add(1));
    IRect::new(low(x), low(y), high(x), high(y))
}

/// `m` (columns) applied to point `p`: clip coordinates.
fn transform(m: [[f32; 4]; 4], p: [f32; 3]) -> [f32; 4] {
    let mut out = [0.0f32; 4];
    for (col, w) in m.iter().zip([p[0], p[1], p[2], 1.0]) {
        for (o, v) in out.iter_mut().zip(col) {
            *o += v * w;
        }
    }
    out
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = dot(v, v).sqrt();
    if l > 1e-12 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 0.0, 1.0] }
}

/// A view matrix (columns), right-handed: the camera at `eye` looking at `target`.
fn look_at(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> [[f32; 4]; 4] {
    let f = normalize(sub(target, eye));
    let s = normalize(cross(f, up));
    let u = cross(s, f);
    [
        [s[0], u[0], -f[0], 0.0],
        [s[1], u[1], -f[1], 0.0],
        [s[2], u[2], -f[2], 0.0],
        [-dot(s, eye), -dot(u, eye), dot(f, eye), 1.0],
    ]
}

/// The unturned rotation.
const UNTURNED: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// A turn of `angle` radians about unit `axis`, as a quaternion (i, j, k, real).
fn axis_angle(axis: [f32; 3], angle: f32) -> [f32; 4] {
    let (s, c) = (angle / 2.0).sin_cos();
    [axis[0] * s, axis[1] * s, axis[2] * s, c]
}

/// The turn `a` followed by the turn `b` taken in `a`'s own frame (the product a b).
fn quaternion_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

fn normalized_quaternion(q: [f32; 4]) -> [f32; 4] {
    let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if n > 1e-12 && n.is_finite() { q.map(|v| v / n) } else { UNTURNED }
}

/// Rows taking the camera's directions into the environment in the shader.
fn environment_turn_rows(turn: [f32; 4]) -> [[f32; 3]; 3] {
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|axis| rotate_by(turn, axis))
}

/// `v` turned by unit quaternion `q`.
fn rotate_by(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let u = [q[0], q[1], q[2]];
    let w = q[3];
    let t = cross(u, v).map(|c| 2.0 * c);
    let ut = cross(u, t);
    [v[0] + w * t[0] + ut[0], v[1] + w * t[1] + ut[1], v[2] + w * t[2] + ut[2]]
}

/// A perspective projection (columns) to wgpu's clip space (depth 0 to 1).
fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> [[f32; 4]; 4] {
    let f = 1.0 / (fov_y / 2.0).tan();
    let r = far / (near - far);
    [[f / aspect, 0.0, 0.0, 0.0], [0.0, f, 0.0, 0.0], [0.0, 0.0, r, -1.0], [0.0, 0.0, r * near, 0.0]]
}

/// The product a × b of column-major matrices (b applied first).
fn mul(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    // each column of the product: a's columns weighted by b's column
    b.map(|col| {
        let mut out = [0.0f32; 4];
        for (ak, bk) in a.iter().zip(col) {
            for (o, v) in out.iter_mut().zip(ak) {
                *o += v * bk;
            }
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read_texture;

    // Independent spelling of the former construction's five bounds folds;
    // do not use either new helper to produce the expected camera fields.
    fn former_framing_unit(mesh: &Mesh) -> f32 {
        let (lo, hi) = mesh.bounds().unwrap_or(([-1.0; 3], [1.0; 3]));
        let largest = hi.iter().zip(lo).map(|(h, l)| h - l).fold(0.0f32, f32::max);
        (largest / FRAMED_SIDE).max(1e-6)
    }

    fn former_mesh_framing(mesh: &Mesh) -> ([f32; 3], f32, f32, Orbit) {
        let middle = mesh
            .bounds()
            .map_or([0.0; 3], |(lo, hi)| [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0]);
        let floor = mesh.bounds().map_or(-1.0, |(lo, _)| lo[1]);
        let unit = former_framing_unit(mesh);
        let (lo, hi) = mesh.bounds().unwrap_or(([-1.0; 3], [1.0; 3]));
        let target = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        let orbit = Orbit {
            target,
            rotation: UNTURNED,
            distance: FRAMED_DISTANCE * former_framing_unit(mesh),
            fov: FIELD_OF_VIEW,
        };
        (middle, floor, unit, orbit)
    }

    // Rust does not promise a particular NaN payload for arithmetic on
    // malformed inputs. Every other value (including signed zero) stays exact.
    fn framing_value_bits(value: f32) -> u32 {
        if value.is_nan() { f32::NAN.to_bits() } else { value.to_bits() }
    }

    fn framing_orbit_bits(orbit: Orbit) -> ([u32; 3], [u32; 4], u32, u32) {
        (
            orbit.target.map(framing_value_bits),
            orbit.rotation.map(framing_value_bits),
            framing_value_bits(orbit.distance),
            framing_value_bits(orbit.fov),
        )
    }

    #[test]
    fn reused_model_framing_bounds_match_all_former_scan_fields_bitwise() {
        use menrva_engine::mesh::Vertex;
        let check = |positions: Vec<[f32; 3]>| {
            let mesh = Mesh {
                vertices: positions
                    .into_iter()
                    .map(|position| Vertex { position, normal: [0.0, 0.0, 1.0], uv: [0.0; 2] })
                    .collect(),
                ..Mesh::default()
            };
            let (middle, floor, unit, old_orbit) = former_mesh_framing(&mesh);
            let bounds = mesh.bounds();
            let new_unit = Orbit::unit_from_bounds(bounds);
            let new_orbit = Orbit::framing_from_bounds(bounds, new_unit);
            assert_eq!(middle.map(framing_value_bits), new_orbit.target.map(framing_value_bits));
            assert_eq!(framing_value_bits(floor), framing_value_bits(bounds.map_or(-1.0, |(lo, _)| lo[1])));
            assert_eq!(framing_value_bits(unit), framing_value_bits(new_unit));
            assert_eq!(framing_orbit_bits(old_orbit), framing_orbit_bits(new_orbit));
            // The existing public entry points retain their exact results too.
            assert_eq!(framing_value_bits(Orbit::unit(&mesh)), framing_value_bits(unit));
            assert_eq!(framing_orbit_bits(Orbit::framing(&mesh)), framing_orbit_bits(old_orbit));
        };
        for positions in [
            vec![],
            vec![[-0.0, 0.0, -0.0]],
            vec![[0.0, -0.0, 0.0], [-0.0, 0.0, -0.0]],
            vec![[3.0, -8.0, -0.125], [20.0, -1.0, 2.0], [-5.0, -11.0, 0.0]],
            vec![[1e-12, -1e-12, 0.0], [2e-12, 1e-12, -1e-12]],
            vec![[f32::MAX, -f32::MAX, 4.0], [f32::MAX / 2.0, 0.0, -f32::MAX]],
            // Preserve the old arithmetic behavior of the public wrappers even
            // for arbitrary malformed synthetic Mesh values; no GPU uses these.
            vec![[f32::from_bits(0x7fc01234), -0.0, f32::INFINITY]],
            vec![[f32::NAN, 2.0, 3.0], [0.0, f32::NEG_INFINITY, f32::NAN]],
        ] {
            check(positions);
        }
        let mut seed = 0x122e15a5u32;
        for n in 0..128 {
            let positions = (0..(n * 17) % 513)
                .map(|_| {
                    std::array::from_fn::<_, 3, _>(|i| {
                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                        let v = (seed as i32) as f32 / 100000.0;
                        v * [1.0, 0.125, 17.0][i] + [3.0, -42.0, 17.0][i]
                    })
                })
                .collect();
            check(positions);
        }
    }

    #[test]
    fn native_mesh_constructor_single_framing_snapshot_keeps_model_and_studio_pixels() {
        use menrva_engine::mesh::{Part, Submesh, Vertex};
        let Ok(gpu) = Gpu::headless() else { return eprintln!("SKIPPED NATIVE MESH FRAMING SNAPSHOT GPU") };
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut mesh = Mesh::default();
        // Asymmetric and displaced, including an unreferenced vertex which the
        // former whole-mesh bounds also include. Two visible colored triangles.
        for (part, positions) in [
            [[-6.0, -4.0, 0.0], [0.0, -4.0, 0.0], [-3.0, 5.0, 0.0]],
            [[1.0, -3.0, 1.0], [9.0, -3.0, 1.0], [5.0, 5.0, 1.0]],
        ]
        .into_iter()
        .enumerate()
        {
            let base = mesh.vertices.len() as u32;
            for (position, uv) in positions.into_iter().zip([[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]]) {
                mesh.vertices.push(Vertex { position, normal: [0.0, 0.0, 1.0], uv });
            }
            let name = format!("part {part}");
            mesh.triangles.push([base, base + 1, base + 2]);
            mesh.parts.push(Part { material: name.clone(), first: part, count: 1 });
            mesh.submeshes.push(Submesh { name, part, first: part, count: 1 });
        }
        mesh.vertices.push(Vertex { position: [13.0, 7.0, -6.0], normal: [0.0, 0.0, 1.0], uv: [0.0; 2] });
        let (middle, floor, unit, orbit) = former_mesh_framing(&mesh);
        let mut view = MeshView::with_samples(&gpu, &mesh, 16, format, 1);
        assert_eq!(view.middle.map(f32::to_bits), middle.map(f32::to_bits));
        assert_eq!(view.floor.to_bits(), floor.to_bits());
        assert_eq!(view.unit.to_bits(), unit.to_bits());
        assert_eq!(framing_orbit_bits(view.orbit), framing_orbit_bits(orbit));
        assert_eq!(
            framing_orbit_bits(view.studio_orbit()),
            framing_orbit_bits(Orbit {
                target: middle,
                rotation: Orbit::rotation_of(0.0, STUDIO_PITCH),
                distance: STUDIO_DISTANCE * unit,
                fov: FIELD_OF_VIEW
            })
        );
        view.show_environment(&gpu, false);
        assert!(view.set_albedo(&gpu, 0, &[192u8, 48, 90, 255].repeat(16 * 16)));
        assert!(view.set_albedo(&gpu, 1, &[30u8, 164, 108, 255].repeat(16 * 16)));
        let model = |view: &mut MeshView| view.picture(&gpu, 160, 120, [0.0; 4]).unwrap();
        let target = gpu.texture(&wgpu::TextureDescriptor {
            label: Some("native single model framing studio"),
            size: wgpu::Extent3d { width: 160, height: 120, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let surface = target.create_view(&Default::default());
        let studio = |view: &mut MeshView| {
            let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("native framing studio render"),
            });
            let orbit = view.studio_orbit();
            view.render_studio(&gpu, &mut encoder, &surface, 160, 120, [0.12, 0.17, 0.25, 1.0], orbit);
            gpu.queue.submit([encoder.finish()]);
            read_texture(&gpu, &target, 160, 120).unwrap()
        };
        let first = model(&mut view);
        assert!(first.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
        assert!(first.as_chunks::<4>().0.iter().any(|p| p[3] == 0));
        let first_studio = studio(&mut view);
        assert!(first_studio.as_chunks::<4>().0.iter().any(|p| p != &first_studio[..4]));

        // Re-render using the independently computed old constructor fields
        // explicitly installed as the camera/floor/light inputs.
        view.middle = middle;
        view.floor = floor;
        view.unit = unit;
        view.orbit = orbit;
        assert_eq!(model(&mut view), first);
        assert_eq!(studio(&mut view), first_studio);
        assert_eq!(gpu.errors(), 0);
        eprintln!("ACTUAL MESH FRAMING SNAPSHOT NATIVE EXECUTED: model and studio full RGBA, exact former fields");
    }

    #[test]
    fn native_background_free_model_captures_keep_the_same_backdrop_pipeline_and_exact_pixels() {
        use menrva_engine::mesh::{Part, Submesh, Vertex};
        let Ok(gpu) = Gpu::headless() else { return eprintln!("SKIPPED NATIVE CAPTURE BACKDROP GPU") };
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut mesh = Mesh::default();
        for (part, positions) in [
            [[-2.0, -1.0, 0.0], [-0.15, -0.8, 0.0], [-1.2, 1.0, 0.0]],
            [[0.15, -1.0, 0.25], [2.0, -0.7, 0.25], [1.0, 0.9, 0.25]],
        ]
        .into_iter()
        .enumerate()
        {
            let first = mesh.vertices.len() as u32;
            for (position, uv) in positions.into_iter().zip([[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]]) {
                mesh.vertices.push(Vertex { position, normal: [0.0, 0.0, 1.0], uv });
            }
            let name = format!("part {part}");
            mesh.triangles.push([first, first + 1, first + 2]);
            mesh.parts.push(Part { material: name.clone(), first: part, count: 1 });
            mesh.submeshes.push(Submesh { name, part, first: part, count: 1 });
        }
        let mut view = MeshView::with_samples(&gpu, &mesh, 16, format, 1);
        assert!(view.set_albedo(&gpu, 0, &[180u8, 51, 79, 255].repeat(16 * 16)));
        assert!(view.set_albedo(&gpu, 1, &[38u8, 165, 106, 255].repeat(16 * 16)));
        let grid = Some(SurroundGrid {
            spacing: 8.0,
            origin: [2.0, 3.0],
            top: 0.0,
            width: 1.0,
            color: [0.2, 0.3, 0.4],
            ..Default::default()
        });
        view.set_grid(grid);
        let convert = Some([[0.9, 0.1, 0.0], [0.0, 0.85, 0.15], [0.05, 0.0, 0.95]]);
        view.set_convert(convert);
        let camera = view.orbit;

        // This is the previous capture ownership sequence, with a receipt at
        // its actual GPU pipeline constructor. The real renderer, bind
        // groups, target format/readback and shaders are identical in both
        // arms; no fake pixels or inferred renderer timing.
        let former = |view: &mut MeshView, orbit, w, h, clear, environment: bool| {
            let kept = (view.orbit, view.grid.take(), view.backdrop.is_some());
            view.orbit = orbit;
            if !environment {
                view.backdrop = None;
            }
            let picture = view.picture(&gpu, w, h, clear).unwrap();
            view.orbit = kept.0;
            view.grid = kept.1;
            let rebuilt = kept.2 && view.backdrop.is_none();
            if rebuilt {
                view.backdrop = Some(MeshView::backdrop_pipeline(&gpu, &view.view_layout, view.format, view.samples));
            }
            (picture, rebuilt)
        };
        let clear = [0.0; 4];
        let mut old_rebuilds = 0usize;
        let mut retained_backdrops = 0usize;
        for shown in [true, false, true] {
            view.show_environment(&gpu, shown);
            for hidden in [false, true] {
                view.set_hidden(1, hidden);
                let viewport = view.picture(&gpu, 100, 84, clear).unwrap();
                for (w, h, environment, yaw) in
                    [(96, 64, false, 0.15), (64, 96, false, -0.21), (88, 88, true, 0.12), (120, 80, false, 0.37)]
                {
                    let orbit = view.upright_orbit(yaw, 0.1, 6.5);
                    let retained = view.backdrop.clone();
                    let actual = view.picture_from(&gpu, orbit, w, h, clear, environment).unwrap();
                    assert_eq!(actual.len(), (w * h * 4) as usize);
                    assert!(actual.as_chunks::<4>().0.iter().any(|p| p[3] == 255), "actual visible model");
                    assert_eq!(actual[3], if shown && environment { 255 } else { 0 });
                    // wgpu's actual RenderPipeline handle identity, not an
                    // equality of descriptors or assumptions about a driver cache.
                    assert_eq!(view.backdrop, retained);
                    if shown && !environment {
                        retained_backdrops += 1;
                    }
                    assert_eq!((view.orbit, view.grid, view.convert), (camera, grid, convert));
                    assert_eq!(view.hidden, [false, hidden]);
                    let (expected, rebuilt) = former(&mut view, orbit, w, h, clear, environment);
                    assert_eq!(actual, expected, "full RGBA {shown}/{hidden}/{environment}/{w}/{h}");
                    assert_eq!(rebuilt, shown && !environment);
                    if rebuilt {
                        old_rebuilds += 1;
                        assert_ne!(view.backdrop, retained, "former capture constructed a different real pipeline");
                    } else {
                        assert_eq!(view.backdrop, retained);
                    }
                    assert_eq!((view.orbit, view.grid, view.convert), (camera, grid, convert));
                    assert_eq!(view.hidden, [false, hidden]);
                    assert_eq!(view.picture(&gpu, 100, 84, clear).unwrap(), viewport, "viewport unchanged");
                }
            }
        }
        assert_eq!((old_rebuilds, retained_backdrops), (12, 12));
        assert_eq!(gpu.errors(), 0);
        eprintln!("NATIVE CAPTURE BACKDROP EXECUTED: 24 full images, 12 former rebuilds, 12 exact retained handles");
    }

    /// Reconstruct just the former unconditional optional sample expressions
    /// from the exact shader. All other source and real pipeline state are shared.
    #[test]
    fn actual_mesh_optional_surface_samples_preserve_former_shader_pixels() {
        use wgpu::naga;
        let revised = include_str!("shaders/mesh.wgsl");
        let replace = |source: &str, now: &str, former: &str| {
            assert_eq!(source.matches(now).count(), 1, "the exact optional-map test anchor changed");
            source.replacen(now, former, 1)
        };
        let former = replace(
            revised,
            "    // The map flags are uniforms of this part's draw. Keep implicit derivatives,\n    // including the original sampler and coordinates, for every present map.\n    var reach = 1.0;\n    if (part.material.w > 0.5) {\n        reach = textureSample(occlusion_map, albedo_smp, i.inside).r;\n    }",
            "    let bump = textureSample(normal_map, albedo_smp, i.inside).rgb;\n    let occlusion = textureSample(occlusion_map, albedo_smp, i.inside).r;",
        );
        let former = replace(
            &former,
            "    if (part.material.z > 0.5) {\n        let bump = textureSample(normal_map, albedo_smp, i.inside).rgb;\n        n = bent(n, bump, dp1, dp2, duv1, duv2);\n    }",
            "    if (part.material.z > 0.5) {\n        n = bent(n, bump, dp1, dp2, duv1, duv2);\n    }",
        );
        let former = replace(
            &former,
            "    // the environment's light kept out of creases\n    return finish(lo + ambient * reach);",
            "    // the environment's light kept out of creases\n    let reach = select(1.0, occlusion, part.material.w > 0.5);\n    return finish(lo + ambient * reach);",
        );
        assert_ne!(former, revised);
        // The pinned Naga validates derivative uniformity on the complete real
        // shader even on a test host without a usable GPU. No diagnostic override.
        for (name, source) in [("former", former.as_str()), ("revised", revised)] {
            let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|error| panic!("{name}: {error:?}"));
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                .validate(&module)
                .unwrap_or_else(|error| panic!("{name}: {error:?}"));
        }
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE OPTIONAL MAP GPU (actual WGSL parsed/validated)");
        };
        // Four adjacent, independently bound parts. Repeating/mirrored UVs,
        // patterned data and slanted/minified views test genuine implicit
        // filtering rather than a constant texture's trivial result.
        use std::fmt::Write as _;
        let mut obj = String::from("vt 0 0\nvt 2.75 0\nvt 2.75 1.5\nvt 0 1.5\nvn 0 0 1\n");
        for part in 0..4u32 {
            let x = -2.0 + 2.0 * (part % 2) as f32;
            let y = -2.0 + 2.0 * (part / 2) as f32;
            let i = part * 4 + 1;
            writeln!(obj, "v {x} {y} 0\nv {} {y} 0\nv {} {} 0\nv {x} {} 0", x + 2.0, x + 2.0, y + 2.0, y + 2.0)
                .unwrap();
            let uv = if part % 2 == 0 { [1, 2, 3, 4] } else { [2, 1, 4, 3] };
            writeln!(
                obj,
                "usemtl p{part}\nf {i}/{}/1 {}/{}/1 {}/{}/1 {}/{}/1",
                uv[0],
                i + 1,
                uv[1],
                i + 2,
                uv[2],
                i + 3,
                uv[3]
            )
            .unwrap();
        }
        let mesh = menrva_engine::mesh::read_obj(&obj, None).unwrap();
        assert_eq!(mesh.parts.len(), 4);
        const MAP: u32 = 32;
        let normal: Vec<_> = (0..MAP * MAP)
            .flat_map(|i| {
                let x = i % MAP;
                let y = i / MAP;
                let [r, g, b] = [[218u8, 128, 218], [38, 128, 218], [128, 128, 255], [127, 128, 127]]
                    [((x / 3 + y / 5) % 4) as usize];
                [r, g, b, ((x + y) * 3 % 256) as u8]
            })
            .collect();
        let ao: Vec<_> = (0..MAP * MAP)
            .flat_map(|i| {
                let x = i % MAP;
                let y = i / MAP;
                [[0u8, 64, 192, 255][((x / 2 + y / 3) % 4) as usize], 79, 211, ((x + y) * 5 % 256) as u8]
            })
            .collect();
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut samples = vec![1, live_samples(&gpu, format)];
        samples.dedup();
        let clear = [0.13, 0.19, 0.27, 0.0];
        for samples in samples {
            let mut view = MeshView::with_samples(&gpu, &mesh, MAP, format, samples);
            let current_pipeline = view.pipeline.clone();
            let former_pipeline =
                MeshView::mesh_pipeline(&gpu, &view.view_layout, &view.part_layout, format, samples, &former);
            for part in 0..4 {
                view.set_base(&gpu, part, [0.2 + part as f32 * 0.13, 0.7 - part as f32 * 0.1, 0.4]);
                view.set_material(&gpu, part, 0.23 + part as f32 * 0.22, part as f32 * 0.21);
            }
            view.lights = vec![Light { place: [2.0, 3.0, 3.0], color: [1.0, 0.85, 0.7], intensity: 0.6 }];
            view.show_environment(&gpu, false);
            let compare_picture = |view: &mut MeshView, orbit: Orbit, w: u32, h: u32| {
                view.pipeline = former_pipeline.clone();
                let old = view.picture_from(&gpu, orbit, w, h, clear, false).unwrap();
                view.pipeline = current_pipeline.clone();
                let new = view.picture_from(&gpu, orbit, w, h, clear, false).unwrap();
                assert_eq!(old, new, "same real view, full RGBA samples={samples} size={w}x{h}");
                assert!(new.as_chunks::<4>().0.iter().any(|p| p[3] > 0), "real visible model");
                new
            };
            let control_orbit = view.upright_orbit(0.0, 0.0, 6.0);
            // Actual absent and present controls, not only equal pictures of
            // a blank view; both optional maps alter genuine shaded pixels.
            let absent = compare_picture(&mut view, control_orbit, 97, 81);
            for part in 0..4 {
                view.set_surface_map(&gpu, part, SurfaceMap::Normal, Some((MAP, &normal)));
            }
            let normal_only = compare_picture(&mut view, control_orbit, 97, 81);
            assert_ne!(normal_only, absent, "normal data really reaches lighting");
            for part in 0..4 {
                view.set_surface_map(&gpu, part, SurfaceMap::Normal, None);
                view.set_surface_map(&gpu, part, SurfaceMap::Occlusion, Some((MAP, &ao)));
            }
            let ao_only = compare_picture(&mut view, control_orbit, 97, 81);
            assert_ne!(ao_only, absent, "occlusion data really reaches ambient");
            // Every draw-uniform flag combination is present in each picture,
            // rotates through every material, and is sampled at multiple sizes.
            for shift in 0..4 {
                for part in 0..4 {
                    let mask = (part + shift) % 4;
                    view.set_surface_map(
                        &gpu,
                        part,
                        SurfaceMap::Normal,
                        (mask & 1 != 0).then_some((MAP, normal.as_slice())),
                    );
                    view.set_surface_map(
                        &gpu,
                        part,
                        SurfaceMap::Occlusion,
                        (mask & 2 != 0).then_some((MAP, ao.as_slice())),
                    );
                }
                for (yaw, pitch, dist, w, h) in
                    [(0.0, 0.0, 6.0, 101, 87), (0.58, 0.35, 7.0, 113, 79), (-0.41, 0.22, 13.0, 67, 61)]
                {
                    let orbit = view.upright_orbit(yaw, pitch, dist);
                    compare_picture(&mut view, orbit, w, h);
                }
            }
            // Same model pipeline is also used in the actual Lighting Studio.
            let studio = view.studio_orbit();
            let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("paired optional surface sample Studio"),
                size: wgpu::Extent3d { width: 113, height: 97, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let target_view = target.create_view(&Default::default());
            let draw_studio = |view: &mut MeshView| {
                let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("actual optional sample Studio control"),
                });
                view.render_studio(&gpu, &mut encoder, &target_view, 113, 97, [0.13, 0.19, 0.27, 1.0], studio);
                gpu.queue.submit([encoder.finish()]);
                read_texture(&gpu, &target, 113, 97).unwrap()
            };
            view.pipeline = former_pipeline.clone();
            let old = draw_studio(&mut view);
            view.pipeline = current_pipeline.clone();
            assert_eq!(draw_studio(&mut view), old);
            assert_eq!(gpu.errors(), 0);
        }
    }

    #[test]
    fn actual_painted_material_channels_reuse_only_the_current_exact_composite_view() {
        use menrva_engine::document::Document;
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE MODEL CHANNEL BIND GPU");
        };
        const SIDE: u32 = 16;
        let mesh = menrva_engine::mesh::read_obj(
            "v -2 -1 0\nv 0 -1 0\nv 0 1 0\nv -2 1 0\nv 2 -1 0\nv 2 1 0\n\
             vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nusemtl A\nf 1/1 2/2 3/3 4/4\nusemtl B\nf 2/1 5/2 6/3 3/4\n",
            None,
        )
        .unwrap();
        assert_eq!(mesh.parts.len(), 2);
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut view = MeshView::with_samples(&gpu, &mesh, SIDE, format, 1);
        view.show_environment(&gpu, false);
        view.set_base(&gpu, 0, [0.78, 0.34, 0.13]);
        view.set_base(&gpu, 1, [0.21, 0.52, 0.73]);
        view.set_material(&gpu, 0, 0.74, 0.35);
        view.set_material(&gpu, 1, 0.55, 0.15);
        view.orbit = view.upright_orbit(0.13, 0.07, 6.0);
        view.lights = vec![Light { place: [0.0, 0.0, 8.0], color: [1.0; 3], intensity: 0.36 }];
        let clear = [0.0; 4];
        let picture = |view: &mut MeshView| view.picture(&gpu, 121, 81, clear).unwrap();
        let plain = picture(&mut view);
        assert!(plain.as_chunks::<4>().0.iter().any(|p| p[3] == 255));

        let new_canvas = || {
            let mut doc = Document::new(SIDE, SIDE);
            doc.background_visible = false;
            let canvas = crate::Canvas::new(&gpu, &doc).unwrap();
            (canvas, doc)
        };
        let pixels = |grey: u8| [grey, grey, grey, 255].repeat((SIDE * SIDE) as usize);
        let edit = |canvas: &mut crate::Canvas, doc: &mut Document, grey: u8| {
            let old_count = canvas.composites();
            canvas.write_layer(doc.current(), pixels(grey));
            canvas.render(&gpu, doc, None);
            assert!(canvas.composites() > old_count, "actual material canvas composited anew");
            assert_eq!(canvas.read_composite(&gpu).unwrap(), pixels(grey));
        };
        // The actual former setter always rebuilt the complete part bind
        // from its exact current slots. Compare that native descriptor and
        // actual pixels without replacing any material data or canvas state.
        let eager_pair = |view: &mut MeshView, part: usize| {
            let current = picture(view);
            let old = view.parts[part].bind.clone();
            let p = &view.parts[part];
            let eager = part_bind(&gpu.device, &view.part_layout, &view.sampler, &p.views, &p.uniform);
            assert_ne!(eager, old);
            view.parts[part].bind = eager;
            let former = picture(view);
            assert_eq!(former, current, "actual former eager part bind and current live view");
            view.parts[part].bind = old;
            current
        };
        let initial_a = view.parts[0].bind.clone();
        let initial_b = view.parts[1].bind.clone();
        let (mut rough, mut rough_doc) = new_canvas();
        edit(&mut rough, &mut rough_doc, 32);
        let rough_view = rough.composite_view().clone();
        view.set_channel_view(&gpu, 0, 1, Some(rough.composite_view()));
        let rough_bind = view.parts[0].bind.clone();
        assert_ne!(rough_bind, initial_a);
        assert_eq!(view.parts[1].bind, initial_b);
        let smooth = eager_pair(&mut view, 0);
        assert_ne!(smooth, plain, "actual painted roughness affects rendered geometry");

        edit(&mut rough, &mut rough_doc, 220);
        assert_eq!(rough.composite_view(), &rough_view);
        view.set_channel_view(&gpu, 0, 1, Some(rough.composite_view()));
        assert_eq!(view.parts[0].bind, rough_bind, "same live view needs no new group");
        let coarse = eager_pair(&mut view, 0);
        assert_ne!(coarse, smooth, "changed same-view roughness is read by the retained group");

        for undo in [true, false] {
            let old_count = rough.composites();
            if undo {
                assert!(rough.undo_step().is_some());
                rough.undo();
            } else {
                assert!(rough.redo_step().is_some());
                rough.redo();
            }
            rough.render(&gpu, &mut rough_doc, None);
            assert!(rough.composites() > old_count);
            assert_eq!(rough.composite_view(), &rough_view);
            assert_eq!(rough.read_composite(&gpu).unwrap(), pixels(if undo { 32 } else { 220 }));
            view.set_channel_view(&gpu, 0, 1, Some(rough.composite_view()));
            assert_eq!(view.parts[0].bind, rough_bind);
            let expected = if undo { &smooth } else { &coarse };
            assert_eq!(&picture(&mut view), expected);
        }

        let (mut metal, mut metal_doc) = new_canvas();
        edit(&mut metal, &mut metal_doc, 0);
        let metal_view = metal.composite_view().clone();
        view.set_channel_view(&gpu, 0, 2, Some(&metal_view));
        let both = view.parts[0].bind.clone();
        assert_ne!(both, rough_bind);
        assert_eq!(view.parts[0].views[1], rough_view);
        let dielectric = eager_pair(&mut view, 0);
        edit(&mut metal, &mut metal_doc, 255);
        assert_eq!(metal.composite_view(), &metal_view);
        view.set_channel_view(&gpu, 0, 2, Some(metal.composite_view()));
        assert_eq!(view.parts[0].bind, both);
        // Calling the older unchanged roughness slot must keep the current
        // complete binding, not resurrect its earlier group without metal.
        view.set_channel_view(&gpu, 0, 1, Some(&rough_view));
        assert_eq!(view.parts[0].bind, both);
        let conductive = eager_pair(&mut view, 0);
        assert_ne!(conductive, dielectric, "actual painted metalness changes despite stable view");

        view.set_channel_view(&gpu, 1, 2, Some(&metal_view));
        let other = view.parts[1].bind.clone();
        assert_ne!(other, initial_b);
        assert_eq!(view.parts[0].bind, both);
        assert_eq!(view.parts[0].views[2], metal_view);
        let two_parts = eager_pair(&mut view, 1);

        // Equal bytes in a distinct Canvas are not equal view identity.
        // The other part and other channel keep their current exact owners.
        let (mut replacement, mut replacement_doc) = new_canvas();
        edit(&mut replacement, &mut replacement_doc, 220);
        assert_ne!(replacement.id(), rough.id());
        assert_ne!(replacement.composite_view(), &rough_view);
        assert_eq!(replacement.read_composite(&gpu).unwrap(), rough.read_composite(&gpu).unwrap());
        let replacement_view = replacement.composite_view().clone();
        view.set_channel_view(&gpu, 0, 1, Some(&replacement_view));
        let replaced = view.parts[0].bind.clone();
        assert_ne!(replaced, both);
        assert_eq!(view.parts[1].bind, other);
        assert_eq!(view.parts[0].views[1], replacement_view);
        assert_eq!(view.parts[0].views[2], metal_view);
        assert_eq!(eager_pair(&mut view, 0), two_parts);

        edit(&mut rough, &mut rough_doc, 5);
        assert_eq!(picture(&mut view), two_parts, "detached old roughness source cannot bleed into the new binding");
        edit(&mut replacement, &mut replacement_doc, 66);
        assert_eq!(replacement.composite_view(), &replacement_view);
        view.set_channel_view(&gpu, 0, 1, Some(&replacement_view));
        assert_eq!(view.parts[0].bind, replaced);
        assert_ne!(eager_pair(&mut view, 0), two_parts);

        // A deterministic unhealthy observation, not a simulated driver
        // fault: the actual setter must still attempt the former fresh
        // binding. Returning to a healthy observation keeps that new group.
        let before_retry = picture(&mut view);
        view.set_channel_view_with_health(&gpu, 0, 1, Some(&replacement_view), || false);
        let retry = view.parts[0].bind.clone();
        assert_ne!(retry, replaced);
        assert_eq!(picture(&mut view), before_retry);
        view.set_channel_view(&gpu, 0, 1, Some(&replacement_view));
        assert_eq!(view.parts[0].bind, retry);

        let owners = |view: &MeshView| view.parts.iter().map(|p| (p.views.clone(), p.bind.clone())).collect::<Vec<_>>();
        let before = owners(&view);
        let before_picture = picture(&mut view);
        for (part, channel) in [(usize::MAX, 1), (2, 2), (0, 0), (0, 3), (1, 4), (0, usize::MAX)] {
            view.set_channel_view(&gpu, part, channel, Some(&rough_view));
        }
        assert_eq!(owners(&view), before, "invalid channel or part cannot replace any view or group");
        assert_eq!(picture(&mut view), before_picture);
        let blank = view.blank.clone();
        for (part, channel) in [(0, 1), (0, 2), (1, 2)] {
            let before = view.parts[part].bind.clone();
            view.set_channel_view(&gpu, part, channel, None);
            let cleared = view.parts[part].bind.clone();
            assert_ne!(cleared, before, "real clear changes the bound source");
            assert_eq!(view.parts[part].views[channel], blank);
            view.set_channel_view(&gpu, part, channel, None);
            view.set_channel_view(&gpu, part, channel, Some(&blank));
            assert_eq!(view.parts[part].bind, cleared, "already blank is an exact binding no-op");
        }
        assert_eq!(picture(&mut view), plain);
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn actual_model_selection_bindings_follow_exact_mask_view_without_rebinding_each_frame() {
        use menrva_engine::document::Document;
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE MODEL SELECTION BIND GPU");
        };
        const SIDE: u32 = 32;
        let obj = "v -2 -1 0\nv 0 -1 0\nv 0 1 0\nv -2 1 0\nv 2 -1 0\nv 2 1 0\n\
                   vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nusemtl A\nf 1/1 2/2 3/3 4/4\nusemtl B\nf 2/1 5/2 6/3 3/4\n";
        let mesh = menrva_engine::mesh::read_obj(obj, None).unwrap();
        assert_eq!(mesh.parts.len(), 2);
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut view = MeshView::with_samples(&gpu, &mesh, SIDE, format, 1);
        view.set_base(&gpu, 0, [0.24, 0.53, 0.8]);
        view.set_base(&gpu, 1, [0.8, 0.41, 0.21]);
        view.orbit = view.upright_orbit(0.0, 0.0, 6.0);
        view.show_environment(&gpu, false);
        let clear = [0.13, 0.19, 0.27, 0.0];
        let plain = view.picture(&gpu, 101, 83, clear).unwrap();
        assert!(plain.as_chunks::<4>().0.iter().any(|p| p[3] == 255));

        let document = Document::new(SIDE, SIDE);
        let mut canvas = crate::Canvas::new(&gpu, &document).unwrap();
        let full = vec![255; (SIDE * SIDE) as usize];
        let partial: Vec<u8> = (0..SIDE * SIDE).map(|i| if i % SIDE < SIDE / 2 { 255 } else { 0 }).collect();
        canvas.set_selection(&gpu, Some(&full));
        let first = canvas.selection_view().unwrap().clone();
        let fill = SelectionLook::Fill([0.95, 0.1, 0.65]);
        view.selection = Some(ShownSelection { mask: first.clone(), part: 0, look: fill });

        let count = |view: &MeshView| view.selection_draw.as_ref().map_or(0, |d| d.bind_creations);
        let paired = |view: &mut MeshView, width: u32, height: u32, new_binds: usize| {
            let before = count(view);
            let actual = view.picture(&gpu, width, height, clear).unwrap();
            let after = count(view);
            assert_eq!(after - before, new_binds, "revised bind creation count");
            // Take the one real retained binding only for the former eager
            // comparator. Its ordinary production bind routine must now
            // recreate the exact same descriptor/resources on this same view.
            let kept = view.selection_draw.as_mut().unwrap().bound_mask.take();
            let former = view.picture(&gpu, width, height, clear).unwrap();
            assert_eq!(count(view) - after, 1, "one actual former binding per selected picture");
            assert_eq!(actual, former, "full actual RGBA with same mask, look and camera");
            view.selection_draw.as_mut().unwrap().bound_mask = kept;
            let shown = view.selection.as_ref().unwrap();
            let retained = &view.selection_draw.as_ref().unwrap().bound_mask.as_ref().unwrap().0;
            assert_eq!(retained, &shown.mask);
            actual
        };
        let filled = paired(&mut view, 101, 83, 1);
        assert_ne!(filled, plain, "actual selected-part overlay is visible");
        assert_eq!(paired(&mut view, 101, 83, 0), filled);

        // Actual Canvas selection updates coverage texture rows without
        // replacing its TextureView. Caching a mask's content/hash would
        // needlessly rebuild; caching a snapshot would render stale data.
        canvas.set_selection(&gpu, Some(&partial));
        assert_eq!(canvas.selection_view(), Some(&first));
        assert_eq!(canvas.selection(), Some(partial.as_slice()));
        let half = paired(&mut view, 101, 83, 0);
        assert_ne!(half, filled, "changed live coverage reaches retained binding");

        view.selection.as_mut().unwrap().look =
            SelectionLook::Stripes(crate::Stripes { period: 12.0, drift: 0.0, coverage: 0.7 });
        let still = paired(&mut view, 101, 83, 0);
        for drift in [3.0, 5.5, 8.0] {
            view.selection.as_mut().unwrap().look =
                SelectionLook::Stripes(crate::Stripes { period: 12.0, drift, coverage: 0.7 });
            let moving = paired(&mut view, 101, 83, 0);
            assert_ne!(moving, still, "the per-frame stripe uniform still advances");
        }
        view.orbit = view.upright_orbit(0.22, 0.1, 6.8);
        view.selection.as_mut().unwrap().look = SelectionLook::Tint([0.1, 0.8, 0.2]);
        view.selection.as_mut().unwrap().part = 1;
        paired(&mut view, 113, 79, 0);
        view.selection.as_mut().unwrap().look = fill;
        let same_pixels = paired(&mut view, 113, 79, 0);

        // Remove and recreate actual Canvas coverage with identical bytes:
        // texture content and dimensions are equal, but this is a new view.
        canvas.set_selection(&gpu, None);
        canvas.set_selection(&gpu, Some(&partial));
        let second = canvas.selection_view().unwrap().clone();
        assert_ne!(second, first);
        view.selection.as_mut().unwrap().mask = second.clone();
        assert_eq!(paired(&mut view, 113, 79, 1), same_pixels);
        assert_eq!(paired(&mut view, 113, 79, 0), same_pixels);

        // If a different mask becomes current during a Studio draw, the old
        // selection binding is released without making an unused new one.
        canvas.set_selection(&gpu, None);
        canvas.set_selection(&gpu, Some(&partial));
        let third = canvas.selection_view().unwrap().clone();
        assert_ne!(third, second);
        view.selection.as_mut().unwrap().mask = third.clone();
        let studio = view.studio_orbit();
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("selection cache Studio target"),
            size: wgpu::Extent3d { width: 83, height: 71, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let target_view = target.create_view(&Default::default());
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("selection cache Studio") });
        let before_studio = count(&view);
        view.render_studio(&gpu, &mut encoder, &target_view, 83, 71, [0.13, 0.19, 0.27, 1.0], studio);
        gpu.queue.submit([encoder.finish()]);
        assert_eq!(count(&view), before_studio);
        assert!(view.selection_draw.as_ref().unwrap().bound_mask.is_none());
        assert_eq!(paired(&mut view, 113, 79, 1), same_pixels);

        let before_clear = count(&view);
        view.selection = None;
        let cleared = view.picture(&gpu, 113, 79, clear).unwrap();
        assert_ne!(cleared, same_pixels);
        assert_eq!(count(&view), before_clear);
        assert!(
            view.selection_draw.as_ref().unwrap().bound_mask.is_none(),
            "deselection releases the retained GPU owner"
        );
        view.selection = Some(ShownSelection { mask: third, part: 1, look: fill });
        assert_eq!(paired(&mut view, 113, 79, 1), same_pixels, "same view after deselection binds again");
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn viewport_range_snapshot_keeps_exact_order_for_every_small_visibility_mask() {
        // Includes a part with no submeshes, a zero-count part and the former zipped
        // behavior when the visibility list is short. The real renderer always
        // supplies its model's current list.
        let parts = [(0u32, 9u32), (9, 6), (15, 0), (15, 3), (18, 3)];
        let subs = [(0usize, 0u32, 3u32), (0, 3, 3), (0, 6, 3), (1, 9, 3), (1, 12, 3), (4, 18, 3)];
        let mut scratch = DrawRanges::default();
        for n in 0..=subs.len() {
            for bits in 0..(1usize << n) {
                let hidden: Vec<_> = (0..n).map(|k| bits & (1 << k) != 0).collect();
                scratch.refill(parts.iter().copied(), &subs, &hidden);
                assert_eq!(scratch.spans.len(), parts.len());
                for (i, (first, count)) in parts.into_iter().enumerate() {
                    // The former actual shown_ranges predicate and collection.
                    let mine = || subs.iter().zip(&hidden).filter(|((at, _, _), _)| *at == i);
                    let old: Vec<_> = if !mine().any(|(_, &h)| h) {
                        std::iter::once(first..first + count).collect()
                    } else {
                        mine().filter(|(_, h)| !**h).map(|((_, first, count), _)| *first..*first + *count).collect()
                    };
                    assert_eq!(scratch.part(i), old.as_slice(), "part {i}, mask {bits}, len {n}");
                }
                assert!(scratch.part(parts.len()).is_empty());
                assert!(scratch.runs.len() <= parts.len() + subs.len());
            }
        }
        let retained = (scratch.spans.capacity(), scratch.runs.capacity());
        scratch.refill(std::iter::empty(), &[], &[]);
        assert!(scratch.spans.is_empty() && scratch.runs.is_empty());
        assert_eq!((scratch.spans.capacity(), scratch.runs.capacity()), retained);
    }

    #[test]
    fn viewport_visibility_snapshot_reuses_only_exact_flags_for_one_immutable_topology() {
        let parts = [(0u32, 9u32), (9, 6), (15, 0), (15, 3), (18, 3)];
        let subs = [(0usize, 0u32, 3u32), (0, 3, 3), (0, 6, 3), (1, 9, 3), (1, 12, 3), (4, 18, 3)];
        // Also exercise short visibility vectors, whose old predicate zips
        // only the admitted pairs, and an empty part/submesh topology.
        let states: Vec<Vec<bool>> = (0..=subs.len())
            .flat_map(|len| (0..1usize << len).map(move |bits| (0..len).map(|k| bits & (1 << k) != 0).collect()))
            .collect();
        let former = |part: usize, hidden: &[bool]| {
            let (first, count) = parts[part];
            let rows: Vec<_> = subs.iter().zip(hidden).filter(|((at, _, _), _)| *at == part).collect();
            if rows.iter().any(|(_, h)| **h) {
                rows.iter().filter(|(_, h)| !**h).map(|((_, first, count), _)| *first..*first + *count).collect()
            } else {
                std::iter::once(first..first + count).collect()
            }
        };
        let source_visits = |hidden: &[bool]| -> usize {
            let admitted = subs.len().min(hidden.len());
            // Count every row examined by the former per-part any() scan
            // and its full second scan when one hidden submesh was found.
            (0..parts.len())
                .map(|part| {
                    subs.iter()
                        .zip(hidden)
                        .position(|((at, _, _), h)| *at == part && *h)
                        .map_or(admitted, |i| i + 1 + admitted)
                })
                .sum()
        };
        for a in &states {
            for b in &states {
                let mut actual = DrawRanges::default();
                let mut old_key: Option<&[bool]> = None;
                for flags in [a, a, b, a, a] {
                    let rebuild = old_key != Some(flags.as_slice());
                    assert_eq!(actual.ensure(parts.iter().copied(), &subs, flags), rebuild);
                    assert_eq!(actual.source_visits, if rebuild { source_visits(flags) } else { 0 });
                    assert_eq!(actual.visibility.as_deref(), Some(flags.as_slice()));
                    for part in 0..parts.len() {
                        let expected: Vec<std::ops::Range<u32>> = former(part, flags);
                        assert_eq!(actual.part(part), expected.as_slice());
                    }
                    assert!(actual.part(parts.len()).is_empty());
                    old_key = Some(flags.as_slice());
                }
            }
        }
        let mut a = DrawRanges::default();
        let mut b = DrawRanges::default();
        assert!(a.ensure(std::iter::once((0, 3)), &[], &[]));
        assert!(b.ensure(std::iter::once((30, 6)), &[], &[]));
        assert_eq!(a.part(0).len(), 1);
        assert_eq!(a.part(0)[0], 0..3);
        assert_eq!(b.part(0).len(), 1);
        assert_eq!(b.part(0)[0], 30..36);
        assert!(!a.ensure(std::iter::once((0, 3)), &[], &[]));
        assert!(!b.ensure(std::iter::once((30, 6)), &[], &[]));
        let mut empty = DrawRanges::default();
        assert!(empty.ensure(std::iter::empty(), &[], &[]));
        assert!(!empty.ensure(std::iter::empty(), &[], &[]));
        assert!(empty.spans.is_empty() && empty.runs.is_empty());

        // Even a deliberately interrupted low-level rebuild laboratory
        // leaves no usable identity for a partly written range table.
        let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            a.refill(std::iter::once((10, 3)).chain(std::iter::once_with(|| panic!("test interruption"))), &[], &[]);
        }));
        assert!(interrupted.is_err());
        assert!(a.visibility.is_none());
        assert!(a.ensure(std::iter::once((0, 3)), &[], &[]));
        assert_eq!(a.part(0).len(), 1);
        assert_eq!(a.part(0)[0], 0..3);
    }

    #[test]
    fn native_viewport_reuses_flat_draw_ranges_with_exact_pixels_visibility_and_selection() {
        use menrva_engine::mesh::{Part, Submesh, Vertex};

        const PARTS: usize = 16;
        const SUBS: usize = 4;
        const SIDE: u32 = 16;
        let gpu = Gpu::headless().expect("native viewport range GPU required");
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut mesh = Mesh::default();
        // Sixteen differently painted material parts, in a world-space grid. Within each
        // part four disjoint visible triangles own distinct submesh runs. No occluded
        // duplicate vertices or fake image receipt: the paired views really rasterize it.
        for p in 0..PARTS {
            let first = mesh.triangles.len();
            for sub in 0..SUBS {
                let x = (p % 4) as f32 - 2.0 + (sub % 2) as f32 * 0.47;
                let y = (p / 4) as f32 - 2.0 + (sub / 2) as f32 * 0.47;
                let base = mesh.vertices.len() as u32;
                for (position, uv) in
                    [([x, y, 0.0], [0.0, 0.0]), ([x + 0.40, y, 0.0], [1.0, 0.0]), ([x, y + 0.40, 0.0], [0.0, 1.0])]
                {
                    mesh.vertices.push(Vertex { position, normal: [0.0, 0.0, 1.0], uv });
                }
                mesh.submeshes.push(Submesh {
                    name: format!("visible part {p} submesh {sub}"),
                    part: p,
                    first: mesh.triangles.len(),
                    count: 1,
                });
                mesh.triangles.push([base, base + 1, base + 2]);
            }
            mesh.parts.push(Part { material: format!("range material {p}"), first, count: SUBS });
        }
        let mut former = MeshView::new(&gpu, &mesh, SIDE, format);
        former.former_draw_ranges = true;
        let mut reused = MeshView::new(&gpu, &mesh, SIDE, format);
        for v in [&mut former, &mut reused] {
            v.show_environment(&gpu, false);
            for part in 0..PARTS {
                let rgba: Vec<u8> = (0..SIDE * SIDE)
                    .flat_map(|i| {
                        [
                            (39 + 11 * part + (i as usize % 17)) as u8,
                            (180 - 7 * part) as u8,
                            (22 + 13 * part) as u8,
                            255,
                        ]
                    })
                    .collect();
                assert!(v.set_albedo(&gpu, part, &rgba));
            }
        }

        struct Target {
            texture: wgpu::Texture,
            view: wgpu::TextureView,
            width: u32,
            height: u32,
        }
        impl Target {
            fn new(gpu: &Gpu, format: wgpu::TextureFormat, width: u32, height: u32) -> Self {
                let texture = gpu.texture(&wgpu::TextureDescriptor {
                    label: Some("native flat viewport range fixture"),
                    size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                let view = texture.create_view(&Default::default());
                Self { texture, view, width, height }
            }

            fn draw(&self, gpu: &Gpu, view: &mut MeshView, studio: Option<Orbit>) -> Vec<u8> {
                let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("actual paired viewport render"),
                });
                let clear = [0.13, 0.19, 0.27, 1.0];
                match studio {
                    Some(orbit) => {
                        view.render_studio(gpu, &mut encoder, &self.view, self.width, self.height, clear, orbit)
                    }
                    None => view.render(gpu, &mut encoder, &self.view, self.width, self.height, clear),
                }
                gpu.queue.submit([encoder.finish()]);
                read_texture(gpu, &self.texture, self.width, self.height).expect("actual viewport RGBA")
            }
        }

        fn paired(
            gpu: &Gpu,
            former: &mut MeshView,
            reused: &mut MeshView,
            target: &Target,
            studio: Option<Orbit>,
        ) -> Vec<u8> {
            let old = target.draw(gpu, former, studio);
            let new = target.draw(gpu, reused, studio);
            assert!(old == new, "actual same-device viewport bytes differ");
            let a = former.draw_range_work;
            let b = reused.draw_range_work;
            assert_eq!((a.parts, a.runs), (b.parts, b.runs));
            assert_eq!(b.former_outer_capacity, 0);
            assert_eq!(b.former_inner_owners, 0);
            assert_eq!(b.former_inner_capacity, 0);
            assert!(a.former_outer_capacity >= a.parts);
            assert!(a.former_inner_capacity >= a.runs);
            for part in 0..former.parts.len() {
                // Independent complete receipt of the former production predicate,
                // outside the instrumented draw work, including order and empty runs.
                assert_eq!(reused.draw_ranges.part(part), former.shown_ranges(part).as_slice());
            }
            assert!(reused.draw_ranges.part(former.parts.len()).is_empty());
            assert_eq!(gpu.errors(), 0);
            new
        }

        let large = Target::new(&gpu, format, 160, 144);
        let small = Target::new(&gpu, format, 72, 64);
        let all = paired(&gpu, &mut former, &mut reused, &large, None);
        assert!(all.as_chunks::<4>().0.iter().any(|p| p != &all[..4]), "actual geometry is visible");
        assert_eq!(former.draw_range_work.former_inner_owners, PARTS);
        assert_eq!(former.draw_range_work.runs, PARTS);
        assert!(reused.draw_range_work.snapshot_rebuilt);
        assert_eq!(reused.draw_range_work.snapshot_source_visits, PARTS * PARTS * SUBS);
        assert_eq!((reused.draw_range_work.spans_before, reused.draw_range_work.runs_before), (0, 0));
        let full_capacity = (reused.draw_range_work.spans_after, reused.draw_range_work.runs_after);
        assert!(full_capacity.0 >= PARTS && full_capacity.1 >= PARTS);
        for _ in 0..4 {
            assert!(paired(&gpu, &mut former, &mut reused, &large, None) == all);
            let w = reused.draw_range_work;
            assert!(!w.snapshot_rebuilt);
            assert_eq!(w.snapshot_source_visits, 0);
            assert_eq!((w.spans_before, w.runs_before), full_capacity);
            assert_eq!((w.spans_after, w.runs_after), full_capacity);
            assert_eq!(former.draw_range_work.former_inner_owners, PARTS, "former nested allocations per frame");
        }
        // The real former flat refill still examines the complete topology
        // by part, even for every one of the warm frames above. This is a
        // source-operation count, not a timer or an assertion about the GPU.
        let mut previous_flat = DrawRanges::default();
        previous_flat.refill(reused.parts.iter().map(|p| (p.first, p.count)), &reused.submeshes, &reused.hidden);
        assert_eq!(previous_flat.source_visits, PARTS * PARTS * SUBS);
        assert_eq!(previous_flat.runs, reused.draw_ranges.runs);
        let old_orbit = reused.orbit;
        for v in [&mut former, &mut reused] {
            for i in 0..PARTS * SUBS {
                v.set_hidden(i, false); // identical flags
            }
            v.set_hidden(usize::MAX, true); // invalid index
            v.set_painted(0, false); // lock affects painting, not shown runs
            v.orbit = Orbit { rotation: Orbit::rotation_of(0.31, 0.22), ..old_orbit };
        }
        // A changed camera, extent or paintability must not invalidate
        // the exact unchanged visible range owner.
        paired(&gpu, &mut former, &mut reused, &small, None);
        assert!(!reused.draw_range_work.snapshot_rebuilt);
        assert_eq!(reused.draw_range_work.snapshot_source_visits, 0);
        for v in [&mut former, &mut reused] {
            v.orbit = old_orbit;
            v.set_painted(0, true);
        }
        assert!(paired(&gpu, &mut former, &mut reused, &large, None) == all);
        assert!(!reused.draw_range_work.snapshot_rebuilt);
        assert_eq!((reused.draw_range_work.spans_after, reused.draw_range_work.runs_after), full_capacity);

        // Hiding a middle submesh in each part requires three separate drawn index
        // runs rather than a merged/full range. The exact same visible triangles
        // and draw order are used.
        for v in [&mut former, &mut reused] {
            for i in 0..PARTS * SUBS {
                v.set_hidden(i, i % SUBS == 1);
            }
        }
        let partial = paired(&gpu, &mut former, &mut reused, &large, None);
        assert!(partial != all);
        assert!(reused.draw_range_work.snapshot_rebuilt);
        assert!(reused.draw_range_work.snapshot_source_visits > PARTS * PARTS * SUBS);
        assert_eq!(reused.draw_range_work.runs, PARTS * (SUBS - 1));
        let partial_capacity = (reused.draw_range_work.spans_after, reused.draw_range_work.runs_after);
        assert!(partial_capacity.1 >= PARTS * (SUBS - 1));

        // Both model pass and selection overlay use the same per-part ranges.
        let selected_part = 3;
        let coverage = material_source(&gpu, SIDE, &vec![255; (SIDE * SIDE) as usize]).unwrap();
        for v in [&mut former, &mut reused] {
            v.selection = Some(ShownSelection {
                mask: coverage.clone(),
                part: selected_part,
                look: SelectionLook::Fill([0.9, 0.1, 0.8]),
            });
        }
        let selected = paired(&gpu, &mut former, &mut reused, &large, None);
        assert!(selected != partial, "real selected-part overlay draws");
        assert!(!reused.draw_range_work.snapshot_rebuilt);
        assert_eq!(reused.draw_range_work.snapshot_source_visits, 0);
        for v in [&mut former, &mut reused] {
            for i in selected_part * SUBS..(selected_part + 1) * SUBS {
                v.set_hidden(i, true);
            }
        }
        let hidden_selection = paired(&gpu, &mut former, &mut reused, &large, None);
        assert!(reused.draw_range_work.snapshot_rebuilt);
        assert!(reused.draw_ranges.part(selected_part).is_empty());
        for v in [&mut former, &mut reused] {
            v.selection = None;
        }
        assert!(paired(&gpu, &mut former, &mut reused, &large, None) == hidden_selection);
        assert!(!reused.draw_range_work.snapshot_rebuilt);
        for v in [&mut former, &mut reused] {
            for i in 0..PARTS * SUBS {
                v.set_hidden(i, true);
            }
        }
        let nothing = paired(&gpu, &mut former, &mut reused, &large, None);
        assert!(nothing.as_chunks::<4>().0.iter().all(|p| p == &nothing[..4]), "all meshes truly hidden");
        assert!(reused.draw_range_work.snapshot_rebuilt);
        assert_eq!(reused.draw_range_work.runs, 0);
        assert_eq!(former.draw_range_work.former_inner_owners, 0);
        assert_eq!((reused.draw_range_work.spans_after, reused.draw_range_work.runs_after), partial_capacity);

        // Restore the actual partial owner, draw its lighting studio and smaller
        // viewport without regenerating any nested ranges or changing pixels.
        for v in [&mut former, &mut reused] {
            for i in 0..PARTS * SUBS {
                v.set_hidden(i, i % SUBS == 1);
            }
        }
        assert!(paired(&gpu, &mut former, &mut reused, &large, None) == partial);
        let studio = former.studio_orbit();
        let light_studio = paired(&gpu, &mut former, &mut reused, &large, Some(studio));
        assert!(light_studio != partial);
        assert!(!reused.draw_range_work.snapshot_rebuilt);
        assert_eq!(reused.draw_range_work.snapshot_source_visits, 0);
        paired(&gpu, &mut former, &mut reused, &small, None);
        assert!(!reused.draw_range_work.snapshot_rebuilt);
        assert_eq!((reused.draw_range_work.spans_after, reused.draw_range_work.runs_after), partial_capacity);

        // An actual submesh picture temporarily hides all other meshes, then restores
        // the original hidden vector. A previously hidden index deliberately becomes
        // visible for that picture only. Its next normal draw must not reuse stale runs.
        let old_picture = former.submesh_picture(&gpu, 1, 64).unwrap();
        let new_picture = reused.submesh_picture(&gpu, 1, 64).unwrap();
        assert!(old_picture == new_picture);
        assert!(new_picture.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
        assert_eq!(former.draw_range_work.runs, 1);
        assert_eq!(reused.draw_range_work.runs, 1);
        assert!(reused.draw_range_work.snapshot_rebuilt);
        assert_eq!((reused.draw_range_work.spans_after, reused.draw_range_work.runs_after), partial_capacity);
        assert!(paired(&gpu, &mut former, &mut reused, &large, None) == partial);
        assert!(reused.draw_range_work.snapshot_rebuilt, "temporary isolated row must not own restored viewport");
        assert!(paired(&gpu, &mut former, &mut reused, &large, None) == partial);
        assert!(!reused.draw_range_work.snapshot_rebuilt);
        assert_eq!(reused.draw_range_work.snapshot_source_visits, 0);
        assert_eq!((reused.draw_range_work.spans_before, reused.draw_range_work.runs_before), partial_capacity);
        assert_eq!((reused.draw_range_work.spans_after, reused.draw_range_work.runs_after), partial_capacity);
        assert_eq!(gpu.errors(), 0);
        println!("NATIVE VIEWPORT FLAT RANGE RETAINED CAPACITY AND EXACT RGBA EXECUTED");
    }

    // The former actual expansion and both folds, independent of the streaming helper.
    fn former_submesh_framing(positions: &[[f32; 3]], tris: &[[u32; 3]]) -> ([f32; 3], f32, usize) {
        let corners: Vec<[f32; 3]> =
            tris.iter().flatten().filter_map(|&i| positions.get(i as usize).copied()).collect();
        let (lo, hi) = corners.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), p| {
            ([lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])], [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])])
        });
        let middle = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        let reach = corners
            .iter()
            .map(|p| ((p[0] - middle[0]).powi(2) + (p[1] - middle[1]).powi(2) + (p[2] - middle[2]).powi(2)).sqrt())
            .fold(0.0f32, f32::max)
            .max(1e-6);
        (middle, reach, corners.len())
    }

    #[test]
    fn submesh_two_streamed_corner_passes_keep_former_framing_bits_and_invalid_corner_policy() {
        let check = |positions: &[[f32; 3]], tris: &[[u32; 3]]| {
            let (middle, reach, copied) = former_submesh_framing(positions, tris);
            let (m, r) = MeshView::submesh_framing(positions, tris);
            assert_eq!(m.map(framing_value_bits), middle.map(framing_value_bits));
            assert_eq!(framing_value_bits(r), framing_value_bits(reach));
            assert_eq!(copied, tris.iter().flatten().filter(|&&i| (i as usize) < positions.len()).count());
        };
        check(&[], &[]);
        check(&[], &[[0, 1, u32::MAX]]);
        check(&[[2.0, -3.0, 4.0]], &[]);
        check(&[[-0.0, 0.0, -0.0], [0.0, -0.0, 0.0]], &[[0, 1, 0], [1, 0, 1]]);
        check(&[[3.0, 4.0, 5.0]], &[[1, u32::MAX, 0], [0, 0, 99]]);
        check(&[[1e-12, 0.0, 1e-12], [-1e-12, 1e-12, 0.0]], &[[1, 0, 1]]);
        check(&[[f32::MAX, -f32::MAX, 1.0], [f32::MAX / 2.0, 0.0, -f32::MAX]], &[[0, 1, 0]]);
        // Synthetic malformed values never submitted to the GPU.
        check(&[[f32::NAN, -0.0, f32::INFINITY], [0.0, f32::NEG_INFINITY, f32::NAN]], &[[0, 1, 23]]);
        let mut seed = 0x126ca55u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed
        };
        let mut copied = 0usize;
        for n in 0..256usize {
            let positions: Vec<_> = (0..n * 17 % 257)
                .map(|_| {
                    std::array::from_fn::<_, 3, _>(|k| {
                        (next() as i32) as f32 / 100_000.0 * [0.125, 17.0, 1.0][k] + [21.0, -4.0, 9.0][k]
                    })
                })
                .collect();
            let tris: Vec<_> =
                (0..n * 11 % 347).map(|_| std::array::from_fn(|_| next() % (positions.len() as u32 + 7))).collect();
            check(&positions, &tris);
            copied += former_submesh_framing(&positions, &tris).2;
        }
        assert_eq!(copied, 117_972); // deterministic admitted corners copied by the former helper
    }

    #[test]
    fn native_submesh_streamed_framing_matches_former_copied_corner_picture_and_restores_view() {
        use menrva_engine::mesh::{Part, Submesh, Vertex};
        let Ok(gpu) = Gpu::headless() else { return eprintln!("SKIPPED NATIVE SUBMESH STREAM FRAMING GPU") };
        let mut mesh = Mesh::default();
        // Two asymmetric, widely separated submeshes of the same material,
        // each with repeated corner indices. The unused vertex is deliberately
        // outside both runs, so reframing the whole material is detectably wrong.
        for (index, positions) in [
            [[-6.0, -2.0, 0.0], [-1.0, -1.2, 0.0], [-2.0, 3.0, 0.0], [-5.3, 1.3, 0.0]],
            [[2.0, -3.0, 0.25], [4.0, -2.5, 0.25], [7.0, 4.0, 0.25], [2.4, 2.0, 0.25]],
        ]
        .into_iter()
        .enumerate()
        {
            let first = mesh.vertices.len() as u32;
            for (position, uv) in positions.into_iter().zip([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]) {
                mesh.vertices.push(Vertex { position, normal: [0.0, 0.0, 1.0], uv });
            }
            mesh.triangles.extend([[first, first + 1, first + 2], [first, first + 2, first + 3]]);
            mesh.submeshes.push(Submesh { name: format!("row {index}"), part: 0, first: index * 2, count: 2 });
        }
        mesh.vertices.push(Vertex { position: [18.0, 5.0, -2.0], normal: [0.0, 0.0, 1.0], uv: [0.0; 2] });
        mesh.parts.push(Part { material: "shared".into(), first: 0, count: 4 });
        let mut view = MeshView::with_samples(&gpu, &mesh, 16, wgpu::TextureFormat::Rgba8Unorm, 1);
        let rgba: Vec<u8> = (0..16 * 16).flat_map(|i| [70 + (i % 31) as u8, 32 + (i % 101) as u8, 193, 255]).collect();
        assert!(view.set_albedo(&gpu, 0, &rgba));
        let grid = Some(SurroundGrid { spacing: 8.0, width: 1.0, color: [0.1, 0.3, 0.6], ..Default::default() });
        view.set_grid(grid);
        view.set_hidden(0, true);
        let backdrop = view.backdrop.clone();

        for (yaw, pitch, side) in [(0.0, 0.1, 64), (0.37, 0.21, 96), (-0.22, 0.13, 72)] {
            view.orbit = view.upright_orbit(yaw, pitch, 8.0);
            let camera = view.orbit;
            let viewport = view.picture(&gpu, 100, 80, [0.0; 4]).unwrap();
            let mut actual_rows = Vec::new();
            for index in [0usize, 1] {
                let (_, first, count) = view.submeshes[index];
                let tris = &view.triangles[first as usize / 3..(first + count) as usize / 3];
                let (middle, reach, copied) = former_submesh_framing(&view.positions, tris);
                assert_eq!(copied, 6, "the old vector copied shared corners too");
                let (m, r) = MeshView::submesh_framing(&view.positions, tris);
                assert_eq!(m.map(f32::to_bits), middle.map(f32::to_bits));
                assert_eq!(r.to_bits(), reach.to_bits());
                let actual = view.submesh_picture(&gpu, index, side).unwrap();
                assert_eq!(view.orbit, camera);
                assert_eq!(view.hidden, [true, false]);
                assert_eq!(view.backdrop, backdrop);
                assert_eq!(view.grid, grid);
                assert!(actual.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
                assert!(actual.as_chunks::<4>().0.iter().any(|p| p[3] == 0));

                // Actual old row-picture operation with the separately copied
                // corners; same render state and target, not a fake thumbnail.
                let kept = (view.orbit, view.hidden.clone(), view.backdrop.take(), view.grid.take());
                view.orbit =
                    Orbit { target: middle, distance: reach * 1.15 / (view.orbit.fov / 2.0).sin(), ..view.orbit };
                for (k, h) in view.hidden.iter_mut().enumerate() {
                    *h = k != index;
                }
                let expected = view.picture(&gpu, side, side, [0.0; 4]).unwrap();
                (view.orbit, view.hidden, view.backdrop, view.grid) = kept;
                assert_eq!(actual, expected);
                actual_rows.push(actual);
            }
            assert_ne!(actual_rows[0], actual_rows[1], "the two distinct objects of one material frame differently");
            assert_eq!(view.submesh_picture(&gpu, usize::MAX, side).unwrap(), vec![0; (side * side * 4) as usize]);
            assert_eq!(view.picture(&gpu, 100, 80, [0.0; 4]).unwrap(), viewport);
            assert_eq!(view.hidden, [true, false]);
            assert_eq!(view.backdrop, backdrop);
            assert_eq!(view.grid, grid);
        }
        assert_eq!(gpu.errors(), 0);
        eprintln!(
            "NATIVE SUBMESH STREAM FRAMING EXECUTED: 6 exact visible rows, malformed index, hidden owner and viewport"
        );
    }

    #[test]
    fn borrowed_mesh_index_upload_matches_flat_native_endian_bytes_and_original_storage() {
        assert_eq!(std::mem::size_of::<[u32; 3]>(), 3 * std::mem::size_of::<u32>());
        assert_eq!(std::mem::align_of::<[u32; 3]>(), std::mem::align_of::<u32>());
        let check = |tris: &[[u32; 3]]| {
            // Actual previous upload expression, plus an independent scalar
            // byte encoder for the original index order and the host endian.
            let old: Vec<u32> = tris.iter().flatten().copied().collect();
            let original = MeshView::triangle_index_bytes(tris);
            let scalar: Vec<u8> = tris.iter().flatten().flat_map(|v| v.to_ne_bytes()).collect();
            assert_eq!(original, bytemuck::cast_slice::<u32, u8>(&old));
            assert_eq!(original, scalar.as_slice());
            assert_eq!(original.len(), tris.len() * 3 * std::mem::size_of::<u32>());
            if !tris.is_empty() {
                assert_eq!(original.as_ptr(), tris.as_ptr().cast::<u8>());
            }
        };
        check(&[]);
        check(&[[0, 0x01020304, u32::MAX]]);
        check(&[[2, 0, 1], [3, 1, 0], [3, 3, 2]]);
        let mut seed = 0x12751adeu32;
        let mut triangles = 0usize;
        for n in 0..128usize {
            let tris: Vec<_> = (0..n * 17 % 1021)
                .map(|_| {
                    std::array::from_fn(|_| {
                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                        seed
                    })
                })
                .collect();
            check(&tris);
            triangles += tris.len();
        }
        assert_eq!(triangles, 62_622);
        // The upload happens after the existing importer admission and is
        // not an index repair/conversion. An invalid OBJ coordinate remains
        // rejected and an admitted OBJ retains the same raw u32 content.
        let obj = "v 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\n";
        let mesh = menrva_engine::mesh::read_obj(&format!("{obj}f 1/1 2/2 3/3\n"), None).unwrap();
        check(&mesh.triangles);
        assert!(menrva_engine::mesh::read_obj(&format!("{obj}f 1/1 2/2 4/3\n"), None).is_err());
    }

    #[test]
    fn native_borrowed_mesh_index_upload_matches_former_flat_buffer_full_rgba() {
        use menrva_engine::mesh::{Part, Submesh, Vertex};
        let Ok(gpu) = Gpu::headless() else { return eprintln!("SKIPPED NATIVE BORROWED MESH INDEX GPU") };
        let mut mesh = Mesh::default();
        // The two distinct material runs reference nonmonotonic indices,
        // share corners between triangles, and omit one distant vertex.
        for (position, uv) in [
            ([3.0, -1.0, 0.25], [1.0, 0.0]),
            ([-3.0, 1.3, 0.0], [0.0, 1.0]),
            ([-0.2, -1.3, 0.0], [1.0, 0.0]),
            ([8.0, 5.0, -3.0], [0.0, 0.0]),
            ([0.3, -1.2, 0.25], [0.0, 0.0]),
            ([-3.0, -1.0, 0.0], [0.0, 0.0]),
            ([0.2, 1.0, 0.25], [0.0, 1.0]),
            ([-0.4, 1.5, 0.0], [1.0, 1.0]),
            ([3.2, 1.6, 0.25], [1.0, 1.0]),
        ] {
            mesh.vertices.push(Vertex { position, normal: [0.0, 0.0, 1.0], uv });
        }
        mesh.triangles = vec![[5, 2, 7], [5, 7, 1], [4, 0, 8], [4, 8, 6]];
        for part in 0..2 {
            let material = format!("material {part}");
            mesh.parts.push(Part { material: material.clone(), first: part * 2, count: 2 });
            mesh.submeshes.push(Submesh { name: material, part, first: part * 2, count: 2 });
        }
        let mut view = MeshView::with_samples(&gpu, &mesh, 16, wgpu::TextureFormat::Rgba8Unorm, 1);
        view.show_environment(&gpu, false);
        for part in 0..2 {
            let pixels: Vec<u8> = (0..16 * 16)
                .flat_map(|i| [90 + (i % 33) as u8, 32 + 95 * part as u8 + (i % 17) as u8, 203 - 70 * part as u8, 255])
                .collect();
            assert!(view.set_albedo(&gpu, part, &pixels));
        }
        let borrowed = view.indices.clone();
        let flat: Vec<u32> = mesh.triangles.iter().flatten().copied().collect();
        let former = crate::canvas::buffer_init(
            &gpu.device,
            "mesh indices (former flat fixture)",
            bytemuck::cast_slice(&flat),
            wgpu::BufferUsages::INDEX,
        );
        assert_eq!((borrowed.size(), borrowed.usage()), (former.size(), former.usage()));
        assert_eq!(borrowed.size(), 48);
        assert_eq!(borrowed.usage(), wgpu::BufferUsages::INDEX);
        // An empty slice follows the exact same buffer_init padding (4
        // bytes), including the unusual empty case; no invalid mesh is drawn.
        let empty = crate::canvas::buffer_init(
            &gpu.device,
            "empty borrowed mesh index fixture",
            MeshView::triangle_index_bytes(&[]),
            wgpu::BufferUsages::INDEX,
        );
        let empty_flat: Vec<u32> = std::iter::empty::<[u32; 3]>().flatten().collect();
        let former_empty = crate::canvas::buffer_init(
            &gpu.device,
            "empty former mesh index fixture",
            bytemuck::cast_slice(&empty_flat),
            wgpu::BufferUsages::INDEX,
        );
        assert_eq!((empty.size(), empty.usage()), (former_empty.size(), former_empty.usage()));
        assert_eq!(empty.size(), wgpu::COPY_BUFFER_ALIGNMENT);

        let clear = [0.0; 4];
        let mut visible = None;
        for (w, h, yaw, hidden) in
            [(116, 84, 0.0, false), (116, 84, 0.0, true), (84, 116, 0.31, true), (104, 90, -0.2, false)]
        {
            view.orbit = view.upright_orbit(yaw, 0.1, 8.0);
            view.set_hidden(1, hidden);
            let owner = (view.orbit, view.hidden.clone());
            view.indices = borrowed.clone();
            let actual = view.picture(&gpu, w, h, clear).unwrap();
            view.indices = former.clone();
            let expected = view.picture(&gpu, w, h, clear).unwrap();
            assert_eq!(actual, expected);
            assert!(actual.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
            assert!(actual.as_chunks::<4>().0.iter().any(|p| p[3] == 0));
            if (w, h) == (116, 84) {
                if hidden {
                    assert_ne!(visible.as_ref().unwrap(), &actual, "same-size actual hide must change the picture");
                } else {
                    visible = Some(actual);
                }
            }
            assert_eq!((view.orbit, view.hidden.clone()), owner);
            for index in 0..2 {
                view.indices = borrowed.clone();
                let actual = view.submesh_picture(&gpu, index, 72).unwrap();
                view.indices = former.clone();
                let expected = view.submesh_picture(&gpu, index, 72).unwrap();
                assert_eq!(actual, expected);
                assert!(actual.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
                assert_eq!((view.orbit, view.hidden.clone()), owner);
            }
        }
        view.indices = borrowed;
        assert_eq!(gpu.errors(), 0);
        eprintln!("NATIVE BORROWED MESH INDICES EXECUTED: exact buffer size/usage, 4 viewport and 8 row images");
    }

    #[test]
    fn native_studio_light_worlds_are_collected_only_for_studio_without_changing_any_pixels() {
        use menrva_engine::mesh::{Part, Submesh, Vertex};
        let Ok(gpu) = Gpu::headless() else { return eprintln!("SKIPPED NATIVE STUDIO LIGHT WORLD SCRATCH GPU") };
        let mut mesh = Mesh::default();
        for (position, uv) in [
            ([-2.0, -1.0, 0.0], [0.0, 0.0]),
            ([2.3, -1.1, 0.0], [1.0, 0.0]),
            ([1.5, 1.5, 0.0], [1.0, 1.0]),
            ([-1.7, 1.1, 0.0], [0.0, 1.0]),
        ] {
            mesh.vertices.push(Vertex { position, normal: [0.0, 0.0, 1.0], uv });
        }
        mesh.triangles = vec![[0, 1, 2], [0, 2, 3]];
        mesh.parts.push(Part { material: "sheet".into(), first: 0, count: 2 });
        mesh.submeshes.push(Submesh { name: "sheet".into(), part: 0, first: 0, count: 2 });
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut view = MeshView::with_samples(&gpu, &mesh, 16, format, 1);
        view.show_environment(&gpu, false);
        assert!(view.set_albedo(&gpu, 0, &[182u8, 61, 102, 255].repeat(16 * 16)));
        view.orbit = view.upright_orbit(0.25, 0.12, 8.0);
        view.light_turn = Orbit::rotation_of(-0.16, 0.18);
        let target = gpu.texture(&wgpu::TextureDescriptor {
            label: Some("native studio light world scratch comparison"),
            size: wgpu::Extent3d { width: 128, height: 104, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let studio_target = target.create_view(&Default::default());
        let draw = |view: &mut MeshView, route| match route {
            0 => view.picture(&gpu, 116, 96, [0.0; 4]).unwrap(),
            1 => {
                let orbit = view.upright_orbit(-0.31, 0.1, 6.5);
                view.picture_from(&gpu, orbit, 96, 116, [0.0; 4], false).unwrap()
            }
            _ => {
                let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("actual studio light world scratch draw"),
                });
                let orbit = view.studio_orbit();
                view.render_studio(&gpu, &mut encoder, &studio_target, 128, 104, [0.12, 0.18, 0.25, 1.0], orbit);
                gpu.queue.submit([encoder.finish()]);
                read_texture(&gpu, &target, 128, 104).unwrap()
            }
        };

        let mut former_ordinary = (0usize, 0usize);
        let mut revised_ordinary = (0usize, 0usize);
        let mut studio_without_lights = None;
        // Zero, one, the admitted limit and a synthetic over-limit input
        // cover the exact preexisting take(MOST_LIGHTS) behavior.
        for count in [0usize, 1, MOST_LIGHTS, MOST_LIGHTS + 3] {
            view.lights = (0..count)
                .map(|i| {
                    let k = i as f32;
                    Light {
                        place: [-2.0 + k * 0.95, 2.5 + k * 0.23, 1.4 - k * 0.27],
                        color: [0.15 + 0.07 * k, 0.82 - 0.06 * k, 0.35 + 0.04 * k],
                        intensity: 0.44 + k * 0.02,
                    }
                })
                .collect();
            let owner = (view.orbit, view.lights.clone(), view.light_turn, view.hidden.clone(), view.backdrop.clone());
            let visits = count.min(MOST_LIGHTS);
            let former_work = (visits, usize::from(visits != 0));
            for route in 0..3 {
                // Only the old eager ownership switch differs: transforms,
                // vector construction, camera-space lighting and draw are the
                // exact same production functions.
                view.former_eager_studio_worlds = true;
                let former = draw(&mut view, route);
                assert_eq!(view.studio_world_work, former_work);
                view.former_eager_studio_worlds = false;
                let revised = draw(&mut view, route);
                assert_eq!(former, revised, "actual full RGBA route {route}, lights {count}");
                if route < 2 {
                    assert_eq!(view.studio_world_work, (0, 0));
                    former_ordinary.0 += former_work.0;
                    former_ordinary.1 += former_work.1;
                    revised_ordinary.0 += view.studio_world_work.0;
                    revised_ordinary.1 += view.studio_world_work.1;
                    assert!(revised.as_chunks::<4>().0.iter().any(|p| p[3] == 0));
                    assert!(revised.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
                } else {
                    assert_eq!(view.studio_world_work, former_work);
                    assert!(revised.as_chunks::<4>().0.iter().any(|p| p != &revised[..4]));
                    if count == 0 {
                        studio_without_lights = Some(revised);
                    } else if count == MOST_LIGHTS {
                        assert_ne!(
                            &revised,
                            studio_without_lights.as_ref().unwrap(),
                            "actual Studio cubes/light change"
                        );
                    }
                }
                assert_eq!(
                    (view.orbit, view.lights.clone(), view.light_turn, view.hidden.clone(), view.backdrop.clone()),
                    owner
                );
            }
        }
        assert_eq!((former_ordinary, revised_ordinary), ((18, 6), (0, 0)));
        assert_eq!(gpu.errors(), 0);
        eprintln!(
            "NATIVE STUDIO LIGHT SCRATCH EXECUTED: 12 exact images, 18 unused position visits/6 vector owners removed"
        );
    }

    #[test]
    fn native_model_attachments_promote_actual_recent_sizes_with_same_budget_and_pixels() {
        use menrva_engine::mesh::{Part, Submesh, Vertex};
        let Ok(gpu) = Gpu::headless() else { return eprintln!("SKIPPED NATIVE MODEL ATTACHMENT RECENCY GPU") };
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut mesh = Mesh::default();
        for (index, positions) in [
            [[-2.4, -1.0, 0.0], [-0.3, -0.9, 0.0], [-1.6, 1.2, 0.0]],
            [[0.1, -0.8, 0.1], [2.2, -1.0, 0.1], [1.5, 1.6, 0.1]],
        ]
        .into_iter()
        .enumerate()
        {
            let first = mesh.vertices.len() as u32;
            for (position, uv) in positions.into_iter().zip([[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]]) {
                mesh.vertices.push(Vertex { position, normal: [0.0, 0.0, 1.0], uv });
            }
            mesh.triangles.push([first, first + 1, first + 2]);
            mesh.submeshes.push(Submesh { name: format!("row {index}"), part: 0, first: index, count: 1 });
        }
        mesh.parts.push(Part { material: "shared".into(), first: 0, count: 2 });
        let mut sample_modes = vec![1];
        let flags = |format| gpu.adapter.get_texture_format_features(format).flags;
        if samples_of(flags(format), flags(DEPTH), false, false) == 4 {
            sample_modes.push(4);
        }

        const A: (u32, u32) = (128, 92);
        const B: (u32, u32) = (72, 72);
        const C: (u32, u32) = (96, 96);
        const REQUESTS: [u8; 9] = *b"ABACABACA";
        let expected_old = ["A", "AB", "AB", "BC", "CA", "AB", "AB", "BC", "CA"];
        let expected_new = ["A", "AB", "BA", "AC", "CA", "AB", "BA", "AC", "CA"];
        let old_counts = [1, 2, 2, 3, 4, 5, 5, 6, 7];
        let new_counts = [1, 2, 2, 3, 3, 4, 4, 5, 5];
        let clear = [0.0; 4];
        for samples in sample_modes {
            let mut view = MeshView::with_samples(&gpu, &mesh, 16, format, samples);
            view.show_environment(&gpu, false);
            assert!(view.set_albedo(&gpu, 0, &[197u8, 85, 51, 255].repeat(16 * 16)));
            view.orbit = view.upright_orbit(0.15, 0.2, 8.0);
            view.set_hidden(0, true);
            let owner = (view.orbit, view.hidden.clone(), view.grid, view.convert, view.backdrop.clone());
            let mut former_pictures = Vec::new();
            for fifo in [true, false] {
                view.former_attachment_fifo = fifo;
                view.attachments.clear();
                view.attachment_creations = 0;
                let mut first_a = None;
                for (step, route) in REQUESTS.into_iter().enumerate() {
                    // Real model, row and independently posed picture routes.
                    // Each restores the exact viewport owner where it began.
                    let picture = match route {
                        b'A' => view.picture(&gpu, A.0, A.1, clear).unwrap(),
                        b'B' => view.submesh_picture(&gpu, 0, B.0).unwrap(),
                        _ => {
                            let orbit = view.upright_orbit(-0.35, 0.1, 6.5);
                            view.picture_from(&gpu, orbit, C.0, C.1, clear, false).unwrap()
                        }
                    };
                    assert!(picture.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
                    assert!(picture.as_chunks::<4>().0.iter().any(|p| p[3] == 0));
                    if fifo {
                        former_pictures.push(picture);
                    } else {
                        assert_eq!(
                            picture, former_pictures[step],
                            "full native RGBA at step {step}, samples {samples}"
                        );
                    }
                    let order: String = view
                        .attachments
                        .iter()
                        .map(|a| match a.size {
                            A => 'A',
                            B => 'B',
                            C => 'C',
                            _ => panic!("unexpected attachment size"),
                        })
                        .collect();
                    assert_eq!(order, if fifo { expected_old[step] } else { expected_new[step] });
                    assert_eq!(view.attachment_creations, if fifo { old_counts[step] } else { new_counts[step] });
                    assert!(view.attachments.len() <= 2);
                    assert!(view.attachments.iter().all(|a| a.samples.is_some() == (samples > 1)));
                    assert_eq!(
                        (view.orbit, view.hidden.clone(), view.grid, view.convert, view.backdrop.clone()),
                        owner
                    );

                    let a = view.attachments.iter().find(|a| a.size == A);
                    if step == 0 {
                        let a = a.unwrap();
                        first_a = Some((a.depth.clone(), a.samples.clone()));
                    }
                    let (depth, msaa) = first_a.as_ref().unwrap();
                    if step == 3 && fifo {
                        assert!(a.is_none(), "the former FIFO lost the recently drawn viewport");
                    } else if step >= 3 && !fifo {
                        let a = a.unwrap();
                        assert_eq!(&a.depth, depth, "the exact active viewport depth survives");
                        assert_eq!(&a.samples, msaa, "the exact active viewport MSAA survives");
                    } else if step == 4 && fifo {
                        let a = a.unwrap();
                        assert_ne!(&a.depth, depth, "the former FIFO really recreated the viewport attachment");
                        if samples > 1 {
                            assert_ne!(&a.samples, msaa);
                        }
                    }
                }
            }
            assert_eq!(gpu.errors(), 0);
            eprintln!(
                "NATIVE MODEL ATTACHMENT RECENCY EXECUTED: {samples} samples, nine full images, seven versus five creations"
            );
        }
    }

    #[test]
    fn mip_dirty_exact_fractional_support_matches_independent_interval_oracle() {
        // Exhaustive small rectangles along one axis; floating reference uses
        // continuous target footprint endpoints and positive-measure intersection.
        for src in 1..=97u32 {
            let dst = (src / 2).max(1);
            for a in 0..src {
                let b = src.min(a + 3);
                let hits: Vec<_> = (0..dst)
                    .filter(|&j| {
                        let l = f64::from(j) * f64::from(src) / f64::from(dst);
                        let r = f64::from(j + 1) * f64::from(src) / f64::from(dst);
                        l < f64::from(b) && r > f64::from(a)
                    })
                    .collect();
                let actual = mip_dirty(IRect::new(a as i32, a as i32, b as i32, b as i32), src, dst);
                assert_eq!(
                    actual,
                    IRect::new(
                        *hits.first().unwrap() as i32,
                        *hits.first().unwrap() as i32,
                        (*hits.last().unwrap() + 1) as i32,
                        (*hits.last().unwrap() + 1) as i32
                    )
                );
            }
        }
        assert_eq!(mip_dirty(IRect::new(64, 64, 65, 65), 65, 32), IRect::new(31, 31, 32, 32));
        assert_eq!(mip_dirty(IRect::new(2, 2, 3, 3), 3, 1), IRect::new(0, 0, 1, 1));
        assert_eq!(mip_dirty(IRect::new(65, 65, 66, 66), 65, 32), IRect::EMPTY);
        assert_eq!(mip_dirty(IRect::new(-5, -5, 0, 0), 65, 32), IRect::EMPTY);
    }

    #[test]
    fn actual_model_odd_mip_edges_and_dirty_chain_match_area_oracle() {
        let Ok(gpu) = Gpu::headless() else { return eprintln!("SKIPPED MODEL ODD MIP NATIVE") };
        let mesh = menrva_engine::mesh::read_obj(
            "v -1 -1 0\nv 1 -1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nf 1/1 2/2 3/3\n",
            None,
        )
        .unwrap();
        // A direct f64 geometric oracle, using the observed previous actual
        // level to isolate this level's filtering and avoid compounded RGBA8
        // rounding differences. GPU normalized conversion allows <=1 code.
        fn oracle(previous: &[u8], src: usize) -> Vec<u8> {
            let dst = (src / 2).max(1);
            let mut out = vec![0u8; dst * dst * 4];
            let span = src as f64 / dst as f64;
            for y in 0..dst {
                for x in 0..dst {
                    let (l, r) = (x as f64 * span, (x + 1) as f64 * span);
                    let (t, b) = (y as f64 * span, (y + 1) as f64 * span);
                    let mut sum = [0f64; 4];
                    for sy in t.floor() as usize..(b.ceil() as usize).min(src) {
                        for sx in l.floor() as usize..(r.ceil() as usize).min(src) {
                            let area = (r.min((sx + 1) as f64) - l.max(sx as f64)).max(0.)
                                * (b.min((sy + 1) as f64) - t.max(sy as f64)).max(0.);
                            for k in 0..4 {
                                sum[k] += f64::from(previous[(sy * src + sx) * 4 + k]) * area;
                            }
                        }
                    }
                    for k in 0..4 {
                        out[(y * dst + x) * 4 + k] = (sum[k] / (span * span)).round().clamp(0., 255.) as u8;
                    }
                }
            }
            out
        }
        // Read the actual allocated production chain, without another shader.
        fn read_levels(gpu: &Gpu, view: &MeshView, side: u32) -> Vec<Vec<u8>> {
            let levels = view.parts.first().unwrap().mips.as_ref().unwrap();
            levels
                .each
                .iter()
                .enumerate()
                .map(|(level, _)| {
                    let n = (side >> level).max(1);
                    let size = wgpu::Extent3d { width: n, height: n, depth_or_array_layers: 1 };
                    let out = gpu.texture(&wgpu::TextureDescriptor {
                        label: Some("real mip readback"),
                        size,
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: ALBEDO,
                        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
                        view_formats: &[],
                    });
                    let mut e = gpu
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("real mip copy") });
                    gpu.copy_texture_to_texture(
                        &mut e,
                        wgpu::TexelCopyTextureInfo {
                            texture: &levels.texture,
                            mip_level: level as u32,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        out.as_image_copy(),
                        size,
                    );
                    gpu.queue.submit([e.finish()]);
                    read_texture(gpu, &out, n, n).unwrap()
                })
                .collect()
        }
        fn compare(levels: &[Vec<u8>], pixels: &[u8], side: u32) {
            assert_eq!(levels[0], pixels);
            let mut src = side as usize;
            for pair in levels.windows(2) {
                let expected = oracle(&pair[0], src);
                assert_eq!(pair[1].len(), expected.len());
                assert!(
                    pair[1].iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 1),
                    "actual mip area mismatch from {src}px"
                );
                src = (src / 2).max(1);
            }
        }
        for side in [64u32, 65] {
            let size = wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 };
            let input = gpu.texture(&wgpu::TextureDescriptor {
                label: Some("mip actual input"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: ALBEDO,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let v = input.create_view(&Default::default());
            let mut m = MeshView::with_samples(&gpu, &mesh, side, ALBEDO, 1);
            m.show_environment(&gpu, false);
            let mut pixels = vec![0u8; (side * side * 4) as usize];
            for (i, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                // Nontrivial encoded premult bytes; no sRGB conversion in this fix.
                let k = (i % 31) as u8;
                p.copy_from_slice(&[0, 0, k, 255]);
            }
            let upload = |bytes: &[u8]| {
                gpu.write_texture(
                    input.as_image_copy(),
                    bytes,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(side * 4),
                        rows_per_image: Some(side),
                    },
                    size,
                )
            };
            let update = |m: &mut MeshView, source: &wgpu::TextureView, changed: Option<&[IRect]>| {
                let mut e = gpu
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("actual mip update") });
                m.set_albedo_filtered(&gpu, &mut e, 0, source, changed);
                gpu.queue.submit([e.finish()]);
            };
            let bind_count = |m: &MeshView| m.mipper.as_ref().unwrap().bind_creations;
            let binds = |m: &MeshView| -> Vec<wgpu::BindGroup> {
                let levels = m.parts[0].mips.as_ref().unwrap();
                levels.each.iter().map(|l| l.from.as_ref().unwrap().1.clone()).collect()
            };
            let source_keys = |m: &MeshView| -> Vec<wgpu::TextureView> {
                let levels = m.parts[0].mips.as_ref().unwrap();
                levels.each.iter().map(|l| l.from.as_ref().unwrap().0.clone()).collect()
            };
            let n = side.ilog2() as usize + 1;
            upload(&pixels);
            update(&mut m, &v, None);
            let initial = read_levels(&gpu, &m, side);
            compare(&initial, &pixels, side);
            assert_eq!(bind_count(&m), n);
            let initial_binds = binds(&m);
            let initial_keys = source_keys(&m);
            assert_eq!(initial_keys[0], v);
            let levels = m.parts[0].mips.as_ref().unwrap();
            for (key, prior) in initial_keys[1..].iter().zip(&levels.each) {
                assert_eq!(key, &prior.target);
            }
            // Change only the last original column and row. Their descendants
            // must still be included in the actual dirty chain at odd sizes.
            for y in 0..side {
                for x in 0..side {
                    let i = ((y * side + x) * 4) as usize;
                    if x == side - 1 {
                        pixels[i] = 255;
                    }
                    if y == side - 1 {
                        pixels[i + 1] = 255;
                    }
                }
            }
            upload(&pixels);
            let edge = side as i32 - 1;
            let end = side as i32;
            let dirty = [IRect::new(edge, 0, end, end), IRect::new(0, edge, end, end)];
            let mark = m.texels_drawn();
            update(&mut m, &v, Some(&dirty));
            let dirty_work = m.texels_drawn() - mark;
            let incremental = read_levels(&gpu, &m, side);
            compare(&incremental, &pixels, side);
            assert_eq!(bind_count(&m), n, "same actual source view with new pixels needs no new mip bindings");
            assert_eq!(binds(&m), initial_binds);
            assert_eq!(source_keys(&m), initial_keys);
            let incremental_picture = m.picture(&gpu, 81, 65, [0.0; 4]).unwrap();
            assert!(incremental_picture.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
            // Last mip is one texel: both edge channels must survive.
            let last = incremental.last().unwrap();
            assert_eq!(last.len(), 4);
            assert!(last[0] > 0 && last[1] > 0);
            assert_ne!(incremental[1], initial[1]);
            // The former eager operation made one fresh binding per visited
            // destination. Release the retained bindings for that exact
            // comparator on the same texture owner and same dirty pass.
            for level in &mut m.parts[0].mips.as_mut().unwrap().each {
                level.from = None;
            }
            let mark = m.texels_drawn();
            update(&mut m, &v, Some(&dirty));
            assert_eq!(m.texels_drawn() - mark, dirty_work);
            assert_eq!(bind_count(&m), 2 * n);
            assert_eq!(read_levels(&gpu, &m, side), incremental);
            assert_eq!(m.picture(&gpu, 81, 65, [0.0; 4]).unwrap(), incremental_picture);
            let eager_binds = binds(&m);
            assert!(eager_binds.iter().zip(&initial_binds).all(|(a, b)| a != b));
            assert_eq!(source_keys(&m), initial_keys);

            let mark = m.texels_drawn();
            update(&mut m, &v, None);
            let full_work = m.texels_drawn() - mark;
            let full = read_levels(&gpu, &m, side);
            assert_eq!(full, incremental, "actual odd dirty/full chain parity");
            assert!(dirty_work < full_work, "fix must not disable incremental mips");
            assert_eq!(bind_count(&m), 2 * n);
            assert_eq!(binds(&m), eager_binds);
            let mark = m.texels_drawn();
            update(&mut m, &v, Some(&[]));
            assert_eq!(m.texels_drawn(), mark);
            assert_eq!(bind_count(&m), 2 * n);

            // An equal-byte, separately created view cannot inherit the
            // external binding or the same-source dirty admission. All
            // previous internal mip subresources are still the same.
            let equal_view = input.create_view(&Default::default());
            assert_ne!(equal_view, v);
            let mark = m.texels_drawn();
            update(&mut m, &equal_view, Some(&[]));
            assert_eq!(m.texels_drawn() - mark, full_work);
            assert_eq!(bind_count(&m), 2 * n + 1);
            let equal_binds = binds(&m);
            assert_ne!(equal_binds[0], eager_binds[0]);
            assert_eq!(equal_binds[1..], eager_binds[1..]);
            assert_eq!(source_keys(&m)[0], equal_view);
            assert_eq!(read_levels(&gpu, &m, side), full);

            // A genuinely different external texture with different bytes
            // must likewise get a new first binding and a whole correct
            // chain, despite the caller offering the empty dirty list.
            let replacement_pixels = [207u8, 89, 11, 255].repeat((side * side) as usize);
            let replacement = gpu.texture_with_data(
                &wgpu::TextureDescriptor {
                    label: Some("replacement external mip owner"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: ALBEDO,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                &replacement_pixels,
            );
            let next = replacement.create_view(&Default::default());
            let mark = m.texels_drawn();
            update(&mut m, &next, Some(&[]));
            assert_eq!(m.texels_drawn() - mark, full_work);
            assert_eq!(bind_count(&m), 2 * n + 2);
            let next_binds = binds(&m);
            assert_ne!(next_binds[0], equal_binds[0]);
            assert_eq!(next_binds[1..], equal_binds[1..]);
            assert_eq!(source_keys(&m)[0], next);
            let replaced = read_levels(&gpu, &m, side);
            compare(&replaced, &replacement_pixels, side);
            assert_ne!(replaced, full);
            let replacement_picture = m.picture(&gpu, 81, 65, [0.0; 4]).unwrap();
            assert_ne!(replacement_picture, incremental_picture);

            // A direct view revokes the filtered external receipt and its
            // binding, but keeps the already-owned internal chain views.
            m.set_albedo_view(&gpu, 0, &next);
            let levels = m.parts[0].mips.as_ref().unwrap();
            assert!(levels.of.is_none());
            assert!(levels.each[0].from.is_none());
            assert_eq!(
                levels.each[1..].iter().map(|l| l.from.as_ref().unwrap().1.clone()).collect::<Vec<_>>(),
                next_binds[1..]
            );
            let mark = m.texels_drawn();
            update(&mut m, &next, Some(&[]));
            assert_eq!(m.texels_drawn() - mark, full_work);
            assert_eq!(bind_count(&m), 2 * n + 3);
            let restored_binds = binds(&m);
            assert_ne!(restored_binds[0], next_binds[0]);
            assert_eq!(restored_binds[1..], next_binds[1..]);
            assert_eq!(read_levels(&gpu, &m, side), replaced);
            assert_eq!(m.picture(&gpu, 81, 65, [0.0; 4]).unwrap(), replacement_picture);

            // Replacing the owned raw albedo really destroys that mip owner.
            // The next filtered chain needs fresh internal bindings too.
            assert!(m.set_albedo(&gpu, 0, &replacement_pixels));
            assert!(m.parts[0].mips.is_none());
            update(&mut m, &next, Some(&[]));
            assert_eq!(bind_count(&m), 3 * n + 3);
            assert!(binds(&m).iter().zip(&restored_binds).all(|(a, b)| a != b));
            assert_eq!(read_levels(&gpu, &m, side), replaced);
            assert_eq!(m.picture(&gpu, 81, 65, [0.0; 4]).unwrap(), replacement_picture);
            eprintln!(
                "MODEL MIP {side}: actual dirty {dirty_work} vs full {full_work} texels, {n} retained mip bindings"
            );
        }
        // The first four distinct texels converge into one destination
        // after the first level. Keep all other extreme corners until
        // they converge at the final 1x1 level. Exercise the exact former
        // repeated draw route against current and complete regeneration.
        for (side, old_draws, new_draws, byte_count) in
            [(65u32, 49, 28, 22_360), (257, 63, 36, 351_576), (513, 70, 40, 1_402_200)]
        {
            let size = wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 };
            let texture = gpu.texture(&wgpu::TextureDescriptor {
                label: Some("adjacent mip dirty source"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: ALBEDO,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let source = texture.create_view(&Default::default());
            let mut m = MeshView::with_samples(&gpu, &mesh, side, ALBEDO, 1);
            m.show_environment(&gpu, false);
            let upload = |pixels: &[u8]| {
                gpu.write_texture(
                    texture.as_image_copy(),
                    pixels,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(side * 4),
                        rows_per_image: Some(side),
                    },
                    size,
                );
            };
            let update = |m: &mut MeshView, dirty: Option<&[IRect]>| {
                let mut e = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("adjacent exact mip dirty"),
                });
                m.set_albedo_filtered(&gpu, &mut e, 0, &source, dirty);
                gpu.queue.submit([e.finish()]);
            };
            let base: Vec<u8> = (0..side * side).flat_map(|i| [17, 21, (i % 37) as u8, 255]).collect();
            upload(&base);
            update(&mut m, None);
            let original = read_levels(&gpu, &m, side);
            let binding_count = m.mipper.as_ref().unwrap().bind_creations;
            let binding_keys = |m: &MeshView| {
                m.parts[0].mips.as_ref().unwrap().each.iter().map(|l| l.from.clone().unwrap()).collect::<Vec<_>>()
            };
            let bindings = binding_keys(&m);
            let edge = side - 1;
            let points = [(0, 0), (1, 0), (0, 1), (1, 1), (edge, 0), (0, edge), (edge, edge)];
            let mut pixels = base.clone();
            let dirty: Vec<_> = points
                .iter()
                .enumerate()
                .map(|(k, &(x, y))| {
                    let at = ((y * side + x) * 4) as usize;
                    pixels[at..at + 4].copy_from_slice(&[200 + k as u8, 90, 53, 255]);
                    IRect::new(x as i32, y as i32, x as i32 + 1, y as i32 + 1)
                })
                .collect();
            upload(&pixels);
            // Negative control: a real omitted extreme corner must
            // remain wrong. Deduplication is not a looser dirty rule.
            update(&mut m, Some(&dirty[..6]));
            let omitted = read_levels(&gpu, &m, side);
            let at = (side as usize * side as usize - 1) * 4;
            assert_eq!(&omitted[0][at..at + 4], &original[0][at..at + 4]);
            assert_ne!(&omitted[0][at..at + 4], &pixels[at..at + 4]);

            m.former_mip_rect_duplicates = true;
            let before = (m.mip_region_draws, m.texels_drawn());
            update(&mut m, Some(&dirty));
            assert_eq!(m.mip_region_draws - before.0, old_draws);
            let former_area = m.texels_drawn() - before.1;
            let former = read_levels(&gpu, &m, side);
            assert_eq!(former.iter().map(Vec::len).sum::<usize>(), byte_count);
            assert_ne!(former, omitted);
            let former_picture = m.picture(&gpu, 81, 65, [0.0; 4]).unwrap();

            m.former_mip_rect_duplicates = false;
            let before = (m.mip_region_draws, m.texels_drawn());
            update(&mut m, Some(&dirty));
            assert_eq!(m.mip_region_draws - before.0, new_draws);
            assert!(m.texels_drawn() - before.1 < former_area);
            let current = read_levels(&gpu, &m, side);
            assert_eq!(current, former, "every actual encoded RGBA byte across all mip levels");
            assert_eq!(m.picture(&gpu, 81, 65, [0.0; 4]).unwrap(), former_picture);
            assert_eq!(m.mipper.as_ref().unwrap().bind_creations, binding_count);
            assert_eq!(binding_keys(&m), bindings);
            update(&mut m, None);
            assert_eq!(read_levels(&gpu, &m, side), current, "complete regeneration keeps the exact dirty bytes");
            compare(&current, &pixels, side);
            assert_eq!(m.mipper.as_ref().unwrap().bind_creations, binding_count);
            assert_eq!(binding_keys(&m), bindings);
        }
        assert_eq!(gpu.errors(), 0);
        eprintln!("MODEL ODD MIP NATIVE EXECUTED: actual even/odd area oracle, edge custody, exact dirty/full");
    }

    #[test]
    fn a_point_past_the_integers_reach_rounds_to_their_edge() {
        let at = |r: IRect| (r.x0, r.y0, r.x1, r.y1);
        assert_eq!(at(pixels_round(2.5, 3.0)), (1, 2, 4, 4));
        // texture coordinates of ±1e30 (a model's file may hold them), and none at all
        assert_eq!(at(pixels_round(1e30, -1e30)), (i32::MAX - 1, i32::MIN, i32::MAX, i32::MIN + 1));
        assert_eq!(at(pixels_round(f32::NAN, f32::INFINITY)), (-1, i32::MAX - 1, 1, i32::MAX));
    }

    #[test]
    fn marked_tiles_become_rectangles_joined_down_their_runs() {
        // tiles of 8 on a 20 texel side: three across, the last cut short
        let mark = |tiles: &[(u32, u32)]| {
            let mut words = vec![0u32; 1];
            for (x, y) in tiles {
                let t = y * 3 + x;
                words[(t / 32) as usize] |= 1 << (t % 32);
            }
            words
        };
        assert!(tile_rects(&mark(&[]), 3, 8, 20).is_empty());
        // an L: two rows of the same run joined, then a longer run on its own
        let rects = tile_rects(&mark(&[(0, 0), (1, 0), (0, 1), (1, 1), (0, 2), (1, 2), (2, 2)]), 3, 8, 20);
        assert_eq!(rects, [IRect::new(0, 0, 16, 16), IRect::new(0, 16, 20, 20)]);
        // two runs side by side in a row
        let rects = tile_rects(&mark(&[(0, 1), (2, 1)]), 3, 8, 20);
        assert_eq!(rects, [IRect::new(0, 8, 8, 16), IRect::new(16, 8, 20, 16)]);
    }

    #[test]
    fn tile_frontiers_preserve_exact_former_rectangles_across_words_and_clipped_edges() {
        // Independent tile occupancy, also proving no rectangle overlaps, missing
        // words stay unmarked and the partial final tile cannot extend past side.
        let check = |words: &[u32], across: u32, tile: u32, side: u32| {
            let actual = tile_rects(words, across, tile, side);
            assert_eq!(actual, former_tile_rects(words, across, tile, side), "ordered exact runs");
            let mut seen = vec![false; (across * across) as usize];
            for r in actual {
                assert!(r.x0 >= 0 && r.y0 >= 0 && r.x1 <= side as i32 && r.y1 <= side as i32 && !r.is_empty());
                assert_ne!(tile, 0);
                for y in r.y0 as u32 / tile..(r.y1 as u32).div_ceil(tile) {
                    for x in r.x0 as u32 / tile..(r.x1 as u32).div_ceil(tile) {
                        let k = (y * across + x) as usize;
                        assert!(!seen[k]);
                        seen[k] = true;
                    }
                }
            }
            for y in 0..across {
                for x in 0..across {
                    let k = y * across + x;
                    let wanted = tile > 0
                        && x * tile < side
                        && y * tile < side
                        && words.get((k / 32) as usize).is_some_and(|w| w & (1 << (k % 32)) != 0);
                    assert_eq!(seen[k as usize], wanted);
                }
            }
        };
        for m in 0..=u16::MAX {
            check(&[u32::from(m)], 4, 8, 29);
        }
        let mut rng = 0x8f87_353eu32;
        let mut next = || {
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            rng
        };
        for across in [0u32, 1, 2, 3, 7, 8, 15, 16, 31, 32, 33, 63, 64, 65, 71, 72] {
            let n = (across * across).div_ceil(32) as usize;
            for i in 0..48 {
                let tile = [0u32, 1, 7, 8, 9, 16, 63][i % 7];
                let side = match i % 4 {
                    0 => 0,
                    1 => (across * tile).saturating_sub(tile.saturating_sub(1)),
                    2 => across * tile / 2,
                    _ => across * tile + 3,
                };
                let len = [0, n / 2, n, n + 1][(i / 4) % 4];
                let words: Vec<_> = (0..len).map(|_| next()).collect();
                check(&words, across, tile, side);
            }
        }
        // The maximum actual carry width (a texture side of 575) with many
        // narrow, repeated spans gives the deliberately separated frontier case.
        let (tile, across) = carry_tiles(575);
        assert_eq!((tile, across), (8, 72));
        let mut words = vec![0u32; (across * across).div_ceil(32) as usize];
        for y in 0..across {
            for x in (0..across).step_by(2) {
                let k = y * across + x;
                words[(k / 32) as usize] |= 1 << (k % 32);
            }
        }
        check(&words, across, tile, 575);
        assert_eq!(tile_rects(&words, across, tile, 575).len(), 36);
    }

    #[test]
    fn projected_corner_scratch_matches_former_order_bits_bounds_and_empty_reuse() {
        let same = |a: f32, b: f32| a.to_bits() == b.to_bits() || a.is_nan() && b.is_nan();
        let check = |scratch: &mut CornerClip, triangle: [Corner; 3], side: f32| {
            let former = cut_to(triangle.to_vec());
            let current = scratch.cut(triangle);
            assert_eq!(former.len(), current.len(), "no clipped vertices may be truncated");
            for (a, b) in former.iter().zip(current) {
                // Finite results (and signed zeros) require equal bits.
                // Rust does not specify which NaN payload arithmetic keeps.
                assert!(a.inside.iter().zip(b.inside).all(|(&x, y)| same(x, y)));
                assert!(a.uv.iter().zip(b.uv).all(|(&x, y)| same(x, y)));
            }
            assert_eq!(corner_bounds(current, side), corner_bounds(&former, side));
        };
        let mut scratch = CornerClip::default();
        let at = |inside, uv| Corner { inside, uv };
        let whole = [at([1.0; 5], [0.05, 0.4]), at([0.0; 5], [1.05, 0.7]), at([-0.0; 5], [0.5, -0.2])];
        for _ in 0..128 {
            let former = whole.to_vec();
            assert_eq!(scratch.reached(whole, true, 137.0), corner_bounds(&former, 137.0));
        }
        assert_eq!(scratch.growth, 0, "whole triangles never touch either heap vector");
        let crossing = [
            at([-1.0, 2.0, 0.0, 3.0, 1.0], [0.0, 0.0]),
            at([2.0, -1.0, 2.0, 0.0, 1.0], [1.0, 0.0]),
            at([2.0, 2.0, -1.0, 2.0, -1.0], [0.5, 1.0]),
        ];
        let empty = [at([-1.0; 5], [0.0; 2]); 3];
        for triangle in [crossing, empty, crossing, whole, empty, crossing] {
            check(&mut scratch, triangle, 137.0);
        }
        assert!(scratch.cut(empty).is_empty());
        check(&mut scratch, crossing, 137.0);
        let mut state = 0x91ac_8035u32;
        let mut next = || {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 8) as f32 / 16777216.0
        };
        for i in 0..8192 {
            let triangle = std::array::from_fn(|_| Corner {
                inside: std::array::from_fn(|_| next() * 8.0 - 4.0),
                uv: std::array::from_fn(|_| next() * 3.0 - 1.0),
            });
            check(&mut scratch, triangle, [1.0, 137.0, 4096.0][i % 3]);
        }
        let exceptional = [
            at([f32::NAN, -0.0, f32::INFINITY, 1.0, 0.0], [f32::NAN, -0.0]),
            at([1.0, -1.0, f32::NEG_INFINITY, -0.0, 0.0], [1.0e30, -1.0e30]),
            at([f32::MIN, 1.0, 1.0, 0.0, 0.0], [f32::INFINITY, f32::NEG_INFINITY]),
        ];
        check(&mut scratch, exceptional, 137.0);
        check(&mut scratch, crossing, 137.0);
        let grown = scratch.growth;
        for _ in 0..1024 {
            check(&mut scratch, empty, 137.0);
            check(&mut scratch, crossing, 137.0);
        }
        assert_eq!(scratch.growth, grown, "warm scratch handles repeated different polygon lengths");
    }

    #[test]
    fn native_projected_corner_scratch_keeps_dense_mesh_paint_and_history_exact() {
        use crate::{Canvas, StrokeStyle, StrokeTool};
        use menrva_engine::document::Document;
        use menrva_engine::geom::Vec2;
        use menrva_engine::mesh::{Part, Submesh, Vertex};
        use menrva_engine::stroke::Stamp;
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE PROJECTED CORNER SCRATCH");
        };
        const SIDE: u32 = 137;
        const SCREEN: u32 = 96;
        const TILES: usize = 8;
        let mut mesh = Mesh::default();
        // Dense, disjoint left/right UV islands in one material. Real
        // screen rectangles cross some triangles and wholly contain
        // others; a change of landing later locks the right island.
        for island in 0..2 {
            let first = mesh.triangles.len();
            for y in 0..TILES {
                for x in 0..TILES {
                    let base = mesh.vertices.len() as u32;
                    for (dx, dy) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                        let (u, v) = ((x + dx) as f32 / TILES as f32, (y + dy) as f32 / TILES as f32);
                        let start_x = if island == 0 { -2.0 } else { 0.1 };
                        let start_u = if island == 0 { 0.05 } else { 0.60 };
                        mesh.vertices.push(Vertex {
                            position: [start_x + u * 1.9, -1.0 + v * 2.0, 0.0],
                            normal: [0.0, 0.0, 1.0],
                            uv: [start_u + u * 0.35, 0.05 + v * 0.90],
                        });
                    }
                    mesh.triangles.extend([[base, base + 1, base + 2], [base, base + 2, base + 3]]);
                }
            }
            mesh.submeshes.push(Submesh {
                name: format!("dense island {island}"),
                part: 0,
                first,
                count: mesh.triangles.len() - first,
            });
        }
        mesh.parts.push(Part { material: "dense paint".into(), first: 0, count: mesh.triangles.len() });
        let run = |former: bool, former_ranges: bool| {
            let mut view = MeshView::with_samples(&gpu, &mesh, SIDE, wgpu::TextureFormat::Rgba8Unorm, 1);
            view.former_corner_clip = former;
            view.former_projection_ranges = former_ranges;
            view.orbit = Orbit { target: [0.0; 3], rotation: UNTURNED, distance: 6.0, fov: 0.9 };
            let mut screen_doc = Document::new(SCREEN, SCREEN);
            let mut screen = Canvas::new(&gpu, &screen_doc).unwrap();
            let style = StrokeStyle { hardness: 0.2, ..StrokeStyle::new(StrokeTool::Paint, [0.8, 0.2, 0.1], 0.9) };
            screen.begin_stroke(screen_doc.current(), style);
            let mut doc = Document::new(SIDE, SIDE);
            doc.background_visible = false;
            let mut paint = Canvas::new(&gpu, &doc).unwrap();
            let id = doc.current();
            paint.begin_drawn_stroke(id, style);
            let mut bounds = IRect::EMPTY;
            let mut phases = Vec::new();
            for (phase, points) in [
                vec![Vec2::new(32.0, 45.0), Vec2::new(64.0, 51.0)],
                vec![Vec2::new(38.0, 51.0)],
                vec![Vec2::new(28.0, 56.0)],
            ]
            .into_iter()
            .enumerate()
            {
                let stamps: Vec<_> = points.iter().map(|&p| Stamp::round(p, 6.0, 0.8)).collect();
                screen.add_stamps(&stamps);
                screen.render(&gpu, &mut screen_doc, None);
                let fresh = points.iter().fold(IRect::EMPTY, |a, &p| a.union(IRect::around(p, 8.0)));
                bounds = bounds.union(fresh);
                if phase == 2 {
                    view.orbit.rotation = Orbit::rotation_of(0.12, 0.06);
                    view.set_painted(1, false);
                }
                let carry = StrokeCarry {
                    part: 0,
                    stroke: screen.stroke_view(),
                    was: None,
                    size: (SCREEN, SCREEN),
                    bounds,
                    fresh: (phase != 0).then_some(fresh),
                };
                let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("dense projected corner scratch"),
                });
                let parts = view.carry_stroke(&gpu, &mut encoder, &carry, paint.stroke_target());
                gpu.queue.submit([encoder.finish()]);
                assert!(!parts.is_empty());
                paint.stroke_drawn_in(&parts);
                paint.render(&gpu, &mut doc, None);
                let all = view.carried_parts();
                let reach = all.iter().copied().fold(IRect::EMPTY, IRect::union);
                let footprint = view.footprint(&gpu, paint.stroke_view(), reach).unwrap();
                if phase == 0 {
                    assert!(
                        footprint.iter().any(|r| r.x0 > SIDE as i32 / 2),
                        "initial separate right island received paint"
                    );
                }
                phases.push((parts, all, footprint, view.texels_drawn()));
            }
            let footprint = &phases.last().unwrap().2;
            assert!(!footprint.is_empty());
            paint.end_stroke_within(footprint.to_vec());
            paint.render(&gpu, &mut doc, None);
            let laid = paint.read_layer(&gpu, id).unwrap();
            assert!(laid.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
            assert!(laid.as_chunks::<4>().0.iter().any(|p| p[3] == 0));
            for (k, p) in laid.as_chunks::<4>().0.iter().enumerate() {
                if p[3] != 0 {
                    let (x, y) = ((k as u32 % SIDE) as i32, (k as u32 / SIDE) as i32);
                    assert!(x < SIDE as i32 * 3 / 5, "right locked island must no longer receive this stroke");
                    assert!(footprint.iter().any(|r| r.x0 <= x && x < r.x1 && r.y0 <= y && y < r.y1));
                }
            }
            assert!(paint.undo_step().is_some());
            paint.undo();
            paint.render(&gpu, &mut doc, None);
            assert!(paint.read_layer(&gpu, id).unwrap().iter().all(|&v| v == 0));
            assert!(paint.redo_step().is_some());
            paint.redo();
            paint.render(&gpu, &mut doc, None);
            assert_eq!(paint.read_layer(&gpu, id).unwrap(), laid);
            view.set_albedo_view(&gpu, 0, paint.composite_view());
            view.show_environment(&gpu, false);
            let picture = view.picture(&gpu, SCREEN, SCREEN, [0.0; 4]).unwrap();
            assert!(picture.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
            ((phases, laid, picture), view.corner_clip_work, view.projection_range_work)
        };
        let (former, a, _) = run(true, false);
        let (current, b, ranges) = run(false, false);
        assert_eq!(former, current, "actual projected regions, footprints, committed bytes and viewport");
        let (former_ranges, _, old_ranges) = run(false, true);
        assert_eq!(
            former_ranges, current,
            "former projection scans preserve actual sparse carry, paint, history and view"
        );
        assert!(old_ranges.calls >= 6, "actual landing and screen-distance preparation for each carry");
        assert_eq!(old_ranges.former_flatten_calls, old_ranges.calls);
        assert_eq!(ranges.calls, old_ranges.calls);
        assert_eq!(ranges.former_flatten_calls, 0);
        assert_eq!(ranges.snapshot_refills, 1, "camera and paintability changes keep the same shown mask");
        assert_eq!(ranges.snapshot_source_visits, mesh.submeshes.len() * mesh.parts.len());
        assert!(ranges.locked_painted_scans > 0);
        assert_eq!(ranges.locked_painted_scans, old_ranges.locked_painted_scans);
        assert_eq!((a.whole, a.partial), (b.whole, b.partial));
        assert!(a.whole > 0 && a.partial > 0, "actual dense screen geometry exercises both clipping branches");
        assert_eq!(a.former_fresh_vecs, a.whole + 6 * a.partial);
        assert_eq!(a.scratch_growth, 0);
        assert_eq!(b.former_fresh_vecs, 0);
        assert!(b.scratch_growth > 0 && b.scratch_growth < a.former_fresh_vecs);
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_projected_visibility_snapshot_respects_actual_occlusion_lock_and_restored_row() {
        use menrva_engine::mesh::{Part, Submesh, Vertex};
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE PROJECTED VISIBILITY SNAPSHOT");
        };
        let mut mesh = Mesh::default();
        // Two back submeshes in one material, and a distinct material
        // in front of the right one. The left/back and right/back
        // surfaces are separately lockable while the front may hide them.
        for (index, (left, right, z, part)) in
            [(-2.0, 0.0, 0.0, 0), (0.0, 2.0, 0.0, 0), (0.0, 2.0, 0.6, 1)].into_iter().enumerate()
        {
            let base = mesh.vertices.len() as u32;
            for (position, uv) in [
                ([left, -1.0, z], [0.0, 0.0]),
                ([right, -1.0, z], [1.0, 0.0]),
                ([right, 1.0, z], [1.0, 1.0]),
                ([left, 1.0, z], [0.0, 1.0]),
            ] {
                mesh.vertices.push(Vertex { position, normal: [0.0, 0.0, 1.0], uv });
            }
            mesh.submeshes.push(Submesh {
                name: format!("surface {index}"),
                part,
                first: mesh.triangles.len(),
                count: 2,
            });
            mesh.triangles.extend([[base, base + 1, base + 2], [base, base + 2, base + 3]]);
        }
        mesh.parts.push(Part { material: "back".into(), first: 0, count: 4 });
        mesh.parts.push(Part { material: "front".into(), first: 4, count: 2 });
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut view = MeshView::with_samples(&gpu, &mesh, 16, format, 1);
        view.orbit = Orbit { target: [0.0; 3], rotation: UNTURNED, distance: 6.0, fov: 0.9 };
        let source = gpu.texture_with_data(
            &wgpu::TextureDescriptor {
                label: Some("projected layer owner"),
                size: wgpu::Extent3d { width: 16, height: 16, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            &[117u8, 52, 203, 255].repeat(16 * 16),
        );
        let layer = source.create_view(&Default::default());
        const W: u32 = 96;
        const H: u32 = 80;
        let target = gpu.texture(&wgpu::TextureDescriptor {
            label: Some("actual seen layer"),
            size: wgpu::Extent3d { width: W, height: H, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let output = target.create_view(&Default::default());
        let draw = |view: &mut MeshView, former: bool| {
            view.former_projection_ranges = former;
            let mut encoder =
                gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("exact seen ranges") });
            view.draw_seen(&gpu, &mut encoder, 0, &layer, &output, W, H);
            gpu.queue.submit([encoder.finish()]);
            read_texture(&gpu, &target, W, H).unwrap()
        };
        let paired = |view: &mut MeshView| {
            let former = draw(view, true);
            let current = draw(view, false);
            assert_eq!(former, current, "actual same-device seen RGBA");
            current
        };
        let alpha = |p: &[u8], x: u32| p[((H / 2 * W + x) * 4 + 3) as usize];
        let initial = paired(&mut view);
        assert_eq!(alpha(&initial, 38), 255);
        assert_eq!(alpha(&initial, 58), 0, "different visible material actually occludes right back");
        assert_eq!(view.projection_range_work.snapshot_refills, 1);
        assert_eq!(view.projection_range_work.snapshot_source_visits, 6);
        assert_eq!(paired(&mut view), initial);
        assert_eq!(view.projection_range_work.snapshot_refills, 1);

        view.set_hidden(2, true);
        let revealed = paired(&mut view);
        assert_eq!(alpha(&revealed, 38), 255);
        assert_eq!(alpha(&revealed, 58), 255, "hidden front no longer occludes");
        assert_eq!(view.projection_range_work.snapshot_refills, 2);

        view.set_painted(1, false);
        let locked = paired(&mut view);
        assert_eq!(alpha(&locked, 38), 255);
        assert_eq!(alpha(&locked, 58), 0, "visible but locked right back cannot enter editable seen layer");
        assert_eq!(view.projection_range_work.snapshot_refills, 2, "lock does not change shown flags");
        view.set_painted(1, true);
        assert_eq!(paired(&mut view), revealed);
        assert_eq!(view.projection_range_work.snapshot_refills, 2);

        // A real temporary row picture changes the cache to isolation, but
        // the restored live visibility must be used on the next projection.
        let row = view.submesh_picture(&gpu, 0, 64).unwrap();
        assert!(row.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
        assert_ne!(view.draw_ranges.visibility.as_deref(), Some(view.hidden.as_slice()));
        assert_eq!(paired(&mut view), revealed);
        assert_eq!(view.projection_range_work.snapshot_refills, 3);
        assert_eq!(paired(&mut view), revealed);
        assert_eq!(view.projection_range_work.snapshot_refills, 3);
        assert_eq!(view.projection_range_work.former_flatten_calls * 2, view.projection_range_work.calls);
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_accumulated_region_receipt_reuses_only_exact_landing_and_bits() {
        use crate::{Canvas, StrokeStyle, StrokeTool};
        use menrva_engine::document::Document;
        use menrva_engine::geom::Vec2;
        use menrva_engine::stroke::Stamp;
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE ACCUMULATED REGION RECEIPT");
        };
        const SIDE: u32 = 128;
        const SCREEN: u32 = 200;
        let mesh = menrva_engine::mesh::read_obj(
            "v -2 -1 0\nv -0.3 -1 0\nv -0.3 1 0\nv -2 1 0\n\
             v 0.3 -1 0\nv 2 -1 0\nv 2 1 0\nv 0.3 1 0\n\
             vt 0.05 0.2\nvt 0.36 0.2\nvt 0.36 0.8\nvt 0.05 0.8\n\
             vt 0.64 0.2\nvt 0.95 0.2\nvt 0.95 0.8\nvt 0.64 0.8\n\
             usemtl A\nf 1/1 2/2 3/3 4/4\nf 5/5 6/6 7/7 8/8\n",
            None,
        )
        .unwrap();
        assert_eq!(mesh.parts.len(), 1);
        let run = |former: bool, whole: bool| {
            let mut view = MeshView::with_samples(&gpu, &mesh, SIDE, ALBEDO, 1);
            view.orbit = Orbit { target: [0.0; 3], rotation: UNTURNED, distance: 6.0, fov: 0.9 };
            view.former_cumulative_region_recompute = former;
            view.carry_whole_each_time(whole);
            let mut screen_doc = Document::new(SCREEN, SCREEN);
            let mut screen = Canvas::new(&gpu, &screen_doc).unwrap();
            screen.begin_stroke(screen_doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.7, 0.1, 0.3], 1.0));
            let target = |amount| {
                let mut doc = Document::new(SIDE, SIDE);
                doc.background_visible = false;
                let mut canvas = Canvas::new(&gpu, &doc).unwrap();
                canvas.begin_drawn_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [amount; 3], 1.0));
                (doc, canvas)
            };
            let (mut color_doc, mut color) = target(0.7);
            let (mut rough_doc, mut rough) = target(0.2);
            let (mut metal_doc, mut metal) = target(0.8);
            let raw = |c: &Canvas| {
                if c.stroke_format() == wgpu::TextureFormat::Rgba8Unorm {
                    read_texture(&gpu, c.stroke_view().texture(), SIDE, SIDE).unwrap()
                } else {
                    c.stroke_floats(&gpu)
                        .unwrap()
                        .into_iter()
                        .flatten()
                        .flat_map(|v| v.to_bits().to_le_bytes())
                        .collect()
                }
            };
            let mut bounds = IRect::EMPTY;
            let mut prior: Option<Arc<Vec<IRect>>> = None;
            let mut receipts = Vec::new();
            for phase in 0..5 {
                let point = match phase {
                    0 => Some(Vec2::new(64.0, 100.0)),
                    1 => Some(Vec2::new(136.0, 100.0)),
                    4 => Some(Vec2::new(132.0, 113.0)),
                    _ => None,
                };
                let fresh = if let Some(point) = point {
                    screen.add_stamps(&[Stamp::round(point, 6.0, 1.0)]);
                    screen.render(&gpu, &mut screen_doc, None);
                    IRect::around(point, 8.0)
                } else {
                    IRect::EMPTY
                };
                bounds = bounds.union(fresh);
                if phase == 3 {
                    view.orbit.rotation = Orbit::rotation_of(0.12, 0.06);
                }
                let mut carry = StrokeCarry {
                    part: 0,
                    stroke: screen.stroke_view(),
                    was: None,
                    size: (SCREEN, SCREEN),
                    bounds,
                    fresh: (phase != 0).then_some(fresh),
                };
                let mut e = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("actual cumulative receipt"),
                });
                let mut projection =
                    view.carry_stroke_checked_shared(&gpu, &mut e, &carry, color.stroke_target()).unwrap();
                if phase == 4 {
                    // The actual current producer was encoded but refused.
                    // Neither its prospective changed nor cumulative
                    // rectangles can authorize a consumer.
                    gpu.refuse_work(true);
                    let refused = gpu.submit_proved(e);
                    gpu.refuse_work(false);
                    assert!(refused.is_err());
                    view.invalidate_carried_stroke();
                    assert!(view.carried_parts_shared().is_empty());
                    carry.fresh = None;
                    let mut e = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("exact cumulative full retry"),
                    });
                    projection = view.carry_stroke_checked_shared(&gpu, &mut e, &carry, color.stroke_target()).unwrap();
                    gpu.submit_proved(e).unwrap();
                } else if projection.drew {
                    gpu.submit_proved(e).unwrap();
                }
                let before = view.cumulative_region_builds.get();
                let all = view.carried_parts_shared();
                let repeated_a = view.carried_parts_shared();
                let repeated_b = view.carried_parts_shared();
                assert_eq!(all, repeated_a);
                assert_eq!(all, repeated_b);
                let builds = view.cumulative_region_builds.get() - before;
                assert!(!all.is_empty());
                if former {
                    assert_eq!(builds, 3);
                } else {
                    assert!(Arc::ptr_eq(&all, &repeated_a) && Arc::ptr_eq(&all, &repeated_b));
                    if whole {
                        assert_eq!(builds, 1, "whole reference cumulative region is not the raw reach rectangle");
                        assert!(!Arc::ptr_eq(&all, &projection.parts));
                    } else {
                        match phase {
                            0 | 3 | 4 => {
                                assert_eq!(
                                    builds, 0,
                                    "fresh accepted identical changed and cumulative bits share directly"
                                );
                                assert!(Arc::ptr_eq(&all, &projection.parts));
                            }
                            1 => {
                                assert_eq!(builds, 1, "new disjoint cumulative footprint materialized lazily once");
                                assert_ne!(all, projection.parts);
                            }
                            2 => {
                                assert_eq!(builds, 0);
                                assert!(Arc::ptr_eq(&all, prior.as_ref().unwrap()));
                                assert!(!projection.drew && projection.parts.is_empty());
                            }
                            _ => assert!((0..=4).contains(&phase), "unexpected cumulative receipt phase {phase}"),
                        }
                    }
                }
                color.stroke_drawn_in(&projection.parts);
                receipts.push((projection.parts.as_ref().clone(), all.as_ref().clone(), raw(&color)));
                prior = Some(all);
            }
            let all = view.carried_parts_shared();
            let mut e = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("actual linked cumulative material"),
            });
            for (slot, (c, amount)) in [(&rough, 0.2), (&metal, 0.8)].into_iter().enumerate() {
                let look = MaterialLook { amount, source: None, tile: 84.0, follows_camera: false };
                assert!(view.carry_material_checked(
                    &gpu,
                    &mut e,
                    0,
                    slot,
                    color.stroke_view(),
                    &look,
                    c.stroke_target(),
                    &all,
                    true
                ));
            }
            gpu.submit_proved(e).unwrap();
            let reach = all.iter().copied().fold(IRect::EMPTY, IRect::union);
            let footprint = view.footprint(&gpu, color.stroke_view(), reach).unwrap();
            assert!(!footprint.is_empty());
            let finish = |c: &mut Canvas, doc: &mut Document| {
                c.stroke_drawn_in(&all);
                c.end_stroke_within(footprint.clone());
                c.render(&gpu, doc, None);
                let after = c.read_layer(&gpu, doc.current()).unwrap();
                assert!(after.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
                c.undo();
                c.render(&gpu, doc, None);
                assert!(c.read_layer(&gpu, doc.current()).unwrap().iter().all(|&v| v == 0));
                c.redo();
                c.render(&gpu, doc, None);
                assert_eq!(c.read_layer(&gpu, doc.current()).unwrap(), after);
                after
            };
            let cp = finish(&mut color, &mut color_doc);
            let rp = finish(&mut rough, &mut rough_doc);
            let mp = finish(&mut metal, &mut metal_doc);
            assert_ne!(rp, mp);
            (receipts, footprint, cp, rp, mp)
        };
        for whole in [false, true] {
            assert_eq!(
                run(true, whole),
                run(false, whole),
                "exact changed and cumulative regions, actual Color/material/history"
            );
        }
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_picture_encode_only_keeps_actual_full_projection_without_corner_reach_work() {
        use crate::Canvas;
        use menrva_engine::document::Document;
        use menrva_engine::mesh::{Part, Submesh, Vertex};
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE PICTURE ENCODE ONLY");
        };
        const SIDE: u32 = 64;
        const W: u32 = 96;
        const H: u32 = 80;
        let mut mesh = Mesh::default();
        for (k, (left, right, u0, u1)) in [(-2.0, 0.0, 0.08, 0.45), (0.0, 2.0, 0.55, 0.92)].into_iter().enumerate() {
            let base = mesh.vertices.len() as u32;
            for (position, uv) in [
                ([left, -1.0, 0.0], [u0, 0.1]),
                ([right, -1.0, 0.0], [u1, 0.1]),
                ([right, 1.0, 0.0], [u1, 0.9]),
                ([left, 1.0, 0.0], [u0, 0.9]),
            ] {
                mesh.vertices.push(Vertex { position, normal: [0.0, 0.0, 1.0], uv });
            }
            mesh.submeshes.push(Submesh {
                name: format!("picture {k}"),
                part: 0,
                first: mesh.triangles.len(),
                count: 32,
            });
            for _ in 0..16 {
                mesh.triangles.extend([[base, base + 1, base + 2], [base, base + 2, base + 3]]);
            }
        }
        mesh.parts.push(Part { material: "placed".into(), first: 0, count: mesh.triangles.len() });
        let mut view = MeshView::with_samples(&gpu, &mesh, SIDE, ALBEDO, 1);
        let initial_orbit = Orbit { target: [0.0; 3], rotation: UNTURNED, distance: 6.0, fov: 0.9 };
        view.orbit = initial_orbit;
        let tex = gpu.texture_with_data(
            &wgpu::TextureDescriptor {
                label: Some("asymmetric placed picture"),
                size: wgpu::Extent3d { width: 4, height: 2, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: ALBEDO,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            &[
                255, 0, 0, 255, 0, 0, 128, 128, 0, 0, 0, 0, 20, 180, 0, 255, 15, 35, 45, 64, 0, 220, 220, 255, 120, 0,
                0, 128, 255, 255, 0, 255,
            ],
        );
        let picture = tex.create_view(&Default::default());
        let doc = Document::new(SIDE, SIDE);
        let old = Canvas::new(&gpu, &doc).unwrap();
        let current = Canvas::new(&gpu, &doc).unwrap();
        let raw = |canvas: &Canvas| {
            if canvas.stroke_format() == wgpu::TextureFormat::Rgba8Unorm {
                read_texture(&gpu, canvas.stroke_view().texture(), SIDE, SIDE).unwrap()
            } else {
                canvas
                    .stroke_floats(&gpu)
                    .unwrap()
                    .into_iter()
                    .flatten()
                    .flat_map(|v| v.to_bits().to_le_bytes())
                    .collect()
            }
        };
        let empty = raw(&current);
        let normal = [[0.06, 0.0, -0.88], [0.0, 0.06, -1.4]];
        let quarter = [[0.0, 0.06, -0.4], [-0.06, 0.0, 3.88]];
        let off_picture = [[0.06, 0.0, 100.0], [0.0, 0.06, 100.0]];
        let draw = |view: &mut MeshView, pose, former: bool, refuse: bool| {
            let before = view.reach_corner_transforms.get();
            let texels = view.texels_drawn();
            let canvas = if former { &old } else { &current };
            let mut e = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("native exact picture encoding"),
            });
            let reach = if former {
                Some(
                    view.project_picture_checked(&gpu, &mut e, 0, &picture, pose, W, H, canvas.stroke_target())
                        .unwrap(),
                )
            } else {
                assert!(view.encode_picture_checked(&gpu, &mut e, 0, &picture, pose, W, H, canvas.stroke_target()));
                None
            };
            assert_eq!(view.reach_corner_transforms.get() - before, if former { mesh.triangles.len() * 3 } else { 0 });
            assert_eq!(view.texels_drawn() - texels, u64::from(SIDE * SIDE));
            gpu.refuse_work(refuse);
            let proof = gpu.submit_proved(e);
            gpu.refuse_work(false);
            assert_eq!(proof.is_err(), refuse);
            (reach, raw(canvas))
        };
        let compare = |view: &mut MeshView, pose| {
            let (reach, old) = draw(view, pose, true, false);
            let (_, current) = draw(view, pose, false, false);
            assert_eq!(old, current, "complete actual destination bytes, not just its geometry rectangle");
            (reach.unwrap(), current)
        };
        let (reach, first) = compare(&mut view, normal);
        assert!(!reach.is_empty());
        assert_ne!(first, empty);
        let (_, rotated) = compare(&mut view, quarter);
        assert_ne!(rotated, first);
        view.set_hidden(1, true);
        let (_, partly) = compare(&mut view, quarter);
        assert_ne!(partly, rotated);
        assert_ne!(partly, empty);
        view.set_hidden(1, false);
        let (_, off) = compare(&mut view, off_picture);
        assert_eq!(off, empty, "offscreen placed picture succeeds and actually clears the target");
        view.orbit.target = [100.0, 0.0, 0.0];
        let (reach, off_model) = compare(&mut view, normal);
        assert!(reach.is_empty(), "old rectangle API remains meaningful for a wholly offscreen model");
        assert_eq!(off_model, empty);
        view.orbit = initial_orbit;
        let (_, refused) = draw(&mut view, quarter, false, true);
        assert_eq!(refused, empty, "encoding success is not a producer completion proof");
        let (_, retry) = draw(&mut view, quarter, false, false);
        assert_eq!(retry, rotated, "same pose retry after refused actual submission");
        let before = view.reach_corner_transforms.get();
        let mut e = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("missing picture producer") });
        assert!(
            view.project_picture_checked(&gpu, &mut e, usize::MAX, &picture, normal, W, H, old.stroke_target())
                .is_none()
        );
        assert!(!view.encode_picture_checked(
            &gpu,
            &mut e,
            usize::MAX,
            &picture,
            normal,
            W,
            H,
            current.stroke_target()
        ));
        assert_eq!(view.reach_corner_transforms.get(), before);
        assert_eq!(raw(&current), rotated);
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_projected_draw_region_stream_keeps_color_material_dilation_and_history() {
        use crate::{Canvas, StrokeStyle, StrokeTool};
        use menrva_engine::document::Document;
        use menrva_engine::geom::Vec2;
        use menrva_engine::stroke::Stamp;
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE PROJECTED DRAW REGION STREAM");
        };
        const SIDE: u32 = 64;
        const SCREEN: u32 = 96;
        let mesh = menrva_engine::mesh::read_obj(
            "v -2 -1 0\nv 2 -1 0\nv 2 1 0\nv -2 1 0\n\
             vt 0.08 0.08\nvt 0.92 0.08\nvt 0.92 0.92\nvt 0.08 0.92\n\
             f 1/1 2/2 3/3 4/4\n",
            None,
        )
        .unwrap();
        let selection = material_source(
            &gpu,
            SIDE,
            &(0..SIDE * SIDE).map(|k| [0, 128, 255][(k as usize % SIDE as usize) / 22]).collect::<Vec<_>>(),
        )
        .unwrap();
        let pattern =
            material_source(&gpu, 4, &[11, 95, 42, 230, 160, 52, 240, 77, 250, 81, 133, 34, 65, 210, 99, 188]).unwrap();
        // Nonintersecting destination regions whose actual dilation
        // margins intersect. Clearing each as it is drawn would erase
        // part of an earlier draw in the overlap.
        let strips = [IRect::new(6, 10, 27, 36), IRect::new(29, 10, 52, 36), IRect::new(15, 38, 50, 55)];
        let run = |former: bool| {
            let mut view = MeshView::with_samples(&gpu, &mesh, SIDE, ALBEDO, 1);
            view.former_draw_region_vectors = former;
            view.orbit = Orbit { target: [0.0; 3], rotation: UNTURNED, distance: 6.0, fov: 0.9 };
            view.within = Some(selection.clone());
            let mut screen_doc = Document::new(SCREEN, SCREEN);
            let mut screen = Canvas::new(&gpu, &screen_doc).unwrap();
            screen.begin_stroke(screen_doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.6, 0.3, 0.2], 1.0));
            let target = |amount| {
                let mut doc = Document::new(SIDE, SIDE);
                doc.background_visible = false;
                let mut canvas = Canvas::new(&gpu, &doc).unwrap();
                canvas.begin_drawn_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [amount; 3], 1.0));
                (doc, canvas)
            };
            let (mut color_doc, mut color) = target(0.6);
            let (mut rough_doc, mut rough) = target(0.2);
            let (mut metal_doc, mut metal) = target(0.8);
            let raw_stroke = |canvas: &Canvas| {
                if canvas.stroke_format() == wgpu::TextureFormat::Rgba8Unorm {
                    read_texture(&gpu, canvas.stroke_view().texture(), SIDE, SIDE).unwrap()
                } else {
                    canvas
                        .stroke_floats(&gpu)
                        .unwrap()
                        .into_iter()
                        .flatten()
                        .flat_map(|v| v.to_bits().to_le_bytes())
                        .collect()
                }
            };
            let full = IRect::from_size(SIDE, SIDE);
            let mut receipts = Vec::new();
            for phase in 0..3 {
                screen.add_stamps(&[Stamp::round(Vec2::new(30.0 + phase as f32 * 14.0, 48.0), 24.0, 0.8)]);
                screen.render(&gpu, &mut screen_doc, None);
                let only = match phase {
                    0 => None,
                    1 => Some(Only { parts: &strips[..2], afresh: false }),
                    _ => Some(Only { parts: &strips, afresh: true }),
                };
                let draw = only.map_or(std::slice::from_ref(&full), |o| o.parts);
                let area = draw.iter().map(|r| r.area()).sum::<u64>();
                let before = view.texels_drawn();
                let mut e = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("native streamed Color regions"),
                });
                assert!(view.project_into(
                    &gpu,
                    &mut e,
                    0,
                    screen.stroke_view(),
                    (SCREEN, SCREEN),
                    color.stroke_target(),
                    Carried::Stroke,
                    only
                ));
                gpu.submit_proved(e).unwrap();
                let mut e = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("native streamed material regions"),
                });
                for (slot, (canvas, amount, source)) in
                    [(&rough, 0.2, None), (&metal, 0.8, Some(&pattern))].into_iter().enumerate()
                {
                    let look = MaterialLook { amount, source, tile: 84.0, follows_camera: slot == 1 };
                    assert!(view.material_into(
                        &gpu,
                        &mut e,
                        0,
                        slot,
                        color.stroke_view(),
                        &look,
                        canvas.stroke_target(),
                        only
                    ));
                }
                gpu.submit_proved(e).unwrap();
                assert_eq!(view.texels_drawn() - before, area * 3);
                for canvas in [&mut color, &mut rough, &mut metal] {
                    canvas.stroke_drawn_in(draw);
                }
                receipts.push((raw_stroke(&color), raw_stroke(&rough), raw_stroke(&metal), view.texels_drawn()));
            }
            assert_ne!(receipts[0].0, receipts[1].0);
            assert_ne!(receipts[1].0, receipts[2].0);
            let footprint = view.footprint(&gpu, color.stroke_view(), full).unwrap();
            assert!(!footprint.is_empty());
            let finish = |canvas: &mut Canvas, doc: &mut Document| {
                canvas.end_stroke_within(footprint.clone());
                canvas.render(&gpu, doc, None);
                let bytes = canvas.read_layer(&gpu, doc.current()).unwrap();
                assert!(bytes.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
                canvas.undo();
                canvas.render(&gpu, doc, None);
                assert!(canvas.read_layer(&gpu, doc.current()).unwrap().iter().all(|&v| v == 0));
                canvas.redo();
                canvas.render(&gpu, doc, None);
                assert_eq!(canvas.read_layer(&gpu, doc.current()).unwrap(), bytes);
                bytes
            };
            let cp = finish(&mut color, &mut color_doc);
            let rp = finish(&mut rough, &mut rough_doc);
            let mp = finish(&mut metal, &mut metal_doc);
            assert_ne!(rp, mp);
            view.set_albedo_view(&gpu, 0, color.composite_view());
            view.set_channel_view(&gpu, 0, 1, Some(rough.composite_view()));
            view.set_channel_view(&gpu, 0, 2, Some(metal.composite_view()));
            let picture = view.picture(&gpu, SCREEN, SCREEN, [0.0; 4]).unwrap();
            (receipts, footprint, cp, rp, mp, picture)
        };
        assert_eq!(run(true), run(false), "actual full/partial RGBA, alpha, material, texel count and ordered history");
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_hidden_range_sweep_keeps_seen_occlusion_and_laid_smudge_bytes() {
        use crate::{Canvas, StrokeStyle, StrokeTool};
        use menrva_engine::document::Document;
        use menrva_engine::geom::Vec2;
        use menrva_engine::mesh::{Part, Submesh, Vertex};
        use menrva_engine::stroke::Stamp;
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE SEEN HIDDEN RANGE SWEEP");
        };
        const SIDE: u32 = 32;
        const W: u32 = 96;
        const H: u32 = 80;
        let mut mesh = Mesh::default();
        // Three independently lockable back runs and a separate nearer
        // right surface. All real index ranges remain valid in the
        // unusual-order/overlap fixture below.
        for (index, (left, right, z, part)) in
            [(-2.2, -0.7, 0.0, 0), (-0.7, 0.7, 0.0, 0), (0.7, 2.2, 0.0, 0), (0.7, 2.2, 0.6, 1)].into_iter().enumerate()
        {
            let u0 = if part == 0 { index as f32 / 3.0 } else { 0.0 };
            let u1 = if part == 0 { (index + 1) as f32 / 3.0 } else { 1.0 };
            let base = mesh.vertices.len() as u32;
            for (position, uv) in [
                ([left, -1.0, z], [u0, 0.0]),
                ([right, -1.0, z], [u1, 0.0]),
                ([right, 1.0, z], [u1, 1.0]),
                ([left, 1.0, z], [u0, 1.0]),
            ] {
                mesh.vertices.push(Vertex { position, normal: [0.0, 0.0, 1.0], uv });
            }
            mesh.submeshes.push(Submesh {
                name: format!("seen run {index}"),
                part,
                first: mesh.triangles.len(),
                count: 2,
            });
            mesh.triangles.extend([[base, base + 1, base + 2], [base, base + 2, base + 3]]);
        }
        mesh.parts.push(Part { material: "back".into(), first: 0, count: 6 });
        mesh.parts.push(Part { material: "front".into(), first: 6, count: 2 });
        let mut view = MeshView::with_samples(&gpu, &mesh, SIDE, ALBEDO, 1);
        view.orbit = Orbit { target: [0.0; 3], rotation: UNTURNED, distance: 6.0, fov: 0.9 };
        let pattern: Vec<u8> = (0..SIDE)
            .flat_map(|y| {
                (0..SIDE).flat_map(move |x| {
                    if x < SIDE / 2 { [220, 23 + 5 * y as u8, 18, 255] } else { [18, 23 + 5 * y as u8, 220, 255] }
                })
            })
            .collect();
        let tex = gpu.texture_with_data(
            &wgpu::TextureDescriptor {
                label: Some("hidden sweep exact layer"),
                size: wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: ALBEDO,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            &pattern,
        );
        let layer = tex.create_view(&Default::default());
        let run = |view: &mut MeshView, former: bool| {
            view.former_seen_hiding_ranges = former;
            let seen = gpu.texture(&wgpu::TextureDescriptor {
                label: Some("hidden sweep seen output"),
                size: wgpu::Extent3d { width: W, height: H, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: SEEN,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let was = seen.create_view(&Default::default());
            let mut e =
                gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("exact seen sweep") });
            view.draw_seen(&gpu, &mut e, 0, &layer, &was, W, H);
            gpu.submit_proved(e).unwrap();
            let base = read_texture(&gpu, &seen, W, H).unwrap();
            // Real in-place screen smudge, not simulated arithmetic.
            let mut screen_doc = Document::new(W, H);
            let screen_id = screen_doc.current();
            let mut screen = Canvas::new(&gpu, &screen_doc).unwrap();
            screen.upload_layer(&gpu, screen_id, &base).unwrap();
            let stamps: Vec<_> =
                (0..18).map(|i| Stamp::round(Vec2::new(32.0 + i as f32 * 1.8, 40.0), 10.0, 1.0)).collect();
            screen.begin_stroke(screen_id, StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0));
            screen.add_stamps(&stamps);
            screen.end_stroke();
            screen.render(&gpu, &mut screen_doc, None);
            let changed = screen.read_layer(&gpu, screen_id).unwrap();
            // The actual model's Laid projection consumes that exact
            // original seen view and the smudged screen layer.
            let mut doc = Document::new(SIDE, SIDE);
            let id = doc.current();
            let mut paint = Canvas::new(&gpu, &doc).unwrap();
            paint.upload_layer(&gpu, id, &pattern).unwrap();
            paint.begin_drawn_stroke(id, StrokeStyle::new(StrokeTool::Laid, [0.0; 3], 1.0));
            view.invalidate_carried_stroke();
            let mut e =
                gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("exact laid sweep") });
            let carry = StrokeCarry {
                part: 0,
                stroke: screen.layer_view(screen_id).unwrap(),
                was: Some(&was),
                size: (W, H),
                bounds: IRect::from_size(W, H),
                fresh: None,
            };
            let carried = view.carry_stroke_checked(&gpu, &mut e, &carry, paint.stroke_target()).unwrap();
            assert!(carried.drew);
            gpu.submit_proved(e).unwrap();
            paint.stroke_drawn_in(&carried.parts);
            let reach = view.carried_parts().into_iter().fold(IRect::EMPTY, IRect::union);
            let footprint = view.footprint(&gpu, paint.stroke_view(), reach).unwrap();
            paint.end_stroke_within(footprint.clone());
            paint.render(&gpu, &mut doc, None);
            let after = paint.read_layer(&gpu, id).unwrap();
            if paint.undo_step().is_some() {
                paint.undo();
                paint.render(&gpu, &mut doc, None);
                assert_eq!(paint.read_layer(&gpu, id).unwrap(), pattern);
                paint.redo();
                paint.render(&gpu, &mut doc, None);
                assert_eq!(paint.read_layer(&gpu, id).unwrap(), after);
            }
            (base, changed, carried.parts, footprint, after)
        };
        let paired = |view: &mut MeshView, fallback: bool| {
            let (painted, shown) = view.projection_ranges(0);
            assert_eq!(subtract_contained_runs(&shown, &painted).is_none(), fallback);
            let former = run(view, true);
            let current = run(view, false);
            assert_eq!(former, current, "actual seen, screen smudge, ordered laid regions, footprint and layer bytes");
            current
        };
        view.set_painted(1, false);
        let locked = paired(&mut view, false);
        let alpha = |p: &[u8], x: u32| p[((H / 2 * W + x) * 4 + 3) as usize];
        assert_eq!(alpha(&locked.0, 34), 255);
        assert_eq!(alpha(&locked.0, 48), 0, "middle locked back surface");
        assert_eq!(alpha(&locked.0, 61), 0, "separate nearer material");
        assert_ne!(locked.1, locked.0, "actual screen smudge changes the seen bytes");
        assert_ne!(locked.4, pattern, "actual laid smudge changes model texels");
        view.set_painted(1, true);
        view.set_hidden(3, true);
        let revealed = paired(&mut view, false);
        assert_eq!(alpha(&revealed.0, 61), 255);
        assert_ne!(revealed.0, locked.0);

        let original = view.submeshes.clone();
        // Unordered visible and editable runs from otherwise valid GPU
        // index spans. A hidden middle run forces per-submesh ranges.
        view.submeshes.swap(0, 2);
        view.hidden = vec![false, true, false, false];
        view.unpainted = vec![false, false, false, true];
        view.draw_ranges.visibility = None;
        paired(&mut view, true);
        // Overlapping, still in-bounds index spans: preserve the former
        // traversal, including its duplicate draw order, via fallback.
        view.submeshes = original;
        view.submeshes[0].2 = 12;
        view.hidden = vec![false, false, false, true];
        view.unpainted = vec![false, false, true, false];
        view.draw_ranges.visibility = None;
        paired(&mut view, true);
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_seen_reuses_only_exact_depth_without_overwriting_measured_distance_or_visibility() {
        use menrva_engine::mesh::{Part, Submesh, Vertex};
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE EXACT SEEN DEPTH");
        };
        const SIDE: u32 = 32;
        const W: u32 = 96;
        const H: u32 = 80;
        let mut mesh = Mesh::default();
        // Left and right back surfaces have disjoint UV islands; another
        // material in front of the right surface actually occludes it.
        for (index, (left, right, z, u, v, part)) in
            [(-2.0, 0.0, 0.0, 0.08, 0.42, 0), (0.0, 2.0, 0.0, 0.58, 0.92, 0), (0.0, 2.0, 0.6, 0.1, 0.9, 1)]
                .into_iter()
                .enumerate()
        {
            let base = mesh.vertices.len() as u32;
            for (position, uv) in [
                ([left, -1.0, z], [u, 0.15]),
                ([right, -1.0, z], [v, 0.15]),
                ([right, 1.0, z], [v, 0.85]),
                ([left, 1.0, z], [u, 0.85]),
            ] {
                mesh.vertices.push(Vertex { position, normal: [0.0, 0.0, 1.0], uv });
            }
            mesh.submeshes.push(Submesh {
                name: format!("actual seen surface {index}"),
                part,
                first: mesh.triangles.len(),
                count: 2,
            });
            mesh.triangles.extend([[base, base + 1, base + 2], [base, base + 2, base + 3]]);
        }
        mesh.parts.push(Part { material: "back".into(), first: 0, count: 4 });
        mesh.parts.push(Part { material: "front".into(), first: 4, count: 2 });
        let mut view = MeshView::with_samples(&gpu, &mesh, SIDE, ALBEDO, 1);
        view.orbit = Orbit { target: [0.0; 3], rotation: UNTURNED, distance: 6.0, fov: 0.9 };
        let make = |label, format, usage, width, height| {
            gpu.texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let source = make(
            "exact seen layer source",
            ALBEDO,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            SIDE,
            SIDE,
        );
        let pattern: Vec<u8> = (0..SIDE)
            .flat_map(|y| (0..SIDE).flat_map(move |x| [(17 + 5 * x) as u8, (32 + 4 * y) as u8, 117, 255]))
            .collect();
        gpu.write_texture(
            source.as_image_copy(),
            &pattern,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(SIDE * 4), rows_per_image: None },
            wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: 1 },
        );
        let layer = source.create_view(&Default::default());
        let depth_owner = |view: &MeshView| {
            view.projector.as_ref().and_then(|p| p.screen.as_ref()).map(|(_, d, z)| (d.clone(), z.clone()))
        };
        let seen_receipt = |view: &MeshView| view.projector.as_ref().and_then(|p| p.seen.clone());
        let draw = |view: &mut MeshView, former, width: u32, height: u32, parts: &[usize]| {
            view.former_eager_seen_depth = former;
            let (w, h) = (width.max(1), height.max(1));
            let mut e =
                gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("actual seen depth") });
            let mut targets = Vec::new();
            // Also exercise two sequential seen passes in one command
            // buffer: the shared depth is cleared/discarded by each.
            for &part in parts {
                let target = make(
                    "actual seen result",
                    SEEN,
                    wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    w,
                    h,
                );
                let output = target.create_view(&Default::default());
                view.draw_seen(&gpu, &mut e, part, &layer, &output, width, height);
                targets.push(target);
            }
            gpu.queue.submit([e.finish()]);
            targets.into_iter().map(|t| read_texture(&gpu, &t, w, h).unwrap()).collect::<Vec<_>>()
        };
        let paired = |view: &mut MeshView, width, height, parts: &[usize], warm: bool| {
            let owner = depth_owner(view);
            let measured = seen_receipt(view);
            let before = view.seen_depth_work;
            let runs = view.distance_measurements;
            let former = draw(view, true, width, height, parts);
            let current = draw(view, false, width, height, parts);
            assert_eq!(former, current, "full native seen RGBA on identical device");
            let n = parts.len();
            assert_eq!(
                view.seen_depth_work,
                (before.0 + n * (if warm { 1 } else { 2 }), before.1 + n * usize::from(warm))
            );
            assert_eq!(depth_owner(view), owner);
            assert_eq!(seen_receipt(view), measured);
            assert_eq!(view.distance_measurements, runs);
            current
        };
        let project = |view: &mut MeshView, w, h, partial: bool| {
            let source = make(
                "actual projected coverage source",
                wgpu::TextureFormat::R8Unorm,
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                w,
                h,
            );
            let bytes: Vec<u8> =
                (0..h).flat_map(|y| (0..w).map(move |x| (32 + ((x * 5 + y * 7) % 223)) as u8)).collect();
            gpu.write_texture(
                source.as_image_copy(),
                &bytes,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w), rows_per_image: None },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
            let target = make(
                "actual coverage result",
                COVERAGE,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                SIDE,
                SIDE,
            );
            let mut e = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("actual distance receipt") });
            let rects = [IRect::from_size(SIDE, SIDE)];
            assert!(view.project_into(
                &gpu,
                &mut e,
                0,
                &source.create_view(&Default::default()),
                (w, h),
                &target.create_view(&Default::default()),
                Carried::Coverage,
                partial.then_some(Only { parts: &rects, afresh: true }),
            ));
            gpu.queue.submit([e.finish()]);
            read_texture(&gpu, &target, SIDE, SIDE).unwrap()
        };
        let opacity = |p: &[u8], x: u32| p[((H / 2 * W + x) * 4 + 3) as usize];
        let cold = paired(&mut view, W, H, &[0], false);
        assert_eq!(opacity(&cold[0], 38), 255);
        assert_eq!(opacity(&cold[0], 58), 0);
        assert!(depth_owner(&view).is_none());
        let original = project(&mut view, W, H, false);
        assert!(original.as_chunks::<4>().0.iter().any(|p| p[0] > 0));
        assert_eq!(view.distance_measurements, 1);
        let initial_owner = depth_owner(&view).unwrap();
        assert_eq!(paired(&mut view, W, H, &[0], true), cold);
        let both = paired(&mut view, W, H, &[0, 1], true);
        assert_eq!(both[0], cold[0]);
        assert_eq!(opacity(&both[1], 58), 255);
        paired(&mut view, H, W, &[0], false); // same area, wrong ordered extent
        assert_eq!(depth_owner(&view), Some(initial_owner.clone()));
        let before = view.distance_measurements;
        assert_eq!(project(&mut view, W, H, true), original, "actual stored distance remains valid after shared depth");
        assert_eq!(view.distance_measurements, before, "warm partial projection did not rerender distance");

        view.set_hidden(2, true);
        let revealed = paired(&mut view, W, H, &[0], true);
        assert_eq!(opacity(&revealed[0], 58), 255);
        assert_ne!(revealed, cold);
        let before = view.distance_measurements;
        let changed = project(&mut view, W, H, true);
        assert_eq!(view.distance_measurements, before + 1, "changed visibility still remeasures");
        assert_ne!(changed, original, "actual disjoint back UV island is newly reachable");
        assert_eq!(project(&mut view, W, H, false), changed);
        view.set_painted(1, false);
        let locked = paired(&mut view, W, H, &[0], true);
        assert_eq!(opacity(&locked[0], 38), 255);
        assert_eq!(opacity(&locked[0], 58), 0);
        let before = view.distance_measurements;
        let locked_coverage = project(&mut view, W, H, true);
        assert_eq!(view.distance_measurements, before, "lock changes editable runs, not visible depth");
        assert_ne!(locked_coverage, changed);
        assert_eq!(project(&mut view, W, H, false), locked_coverage);
        view.set_painted(1, true);

        // Actual distance resize transfers the single screen depth owner.
        // A mismatched seen request never evicts or replaces it.
        project(&mut view, H, W, false);
        let resized_owner = depth_owner(&view).unwrap();
        assert_ne!(resized_owner, initial_owner);
        paired(&mut view, H, W, &[0], true);
        paired(&mut view, W, H, &[0], false);
        assert_eq!(depth_owner(&view), Some(resized_owner.clone()));
        // Controlled admission probe, not an actual lost device: the
        // same size on an already unhealthy device still uses a fresh view.
        view.former_eager_seen_depth = false;
        let before = view.seen_depth_work;
        let refused = view.seen_depth(&gpu, H, W, false);
        assert_ne!(refused, resized_owner.1);
        assert_eq!(view.seen_depth_work, (before.0 + 1, before.1));
        let exact = view.seen_depth(&gpu, H, W, true);
        assert_eq!(exact, resized_owner.1);
        assert_eq!(view.seen_depth_work, (before.0 + 1, before.1 + 1));
        project(&mut view, 1, 1, false);
        paired(&mut view, 0, 0, &[0], true); // existing normalized extent
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_material_source_proof_reads_exact_r8_bytes_and_refuses_own_upload() {
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE EXACT SOURCE UPLOAD");
        };
        let read = |view: &wgpu::TextureView| {
            let tex = view.texture();
            let side = tex.width();
            assert_eq!((tex.height(), tex.format()), (side, wgpu::TextureFormat::R8Unorm));
            let row = side.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
            let bytes = u64::from(row) * u64::from(side);
            let buffer = gpu.readback_buffer(bytes);
            let mut e = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("actual retained material source read"),
            });
            gpu.copy_texture_to_buffer(
                &mut e,
                tex.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row),
                        rows_per_image: Some(side),
                    },
                },
                wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            );
            let mark = gpu.mark(&mut e, &buffer, bytes).unwrap();
            gpu.queue.submit([e.finish()]);
            crate::canvas::Readback::started(&gpu, buffer, bytes, side as usize, row as usize, Some(mark))
                .pixels()
                .unwrap()
        };
        for side in [5, 8, 256] {
            let a: Vec<u8> =
                (0..side * side).map(|k| if k % side < side / 2 { 0 } else { ((k * 17 + 7) % 256) as u8 }).collect();
            let b: Vec<u8> = a.iter().map(|v| 255 - *v).collect();
            gpu.emulate_whole_row_copies(side == 8);
            let first = material_source_proved(&gpu, side, &a).unwrap();
            assert_eq!(read(&first), a);
            gpu.refuse_work(true);
            let refused = material_source_proved(&gpu, side, &b);
            gpu.refuse_work(false);
            assert!(refused.is_err(), "a successful later command is not proof of this source upload");
            assert_eq!(read(&first), a, "a failed changed source never overwrites the admitted texture");
            let second = material_source_proved(&gpu, side, &b).unwrap();
            assert_ne!(first, second);
            assert_eq!(read(&second), b);
            assert_eq!(read(&first), a);
        }
        gpu.emulate_whole_row_copies(false);
        assert!(material_source_proved(&gpu, 0, &[]).is_err());
        assert!(material_source_proved(&gpu, 5, &[0; 24]).is_err());
        assert!(material_source_proved(&gpu, 257, &vec![0; 257 * 257]).is_err());
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_plain_material_look_keeps_slot_uniform_and_no_external_source_owner() {
        use crate::{Canvas, StrokeStyle, StrokeTool};
        use menrva_engine::document::Document;
        use menrva_engine::geom::Vec2;
        use menrva_engine::stroke::Stamp;
        use std::borrow::Cow;
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE PLAIN MATERIAL LOOK");
        };
        const SIDE: u32 = 32;
        const SCREEN: u32 = 96;
        let mesh = menrva_engine::mesh::read_obj(
            "v -2 -1 0\nv -0.1 -1 0\nv -0.1 1 0\nv -2 1 0\n\
             v 0.1 -1 0\nv 2 -1 0\nv 2 1 0\nv 0.1 1 0\n\
             vt 0.2 0.2\nvt 0.8 0.2\nvt 0.8 0.8\nvt 0.2 0.8\n\
             vt 0.3 0.1\nvt 0.9 0.1\nvt 0.9 0.7\nvt 0.3 0.7\n\
             usemtl A\nf 1/1 2/2 3/3 4/4\nusemtl B\nf 5/5 6/6 7/7 8/8\n",
            None,
        )
        .unwrap();
        assert_eq!(mesh.parts.len(), 2);
        let black = material_source(&gpu, 1, &[0]).unwrap();
        let white = material_source(&gpu, 1, &[255]).unwrap();
        let pattern =
            material_source(&gpu, 4, &[11, 95, 42, 230, 160, 52, 240, 77, 250, 81, 133, 34, 65, 210, 99, 188]).unwrap();
        // These are distinct external resources, including an exact white
        // texel that is not the Projector's own white.
        let sources = [&black, &white, &pattern];
        let steps = [
            (0, [Some(0), Some(2)]),
            (1, [None, Some(2)]),
            (0, [None, None]),
            (1, [Some(1), None]),
            (0, [None, None]),
            (1, [Some(0), Some(2)]),
            (0, [None, Some(2)]),
        ];
        let count = |p: &Projector| {
            use std::sync::atomic::Ordering::Relaxed;
            (
                p.material_look_calls.load(Relaxed),
                p.material_look_creations.load(Relaxed),
                p.sourced_material_look_creations.load(Relaxed),
            )
        };
        let run = |former: bool| {
            let mut view = MeshView::with_samples(&gpu, &mesh, SIDE, ALBEDO, 1);
            let mut projector = Projector::new(&gpu);
            projector.former_eager_material_look = former;
            // Controlled policy input, not an actual device-loss test: a
            // known-unhealthy request must not publish a cold plain slot.
            let cold = projector.material_look_bind(&gpu, 0, None, false).unwrap();
            assert!(matches!(&cold, Cow::Owned(_)));
            drop(cold);
            assert!(projector.plain_material_looks.iter().all(|p| p.get().is_none()));
            assert_ne!(white, projector.white);
            let baseline = count(&projector);
            assert_eq!(baseline, (1, 1, 0));
            view.projector = Some(projector);
            view.orbit = Orbit { target: [0.0; 3], rotation: UNTURNED, distance: 6.0, fov: 0.9 };
            view.show_environment(&gpu, false);
            let mut retained: [Option<wgpu::BindGroup>; 2] = [None, None];
            let mut results = Vec::new();
            for (phase, (part, source_ids)) in steps.into_iter().enumerate() {
                let mut screen_doc = Document::new(SCREEN, SCREEN);
                let mut screen = Canvas::new(&gpu, &screen_doc).unwrap();
                let color_style = StrokeStyle::new(StrokeTool::Paint, [0.6, 0.3, 0.2], 1.0);
                screen.begin_stroke(screen_doc.current(), color_style);
                screen.add_stamps(&[Stamp::round(Vec2::new(48.0, 48.0), 35.0, 1.0)]);
                screen.render(&gpu, &mut screen_doc, None);
                let target = |amount| {
                    let mut doc = Document::new(SIDE, SIDE);
                    doc.background_visible = false;
                    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
                    canvas.begin_drawn_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [amount; 3], 1.0));
                    (doc, canvas)
                };
                let (mut color_doc, mut color) = target(0.6);
                let amounts = [0.2 + phase as f32 * 0.07, 0.8 - phase as f32 * 0.06];
                let (mut rough_doc, mut rough) = target(amounts[0]);
                let (mut metal_doc, mut metal) = target(amounts[1]);
                let mut e = gpu
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("native plain material") });
                let reach = view.project_stroke(
                    &gpu,
                    &mut e,
                    part,
                    screen.stroke_view(),
                    IRect::from_size(SCREEN, SCREEN),
                    SCREEN,
                    SCREEN,
                    color.stroke_target(),
                );
                assert!(!reach.is_empty());
                gpu.queue.submit([e.finish()]);
                let mut e = gpu
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("native two exact slots") });
                for (slot, canvas) in [(0, &rough), (1, &metal)] {
                    let look = MaterialLook {
                        amount: amounts[slot],
                        source: source_ids[slot].map(|id| sources[id]),
                        tile: 80.0 + 11.0 * phase as f32 + 17.0 * slot as f32,
                        follows_camera: phase % 2 == slot,
                    };
                    if phase % 2 == 0 {
                        view.project_material(
                            &gpu,
                            &mut e,
                            part,
                            slot,
                            color.stroke_view(),
                            &look,
                            canvas.stroke_target(),
                        );
                    } else {
                        view.carry_material(
                            &gpu,
                            &mut e,
                            part,
                            slot,
                            color.stroke_view(),
                            &look,
                            canvas.stroke_target(),
                            &[IRect::from_size(SIDE, SIDE)],
                            true,
                        );
                    }
                    let p = view.projector.as_ref().unwrap();
                    let cached = p.plain_material_looks[slot].get();
                    if !former && source_ids[slot].is_none() {
                        let b = cached.unwrap();
                        if let Some(old) = &retained[slot] {
                            assert_eq!(b, old);
                        } else {
                            retained[slot] = Some(b.clone());
                        }
                    } else {
                        assert_eq!(cached, retained[slot].as_ref(), "external source cannot initialize or replace");
                    }
                }
                // The actual roughness and metalness writes use one submission
                // but distinct live buffers. Changing slot 1 must not rewrite
                // slot 0's uniform or redirect the earlier encoded command.
                gpu.queue.submit([e.finish()]);
                let finish = |canvas: &mut Canvas, doc: &mut Document| {
                    canvas.stroke_drawn(reach);
                    canvas.end_stroke();
                    canvas.render(&gpu, doc, None);
                    canvas.read_layer(&gpu, doc.current()).unwrap()
                };
                let cp = finish(&mut color, &mut color_doc);
                let rp = finish(&mut rough, &mut rough_doc);
                let mp = finish(&mut metal, &mut metal_doc);
                assert!(cp.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
                for pixels in [&rp, &mp] {
                    assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
                }
                if source_ids[0] == Some(0) {
                    assert!(rp.as_chunks::<4>().0.iter().all(|p| p[..3] == [0; 3]));
                } else {
                    assert!(rp.as_chunks::<4>().0.iter().any(|p| p[0] > 0));
                }
                if phase == 2 {
                    assert_ne!(rp, mp, "the two plain slots really use different live amounts");
                    assert!(rough.undo_step().is_some());
                    rough.undo();
                    rough.render(&gpu, &mut rough_doc, None);
                    assert!(rough.read_layer(&gpu, rough_doc.current()).unwrap().iter().all(|&v| v == 0));
                    assert_eq!(metal.read_layer(&gpu, metal_doc.current()).unwrap(), mp);
                    assert!(rough.redo_step().is_some());
                    rough.redo();
                    rough.render(&gpu, &mut rough_doc, None);
                    assert_eq!(rough.read_layer(&gpu, rough_doc.current()).unwrap(), rp);
                }
                view.set_albedo_view(&gpu, part, color.composite_view());
                view.set_channel_view(&gpu, part, 1, Some(rough.composite_view()));
                view.set_channel_view(&gpu, part, 2, Some(metal.composite_view()));
                let pixels = view.picture(&gpu, SCREEN, SCREEN, [0.0; 4]).unwrap();
                assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
                // Public rejection paths: invalid part and invalid uniform slot
                // must not create a look binding or record a paint draw.
                let before = count(view.projector.as_ref().unwrap());
                let mut invalid = gpu
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("native refused material") });
                let look = MaterialLook { amount: 1.0, source: None, tile: 100.0, follows_camera: false };
                view.project_material(
                    &gpu,
                    &mut invalid,
                    usize::MAX,
                    0,
                    color.stroke_view(),
                    &look,
                    rough.stroke_target(),
                );
                view.project_material(
                    &gpu,
                    &mut invalid,
                    part,
                    usize::MAX,
                    color.stroke_view(),
                    &look,
                    metal.stroke_target(),
                );
                gpu.queue.submit([invalid.finish()]);
                assert_eq!(before, count(view.projector.as_ref().unwrap()));
                results.push((reach, cp, rp, mp, pixels));
            }
            let p = view.projector.as_ref().unwrap();
            if !former {
                assert!(retained.iter().all(Option::is_some));
                assert_ne!(retained[0], retained[1], "two material slots cannot alias");
            }
            let totals = count(p);
            let work = (totals.0 - baseline.0, totals.1 - baseline.1, totals.2 - baseline.2);
            assert!(p.material_look_bind(&gpu, usize::MAX, Some(&white), true).is_none());
            assert_eq!(count(p), totals);
            let retry = p.material_look_bind(&gpu, 0, None, false).unwrap();
            assert!(matches!(retry, Cow::Owned(_)));
            assert_eq!(p.plain_material_looks[0].get(), retained[0].as_ref());
            assert_eq!(count(p), (totals.0 + 1, totals.1 + 1, totals.2));
            (results, work)
        };
        let (former, before) = run(true);
        let (current, after) = run(false);
        assert_eq!(former, current, "actual color, changing material pixels, coverage and final viewport");
        assert_eq!(before, (14, 14, 7));
        assert_eq!(after, (14, 9, 7), "only two retained plain groups; all seven external groups are temporary");
        assert_eq!(gpu.errors(), 0);
    }

    fn native_selected_material_destination(gpu: &Gpu) {
        use crate::{Canvas, StrokeStyle, StrokeTool};
        use menrva_engine::document::Document;
        const SIDE: u32 = 64;
        const SCREEN: u32 = 96;
        // This geometrically visible quad ends its UV island exactly at
        // x=16: the next two destination texels take its nearest edge
        // texel (15,32) when Color is grown past the island.
        let mesh = menrva_engine::mesh::read_obj(
            "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\n\
             vt 0.0625 0.25\nvt 0.25 0.25\nvt 0.25 0.75\nvt 0.0625 0.75\nvn 0 0 1\n\
             usemtl Paint\nf 1/1/1 2/2/1 3/3/1 4/4/1\n",
            None,
        )
        .unwrap();
        assert_eq!(mesh.parts.len(), 1);
        let brush_source =
            material_source(gpu, 4, &[11, 95, 42, 230, 160, 52, 240, 77, 250, 81, 133, 34, 65, 210, 99, 188]).unwrap();
        let blank = vec![0u8; (SIDE * SIDE * 4) as usize];
        let mask = |values: [u8; 3]| {
            let mut m = vec![0; (SIDE * SIDE) as usize];
            let at = (32 * SIDE + 15) as usize;
            m[at..at + 3].copy_from_slice(&values);
            m
        };
        #[derive(Debug, PartialEq)]
        struct Work {
            pixels: Vec<Vec<u8>>,
            undone: Vec<Vec<u8>>,
            redone: Vec<Vec<u8>>,
            footprint: Vec<IRect>,
        }
        let run = |selection: Option<&[u8]>, screen_alpha: u8, opacity: f32, patterned: bool, former: bool| {
            let mut view = MeshView::with_samples(gpu, &mesh, SIDE, ALBEDO, 1);
            let mut p = Projector::new(gpu);
            p.former_material_destination_coverage = former;
            view.projector = Some(p);
            view.orbit = Orbit { target: [0.0; 3], rotation: UNTURNED, distance: 6.0, fov: 0.9 };
            view.within = selection.map(|mask| material_source(gpu, SIDE, mask).unwrap());
            let pixels: Vec<u8> = (0..SCREEN)
                .flat_map(|y| {
                    (0..SCREEN).flat_map(move |x| {
                        let a = if patterned { (32 + ((x * 5 + y * 7) % 223)) as u8 } else { screen_alpha };
                        [a, 0, 0, a]
                    })
                })
                .collect();
            let screen = gpu.texture_with_data(
                &wgpu::TextureDescriptor {
                    label: Some("actual projected material destination source"),
                    size: wgpu::Extent3d { width: SCREEN, height: SCREEN, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: ALBEDO,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                &pixels,
            );
            let source = screen.create_view(&Default::default());
            let target = |rgb| {
                let mut doc = Document::new(SIDE, SIDE);
                doc.background_visible = false;
                let mut canvas = Canvas::new(gpu, &doc).unwrap();
                canvas.render(gpu, &mut doc, None);
                assert_eq!(canvas.read_layer(gpu, doc.current()).unwrap(), blank);
                canvas.begin_drawn_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, rgb, opacity));
                (doc, canvas)
            };
            let mut targets = [target([1.0, 0.0, 0.0]), target([0.25; 3]), target([0.75; 3])];
            let mut e = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("actual destination Color") });
            let reach = view.project_stroke(
                gpu,
                &mut e,
                0,
                &source,
                IRect::from_size(SCREEN, SCREEN),
                SCREEN,
                SCREEN,
                targets[0].1.stroke_target(),
            );
            gpu.queue.submit([e.finish()]);
            assert!(reach.x1 >= 18 && reach.y0 < 32 && reach.y1 > 32);
            let footprint = view.footprint(gpu, targets[0].1.stroke_view(), reach).unwrap();
            let mut e = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("actual linked destination material"),
            });
            for slot in 0..2 {
                let look = MaterialLook {
                    amount: [0.25, 0.75][slot],
                    source: patterned.then_some(&brush_source),
                    tile: 110.0 + slot as f32 * 37.0,
                    follows_camera: slot == 1,
                };
                if slot == 1 && !patterned {
                    // Also test the real partial carry/scissor/halo
                    // path around the destination selection edge.
                    view.carry_material(
                        gpu,
                        &mut e,
                        0,
                        slot,
                        targets[0].1.stroke_view(),
                        &look,
                        targets[slot + 1].1.stroke_target(),
                        &[IRect::new(8, 24, 24, 40)],
                        true,
                    );
                } else {
                    view.project_material(
                        gpu,
                        &mut e,
                        0,
                        slot,
                        targets[0].1.stroke_view(),
                        &look,
                        targets[slot + 1].1.stroke_target(),
                    );
                }
            }
            gpu.queue.submit([e.finish()]);
            // The same Color footprint is used for all three channels,
            // exactly as the core linking path does at pen lift.
            let mut work = Work { pixels: Vec::new(), undone: Vec::new(), redone: Vec::new(), footprint };
            for (doc, canvas) in &mut targets {
                let id = doc.current();
                let prior = canvas.steps_made();
                canvas.stroke_drawn(reach);
                canvas.end_stroke_within(work.footprint.clone());
                canvas.render(gpu, doc, None);
                let pixels = canvas.read_layer(gpu, id).unwrap();
                if work.footprint.is_empty() {
                    assert_eq!(canvas.steps_made(), prior);
                    assert!(canvas.undo_step().is_none());
                    assert_eq!(pixels, blank);
                    work.undone.push(pixels.clone());
                    work.redone.push(pixels.clone());
                } else {
                    assert_eq!(canvas.steps_made(), prior + 1);
                    assert!(canvas.undo_step().is_some());
                    canvas.undo();
                    canvas.render(gpu, doc, None);
                    work.undone.push(canvas.read_layer(gpu, id).unwrap());
                    assert!(canvas.redo_step().is_some());
                    canvas.redo();
                    canvas.render(gpu, doc, None);
                    work.redone.push(canvas.read_layer(gpu, id).unwrap());
                }
                work.pixels.push(pixels);
            }
            assert_eq!(gpu.errors(), 0);
            work
        };
        let at = |bytes: &[u8], x: u32| {
            let i = ((32 * SIDE + x) * 4) as usize;
            <[u8; 4]>::try_from(&bytes[i..i + 4]).unwrap()
        };
        let first = mask([255, 0, 0]);
        let old = run(Some(&first), 255, 1.0, false, true);
        assert_eq!(old.footprint, vec![IRect::new(8, 32, 16, 40)]);
        assert_eq!(at(&old.pixels[0], 15), [255, 0, 0, 255]);
        for x in [16, 17] {
            assert_eq!(at(&old.pixels[0], x), [0; 4]);
            assert_eq!(at(&old.pixels[1], x), [64, 64, 64, 255]);
            assert_eq!(at(&old.pixels[2], x), [191, 191, 191, 255]);
            // This is the actual former undo failure: leaked material
            // lies beyond the Color snapshot and remains on undo.
            assert_eq!(at(&old.undone[1], x), [64, 64, 64, 255]);
            assert_eq!(at(&old.undone[2], x), [191, 191, 191, 255]);
        }
        let reverse = mask([0, 255, 0]);
        let old_reverse = run(Some(&reverse), 255, 1.0, false, true);
        assert_eq!(at(&old_reverse.pixels[0], 16), [255, 0, 0, 255]);
        assert_eq!(at(&old_reverse.pixels[1], 16), [0; 4], "former reverse edge loses material entirely");

        // Mixed / reversed / zero selections, plus actual stroke opacity
        // and partial selection multiplying Color coverage once.
        for (values, screen_alpha, opacity, expected) in [
            ([255, 0, 0], 255, 1.0, [255, 0, 0]),
            ([128, 255, 0], 255, 1.0, [128, 255, 0]),
            ([0, 128, 255], 255, 1.0, [0, 128, 255]),
            ([0, 0, 255], 255, 1.0, [0, 0, 255]),
            ([0, 0, 0], 255, 1.0, [0, 0, 0]),
            ([0, 128, 0], 128, 0.5, [0, 32, 0]),
        ] {
            let current = run(Some(&mask(values)), screen_alpha, opacity, false, false);
            for (i, a) in expected.into_iter().enumerate() {
                let x = 15 + i as u32;
                assert_eq!(at(&current.pixels[0], x), [a, 0, 0, a]);
                let rough = (a as f32 * 0.25).round() as u8;
                let metal = (a as f32 * 0.75).round() as u8;
                // The existing half-float or byte stroke scratch may
                // quantize the source amount by one byte, but coverage
                // must be exactly that of Color, never multiplied twice.
                for (slot, v) in [(1, rough), (2, metal)] {
                    let p = at(&current.pixels[slot], x);
                    assert_eq!(p[3], a);
                    assert!(p[..3].iter().all(|&c| c.abs_diff(v) <= 1 && c <= a));
                    if a == 0 {
                        assert_eq!(p, [0; 4]);
                    }
                }
            }
            for (k, color) in current.pixels[0].as_chunks::<4>().0.iter().enumerate() {
                for slot in [1, 2] {
                    let p = &current.pixels[slot][k * 4..k * 4 + 4];
                    assert_eq!(p[3], color[3], "every linked destination has the exact Color alpha");
                    if color[3] == 0 {
                        assert_eq!(p, &[0; 4]);
                    } else {
                        let x = (k as u32 % SIDE) as i32;
                        let y = (k as u32 / SIDE) as i32;
                        assert!(current.footprint.iter().any(|r| r.x0 <= x && x < r.x1 && r.y0 <= y && y < r.y1));
                    }
                }
            }
            assert!(current.undone.iter().all(|p| p == &blank));
            assert_eq!(current.redone, current.pixels);
        }
        // Full selection is numerically identical to no selection,
        // including all interior and seam-growth bytes with varying
        // stroke alpha, source pattern, material amount and camera flag.
        let all = vec![255; (SIDE * SIDE) as usize];
        let unrestricted = run(None, 255, 1.0, true, true);
        assert_eq!(run(None, 255, 1.0, true, false), unrestricted);
        assert_eq!(run(Some(&all), 255, 1.0, true, false), unrestricted);
        eprintln!("NATIVE SELECTED MATERIAL DESTINATION AND EXACT UNDO EXECUTED: half={}", gpu.draws_half_floats());
    }

    #[test]
    fn native_selected_material_destination_coverage_and_linked_undo() {
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE SELECTED MATERIAL DESTINATION");
        };
        native_selected_material_destination(&gpu);
    }

    #[test]
    fn native_selected_material_destination_coverage_old_gpu_and_linked_undo() {
        let Ok(gpu) = Gpu::headless_old() else {
            return eprintln!("SKIPPED NATIVE SELECTED MATERIAL DESTINATION OLD GPU");
        };
        assert!(!gpu.draws_half_floats());
        native_selected_material_destination(&gpu);
    }

    #[test]
    fn native_unselected_dilation_keeps_only_internal_part_owner_and_actual_paint_grain_bytes() {
        use crate::{Canvas, StrokeStyle, StrokeTool};
        use menrva_engine::document::Document;
        use menrva_engine::geom::Vec2;
        use menrva_engine::stroke::Stamp;
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE INTERNAL DILATION BIND");
        };
        const SIDE: u32 = 32;
        const SCREEN: u32 = 96;
        let mesh = menrva_engine::mesh::read_obj(
            "v -2 -1 0\nv -0.1 -1 0\nv -0.1 1 0\nv -2 1 0\n\
             v 0.1 -1 0\nv 2 -1 0\nv 2 1 0\nv 0.1 1 0\n\
             vt 0.2 0.2\nvt 0.8 0.2\nvt 0.8 0.8\nvt 0.2 0.8\n\
             vt 0.3 0.1\nvt 0.9 0.1\nvt 0.9 0.7\nvt 0.3 0.7\n\
             usemtl A\nf 1/1 2/2 3/3 4/4\nusemtl B\nf 5/5 6/6 7/7 8/8\n",
            None,
        )
        .unwrap();
        assert_eq!(mesh.parts.len(), 2);
        let selection = material_source(&gpu, SIDE, &vec![0; (SIDE * SIDE) as usize]).unwrap();
        let grain_source =
            material_source(&gpu, 4, &[11, 95, 42, 230, 160, 52, 240, 77, 250, 81, 133, 34, 65, 210, 99, 188]).unwrap();
        let read_grain = |texture: &wgpu::Texture| -> Vec<u8> {
            let row = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
            assert!(SIDE <= row);
            let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("actual projected grain read"),
                size: u64::from(row * SIDE),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut e =
                gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("actual grain copy") });
            gpu.copy_texture_to_buffer(
                &mut e,
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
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
            buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
            crate::poll(&gpu.device, wgpu::PollType::wait_indefinitely()).unwrap();
            rx.try_recv().unwrap().unwrap();
            let data = buffer.slice(..).get_mapped_range().unwrap();
            let result = data.chunks_exact(row as usize).flat_map(|r| r[..SIDE as usize].iter().copied()).collect();
            drop(data);
            buffer.unmap();
            result
        };
        let run = |former: bool| {
            let mut view = MeshView::with_samples(&gpu, &mesh, SIDE, ALBEDO, 1);
            let mut projector = Projector::new(&gpu);
            projector.former_eager_dilation = former;
            view.projector = Some(projector);
            view.orbit = Orbit { target: [0.0; 3], rotation: UNTURNED, distance: 6.0, fov: 0.9 };
            view.show_environment(&gpu, false);
            let mut groups: [Option<wgpu::BindGroup>; 2] = [None, None];
            let mut results = Vec::new();
            for (phase, (part, selected)) in
                [(0, false), (0, false), (0, true), (1, true), (1, false), (0, false)].into_iter().enumerate()
            {
                // New screen/paint canvases each time. These are not in the
                // retained binding, and the empty external selection uses
                // the exact former temporary binding, not the everywhere mask.
                let mut screen_doc = Document::new(SCREEN, SCREEN);
                let mut screen = Canvas::new(&gpu, &screen_doc).unwrap();
                let style = StrokeStyle::new(StrokeTool::Paint, [0.8, 0.2 + phase as f32 * 0.05, 0.1], 1.0);
                screen.begin_stroke(screen_doc.current(), style);
                screen.add_stamps(&[Stamp::round(Vec2::new(48.0, 48.0), 35.0, 1.0)]);
                screen.render(&gpu, &mut screen_doc, None);
                let new_target = || {
                    let mut doc = Document::new(SIDE, SIDE);
                    doc.background_visible = false;
                    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
                    canvas.begin_drawn_stroke(doc.current(), style);
                    (doc, canvas)
                };
                let (mut doc, mut colour) = new_target();
                let (mut rough_doc, mut rough) = new_target();
                let (mut metal_doc, mut metal) = new_target();
                view.within = selected.then(|| selection.clone());
                let mut e = gpu
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("actual shared dilation") });
                let reach = view.project_stroke(
                    &gpu,
                    &mut e,
                    part,
                    screen.stroke_view(),
                    IRect::from_size(SCREEN, SCREEN),
                    SCREEN,
                    SCREEN,
                    colour.stroke_target(),
                );
                assert!(!reach.is_empty());
                let island = view.projector.as_ref().unwrap().islands[part].as_ref().unwrap();
                if former || selected && groups[part].is_none() {
                    assert!(
                        island.unselected_dilate.get().is_none(),
                        "external selection cannot initialize the internal-only slot"
                    );
                }
                if let Some(old) = &groups[part] {
                    assert_eq!(island.unselected_dilate.get(), Some(old));
                }
                view.project_material(
                    &gpu,
                    &mut e,
                    part,
                    0,
                    colour.stroke_view(),
                    &MaterialLook { amount: 0.45, source: None, tile: 100.0, follows_camera: false },
                    rough.stroke_target(),
                );
                view.project_material(
                    &gpu,
                    &mut e,
                    part,
                    1,
                    colour.stroke_view(),
                    &MaterialLook { amount: 0.73, source: Some(&grain_source), tile: 140.0, follows_camera: true },
                    metal.stroke_target(),
                );
                let grain = view
                    .project_grain(
                        &gpu,
                        &mut e,
                        part,
                        &GrainLook { source: &grain_source, tile: 180.0, follows_camera: phase % 2 == 0 },
                    )
                    .unwrap();
                gpu.queue.submit([e.finish()]);
                let island = view.projector.as_ref().unwrap().islands[part].as_ref().unwrap();
                if former {
                    assert!(island.unselected_dilate.get().is_none());
                } else {
                    let actual = island.unselected_dilate.get().unwrap();
                    if let Some(old) = &groups[part] {
                        assert_eq!(actual, old);
                    } else {
                        groups[part] = Some(actual.clone());
                    }
                }
                let grain_px = read_grain(grain.texture());
                assert!(grain_px.iter().any(|v| *v > 0));
                let finish = |canvas: &mut Canvas, doc: &mut Document| {
                    canvas.stroke_drawn(reach);
                    canvas.end_stroke();
                    canvas.render(&gpu, doc, None);
                    canvas.read_layer(&gpu, doc.current()).unwrap()
                };
                let color_px = finish(&mut colour, &mut doc);
                let rough_px = finish(&mut rough, &mut rough_doc);
                let metal_px = finish(&mut metal, &mut metal_doc);
                if selected {
                    assert!(color_px.iter().all(|&p| p == 0), "external zero selection must not become everywhere");
                    assert!(rough_px.iter().all(|&p| p == 0));
                    assert!(metal_px.iter().all(|&p| p == 0));
                } else {
                    assert!(color_px.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
                    assert!(rough_px.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
                    assert!(metal_px.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
                }
                view.set_albedo_view(&gpu, part, colour.composite_view());
                view.set_channel_view(&gpu, part, 1, Some(rough.composite_view()));
                view.set_channel_view(&gpu, part, 2, Some(metal.composite_view()));
                let picture = view.picture(&gpu, SCREEN, SCREEN, [0.0; 4]).unwrap();
                assert!(picture.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
                results.push((reach, color_px, rough_px, metal_px, grain_px, picture));
            }
            if !former {
                assert_ne!(groups[0], groups[1], "distinct exact island owners need distinct groups");
            }
            let p = view.projector.as_ref().unwrap();
            let count = |x: &std::sync::atomic::AtomicUsize| x.load(std::sync::atomic::Ordering::Relaxed);
            let work = (count(&p.dilate_calls), count(&p.dilate_creations), count(&p.external_dilate_creations));
            assert!(p.dilation_bind(&gpu, usize::MAX, None).is_none());
            assert_eq!(work, (count(&p.dilate_calls), count(&p.dilate_creations), count(&p.external_dilate_creations)));
            (results, work)
        };
        let (former, before) = run(true);
        let (current, after) = run(false);
        assert_eq!(former, current, "actual color, both material channels, grain and full model pixels");
        assert_eq!(before, (24, 24, 6));
        assert_eq!(after, (24, 8, 6), "two internal islands, two temporary masks and four temporary Color coverages");
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_external_projection_requires_exact_geometry_proof() {
        use crate::{Canvas, StrokeStyle, StrokeTool};
        use menrva_engine::document::Document;
        use menrva_engine::geom::Vec2;
        use menrva_engine::stroke::Stamp;
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE EXTERNAL PROJECTED GEOMETRY");
        };
        const SIDE: u32 = 64;
        const W: u32 = 113;
        const H: u32 = 79;
        let mesh = menrva_engine::mesh::read_obj(
            "v -0.5 -0.5 0.6\nv 0.5 -0.5 0.6\nv 0.5 0.5 0.6\nv -0.5 0.5 0.6\n\
             v -1.5 -1 0\nv 1.5 -1 0\nv 1.5 1 0\nv -1.5 1 0\n\
             vt 0.2 0.2\nvt 0.8 0.2\nvt 0.8 0.8\nvt 0.2 0.8\nvn 0 0 1\n\
             usemtl near\nf 1/1/1 2/2/1 3/3/1 4/4/1\n\
             usemtl far\nf 5/1/1 6/2/1 7/3/1 8/4/1\n",
            None,
        )
        .unwrap();
        let setup = |former: bool| {
            let mut view = MeshView::with_samples(&gpu, &mesh, SIDE, ALBEDO, 1);
            view.orbit = Orbit { target: [0.0; 3], rotation: UNTURNED, distance: 6.0, fov: 0.9 };
            view.former_unproved_projection_geometry = former;
            view
        };
        let style = StrokeStyle::new(StrokeTool::Paint, [0.8, 0.2, 0.1], 0.75);
        let mut screen_doc = Document::new(W, H);
        let mut screen = Canvas::new(&gpu, &screen_doc).unwrap();
        screen.begin_stroke(screen_doc.current(), style);
        screen.add_stamps(&[Stamp::round(Vec2::new(W as f32 / 2.0, H as f32 / 2.0), W as f32, 1.0)]);
        screen.render(&gpu, &mut screen_doc, None);
        let target = || {
            let mut doc = Document::new(SIDE, SIDE);
            doc.background_visible = false;
            let mut paint = Canvas::new(&gpu, &doc).unwrap();
            paint.begin_drawn_stroke(doc.current(), style);
            paint.render(&gpu, &mut doc, None);
            (doc, paint)
        };
        let encoder = || {
            gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("actual externally submitted projection"),
            })
        };
        let encode = |view: &mut MeshView, e: &mut wgpu::CommandEncoder, part: usize, paint: &Canvas, partial: bool| {
            let rects = [IRect::from_size(SIDE, SIDE)];
            assert!(view.project_into(
                &gpu,
                e,
                part,
                screen.stroke_view(),
                (W, H),
                paint.stroke_target(),
                Carried::Stroke,
                partial.then_some(Only { parts: &rects, afresh: true }),
            ));
        };
        let finish = |mut doc: Document, mut paint: Canvas| {
            let id = doc.current();
            paint.stroke_drawn(IRect::from_size(SIDE, SIDE));
            paint.end_stroke();
            paint.render(&gpu, &mut doc, None);
            paint.read_layer(&gpu, id).unwrap()
        };
        let run = |view: &mut MeshView, part: usize, partial: bool, refuse: bool| {
            let (doc, paint) = target();
            let mut e = encoder();
            encode(view, &mut e, part, &paint, partial);
            gpu.refuse_work(refuse);
            gpu.queue.submit([e.finish()]);
            gpu.refuse_work(false);
            gpu.wait().unwrap();
            if refuse { None } else { Some(finish(doc, paint)) }
        };
        let owner = |view: &MeshView, part: usize| {
            let island = view.projector.as_ref().unwrap().islands[part].as_ref().unwrap();
            (island.view.clone(), island.unselected_dilate.get().cloned())
        };
        let distance_status =
            |view: &mut MeshView| view.projector.as_mut().unwrap().seen_proof.as_mut().unwrap().status(&gpu);
        let island_status = |view: &mut MeshView, part: usize| {
            view.projector.as_mut().unwrap().islands[part].as_mut().unwrap().proof.as_mut().unwrap().status(&gpu)
        };
        let mut former = setup(true);
        let mut view = setup(false);
        let mut fresh = setup(false);
        let revealed = run(&mut fresh, 1, false, false).unwrap();
        assert!(revealed.as_chunks::<4>().0.iter().any(|px| px[3] > 0));
        assert!(revealed.as_chunks::<4>().0.iter().any(|px| px[3] == 0));
        for v in [&mut former, &mut view] {
            v.set_hidden(0, true);
        }
        let hidden = run(&mut former, 1, false, false).unwrap();
        assert_ne!(hidden, revealed);
        assert_eq!(run(&mut view, 1, false, false).unwrap(), hidden);
        assert_eq!(distance_status(&mut view), GeometryStatus::Proven);
        assert_eq!(island_status(&mut view, 1), GeometryStatus::Proven);
        let far_owner = owner(&view, 1);
        for v in [&mut former, &mut view] {
            v.set_hidden(0, false);
            assert!(run(v, 1, false, true).is_none());
        }
        assert_ne!(distance_status(&mut view), GeometryStatus::Proven);
        assert_eq!(island_status(&mut view, 1), GeometryStatus::Proven);
        let old = former.distance_measurements;
        assert_eq!(run(&mut former, 1, true, false).unwrap(), hidden);
        assert_eq!(former.distance_measurements, old);
        let before = view.distance_measurements;
        assert_eq!(run(&mut view, 1, true, false).unwrap(), revealed);
        assert_eq!(view.distance_measurements, before + 1);
        assert_eq!(owner(&view, 1), far_owner);
        assert_eq!(distance_status(&mut view), GeometryStatus::Proven);
        assert_eq!(run(&mut view, 1, true, false).unwrap(), revealed);
        assert_eq!(view.distance_measurements, before + 1, "proved exact key does no new distance work");

        // A first island fails separately from already-certified parts.
        assert!(run(&mut view, 0, false, true).is_none());
        let failed = owner(&view, 0);
        assert_eq!(island_status(&mut view, 0), GeometryStatus::Failed);
        assert_eq!(owner(&view, 1), far_owner);
        // Linked material may be the next separate geometry consumer.
        // Supply an independently rendered Color stroke, not the failed
        // Color output; only the island's custody is under test here.
        let (_colour_doc, colour) = target();
        let mut e = encoder();
        encode(&mut fresh, &mut e, 0, &colour, false);
        gpu.queue.submit([e.finish()]);
        gpu.wait().unwrap();
        let material = |v: &mut MeshView| {
            let (doc, paint) = target();
            let mut e = encoder();
            v.project_material(
                &gpu,
                &mut e,
                0,
                0,
                colour.stroke_view(),
                &MaterialLook { amount: 0.62, source: None, tile: 100.0, follows_camera: false },
                paint.stroke_target(),
            );
            gpu.queue.submit([e.finish()]);
            gpu.wait().unwrap();
            finish(doc, paint)
        };
        let expected_material = material(&mut fresh);
        assert!(expected_material.as_chunks::<4>().0.iter().any(|px| px[3] > 0));
        assert_eq!(material(&mut view), expected_material);
        let near = run(&mut fresh, 0, false, false).unwrap();
        assert_eq!(run(&mut view, 0, true, false).unwrap(), near);
        assert_ne!(owner(&view, 0), failed);
        assert_eq!(owner(&view, 1), far_owner);
        assert_eq!(island_status(&mut view, 0), GeometryStatus::Proven);

        // An unsubmitted encoder leaves a pending receipt; a second
        // draw in it may redraw the identical island without replacing
        // that texture or group. Dropping it proves neither attempt.
        let mut pending = setup(false);
        let (doc_a, a) = target();
        let (doc_b, b) = target();
        let mut e = encoder();
        encode(&mut pending, &mut e, 0, &a, true);
        let pending_owner = owner(&pending, 0);
        assert_eq!(distance_status(&mut pending), GeometryStatus::Pending);
        assert_eq!(island_status(&mut pending, 0), GeometryStatus::Pending);
        let before = pending.distance_measurements;
        encode(&mut pending, &mut e, 0, &b, true);
        assert_eq!(owner(&pending, 0), pending_owner);
        assert_eq!(pending.distance_measurements, before + 1);
        drop(e);
        drop((doc_a, a, doc_b, b));
        assert_eq!(distance_status(&mut pending), GeometryStatus::Failed);
        assert_eq!(island_status(&mut pending, 0), GeometryStatus::Failed);
        assert_eq!(run(&mut pending, 0, true, false).unwrap(), near);
        assert_ne!(owner(&pending, 0), pending_owner);

        // Even a successful map callback is not enough. Ask for the
        // mark in a command which is never submitted, then map the
        // actual untouched GPU buffer through a different command.
        let blank = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("actual unearned geometry marker"),
            size: crate::proof::MARK_BYTES,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut never = encoder();
        let absent = gpu.mark(&mut never, &blank, 0).unwrap();
        drop(never);
        let read = encoder();
        let signal = GeometryMapState::new(std::sync::atomic::AtomicU8::new(GEOMETRY_WAITING));
        let ticket = GeometryMapTicket(signal.clone());
        read.map_buffer_on_submit(&blank, wgpu::MapMode::Read, 0..absent.end(), move |r| ticket.complete(r.is_ok()));
        gpu.queue.submit([read.finish()]);
        gpu.wait().unwrap();
        use std::sync::atomic::Ordering;
        assert_eq!(signal.load(Ordering::Acquire), GEOMETRY_MAPPED);
        let mut unearned = GeometryProof::Pending { buffer: blank, mark: absent, state: signal };
        assert_eq!(unearned.status(&gpu), GeometryStatus::Failed);

        // The independently owned ticket cannot certify a later attempt.
        let old = GeometryMapState::new(std::sync::atomic::AtomicU8::new(GEOMETRY_WAITING));
        let next = GeometryMapState::new(std::sync::atomic::AtomicU8::new(GEOMETRY_WAITING));
        GeometryMapTicket(old.clone()).complete(true);
        assert_eq!(old.load(Ordering::Acquire), GEOMETRY_MAPPED);
        assert_eq!(next.load(Ordering::Acquire), GEOMETRY_WAITING);
        drop(GeometryMapTicket(next.clone()));
        assert_eq!(next.load(Ordering::Acquire), GEOMETRY_FAILED);
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_projected_selection_proves_coverage_and_retires_only_unverified_receipts() {
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE PROVED PROJECTED SELECTION");
        };
        const SIDE: u32 = 64;
        const W: u32 = 113;
        const H: u32 = 79;
        let mesh = menrva_engine::mesh::read_obj(
            "v -0.5 -0.5 0.6\nv 0.5 -0.5 0.6\nv 0.5 0.5 0.6\nv -0.5 0.5 0.6\n\
             v -1.5 -1 0\nv 1.5 -1 0\nv 1.5 1 0\nv -1.5 1 0\n\
             vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvn 0 0 1\n\
             usemtl near\nf 1/1/1 2/2/1 3/3/1 4/4/1\n\
             usemtl far\nf 5/1/1 6/2/1 7/3/1 8/4/1\n",
            None,
        )
        .unwrap();
        assert_eq!(mesh.parts.len(), 2);
        let setup = || {
            let mut view = MeshView::with_samples(&gpu, &mesh, SIDE, ALBEDO, 1);
            view.orbit = Orbit { target: [0.0; 3], rotation: UNTURNED, distance: 6.0, fov: 0.9 };
            view
        };
        let coverage: Vec<u8> = (0..H).flat_map(|y| (0..W).map(move |x| (32 + (x * 5 + y * 7) % 223) as u8)).collect();
        let mut view = setup();
        let owner = |view: &MeshView, part: usize| {
            view.projector
                .as_ref()
                .and_then(|p| p.islands.get(part))
                .and_then(Option::as_ref)
                .map(|i| (i.view.clone(), i.unselected_dilate.get().cloned()))
        };
        // The actual former project and separately proved readback.
        // Also exercises a measured partial projection after a refused
        // new one, using its ordinary render passes and texture format.
        let former = |view: &mut MeshView, part, partial: bool, refuse: bool| {
            let source = gpu.texture_with_data(
                &wgpu::TextureDescriptor {
                    label: Some("actual former screen coverage"),
                    size: wgpu::Extent3d { width: W, height: H, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::R8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                &coverage,
            );
            let target = gpu.texture(&wgpu::TextureDescriptor {
                label: Some("actual former projected coverage"),
                size: wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: COVERAGE,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let output = target.create_view(&Default::default());
            let mut e = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("actual former coverage render"),
            });
            let rects = [IRect::from_size(SIDE, SIDE)];
            assert!(view.project_into(
                &gpu,
                &mut e,
                part,
                &source.create_view(&Default::default()),
                (W, H),
                &output,
                Carried::Coverage,
                partial.then_some(Only { parts: &rects, afresh: true }),
            ));
            if refuse {
                // A known unrelated retained target. The later copy
                // succeeds but cannot certify this refused projection.
                let mut old = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("known stale coverage target"),
                });
                drop(old.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("known stale full mask"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &output,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                }));
                gpu.queue.submit([old.finish()]);
                gpu.refuse_work(true);
            }
            gpu.queue.submit([e.finish()]);
            if refuse {
                gpu.refuse_work(false);
            }
            read_texture(&gpu, &target, SIDE, SIDE)
                .unwrap()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|px| px[0])
                .collect::<Vec<_>>()
        };
        let mut reference = setup();
        reference.former_unproved_projection_geometry = true;
        let expected_near = former(&mut reference, 0, false, false);
        assert!(expected_near.iter().any(|&p| p > 0));
        let bad_old = former(&mut reference, 0, false, true);
        assert!(bad_old.iter().all(|&p| p == 255));
        assert_ne!(bad_old, expected_near, "successful later copy is not proof of the projection");

        // A completely cold failed request constructed the projector
        // itself and encoded a first island and distance. None of
        // those new owners has yet served a proven draw.
        gpu.refuse_work(true);
        let cold = view.project_coverage(&gpu, 0, &coverage, W, H);
        gpu.refuse_work(false);
        assert!(cold.is_err());
        assert!(view.projector.is_none());
        assert_eq!(view.project_coverage(&gpu, 0, &coverage, W, H).unwrap(), expected_near);
        let near_owner = owner(&view, 0).unwrap();
        // A first island on a different part can fail while the existing
        // projector and previously proven near island remain owned.
        gpu.refuse_work(true);
        let new_part = view.project_coverage(&gpu, 1, &coverage, W, H);
        gpu.refuse_work(false);
        assert!(new_part.is_err());
        assert!(view.projector.as_ref().unwrap().seen.is_none());
        assert!(owner(&view, 1).is_none());
        assert_eq!(owner(&view, 0), Some(near_owner.clone()));
        let expected_far = view.project_coverage(&gpu, 1, &coverage, W, H).unwrap();
        let far_owner = owner(&view, 1).unwrap();
        assert!(expected_far.iter().any(|&p| p > 0) && expected_far.contains(&0));
        assert!(view.projector.as_ref().unwrap().seen.is_some());
        assert!(near_owner.1.is_some() && far_owner.1.is_some());

        // Warm a measurably different distance map with the front
        // occluder hidden. Reveal it and refuse the next projection.
        // A prematurely published seen key would now claim that the
        // old rear-only distances belong to the revealed front.
        view.set_hidden(0, true);
        let hidden_far = view.project_coverage(&gpu, 1, &coverage, W, H).unwrap();
        assert_ne!(hidden_far, expected_far);
        view.set_hidden(0, false);
        reference.set_hidden(0, true);
        assert_eq!(former(&mut reference, 1, false, false), hidden_far);
        reference.set_hidden(0, false);
        let _ = former(&mut reference, 1, false, true);
        let old_measures = reference.distance_measurements;
        let stale_incremental = former(&mut reference, 1, true, false);
        assert_eq!(reference.distance_measurements, old_measures);
        assert_eq!(stale_incremental, hidden_far);
        assert_ne!(stale_incremental, expected_far, "former failed render left an unearned distance receipt");

        // Once islands have actually been drawn, the failed readback
        // must not discard the independently valid immutable owners.
        gpu.refuse_work(true);
        let warm = view.project_coverage(&gpu, 1, &coverage, W, H);
        gpu.refuse_work(false);
        assert!(warm.is_err());
        assert!(view.projector.as_ref().unwrap().seen.is_none());
        assert_eq!(owner(&view, 0), Some(near_owner.clone()));
        assert_eq!(owner(&view, 1), Some(far_owner.clone()));
        let measures = view.distance_measurements;
        assert_eq!(former(&mut view, 1, true, false), expected_far);
        assert_eq!(view.distance_measurements, measures + 1, "partial carry cannot reuse unproved distance");
        assert_eq!(owner(&view, 1), Some(far_owner.clone()));

        view.paint_through = true;
        let through = view.project_coverage(&gpu, 1, &coverage, W, H).unwrap();
        assert_ne!(through, expected_far);
        assert_eq!(through, hidden_far);
        view.paint_through = false;
        view.set_hidden(0, true);
        assert_eq!(view.project_coverage(&gpu, 1, &coverage, W, H).unwrap(), through);
        view.set_hidden(0, false);
        let empty = vec![0; (W * H) as usize];
        assert!(
            view.project_coverage(&gpu, 1, &empty, W, H).unwrap().iter().all(|&p| p == 0),
            "a proved empty mask is a legitimate success"
        );

        // Malformed/refused requests leave prior valid state as it was
        // rather than allocating or advertising an empty mask.
        let seen = view.projector.as_ref().unwrap().seen.clone();
        let before = crate::work_sent_here();
        assert!(view.project_coverage(&gpu, usize::MAX, &coverage, W, H).is_err());
        assert!(view.project_coverage(&gpu, 0, &coverage[..coverage.len() - 1], W, H).is_err());
        let mut too_many = coverage.clone();
        too_many.push(1);
        assert!(view.project_coverage(&gpu, 0, &too_many, W, H).is_err());
        let max = gpu.max_texture_size();
        if max < u32::MAX {
            assert!(matches!(view.project_coverage(&gpu, 0, &[], max + 1, 1), Err(GpuError::TooLarge(..))));
        }
        assert_eq!(crate::work_sent_here(), before);
        assert_eq!(view.projector.as_ref().unwrap().seen, seen);
        assert_eq!(owner(&view, 0), Some(near_owner));
        assert_eq!(owner(&view, 1), Some(far_owner));
        assert_eq!(
            view.project_coverage(&gpu, 1, &[0], 0, 0).unwrap(),
            view.project_coverage(&gpu, 1, &[0], 1, 1).unwrap(),
            "existing normalized dimensions"
        );
        assert_eq!(gpu.errors(), 0);
        eprintln!(
            "NATIVE PROVED PROJECTED SELECTION EXECUTED: same-command proof, exact coverage, cold/warm island custody"
        );
    }

    #[test]
    fn native_model_picture_proves_render_and_first_strip_before_publishing_pixels() {
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE PROVED MODEL PICTURE");
        };
        const W: u32 = 113;
        const H: u32 = 97;
        const STRIP: u64 = 512 * 16; // odd RGB row: 452 bytes padded to 512
        let mesh = menrva_engine::mesh::read_obj(
            "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\n\
             vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvn 0 0 1\n\
             usemtl Paint\nf 1/1/1 2/2/1 3/3/1 4/4/1\n",
            None,
        )
        .unwrap();
        let orbit = Orbit { target: [0.0; 3], rotation: Orbit::rotation_of(0.23, 0.11), distance: 6.0, fov: 0.9 };
        let clear = [0.13, 0.07, 0.31, 1.0];
        let convert = Some([[0.8, 0.1, 0.0], [0.1, 0.9, 0.1], [0.0, 0.1, 0.8]]);
        for format in [ALBEDO, wgpu::TextureFormat::Bgra8Unorm] {
            let mut view = MeshView::with_samples(&gpu, &mesh, 32, format, 1);
            view.orbit = orbit;
            view.show_environment(&gpu, false);
            view.set_base(&gpu, 0, [0.8, 0.2, 0.1]);
            view.set_convert(convert);
            let mask = material_source(&gpu, 32, &vec![255; 32 * 32]).unwrap();
            view.selection = Some(ShownSelection { mask, part: 0, look: SelectionLook::Fill([0.2, 0.5, 0.7]) });
            let encode = |view: &mut MeshView, w: u32, h: u32| {
                let target = gpu.texture(&wgpu::TextureDescriptor {
                    label: Some("actual model picture receipt"),
                    size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                let mut encoder = gpu
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("actual model rendering") });
                let kept = view.convert.take();
                view.render(&gpu, &mut encoder, &target.create_view(&Default::default()), w, h, clear);
                view.convert = kept;
                (target, encoder)
            };
            let rgba = |mut bytes: Vec<u8>| {
                if format == wgpu::TextureFormat::Bgra8Unorm {
                    for p in bytes.as_chunks_mut::<4>().0 {
                        p.swap(0, 2);
                    }
                }
                bytes
            };
            // Former exact two-submission route, including the real
            // render and profile restoration, plus the usual pixel order.
            let (target, encoder) = encode(&mut view, W, H);
            let before = crate::work_sent_here();
            gpu.queue.submit([encoder.finish()]);
            let expected = rgba(read_texture(&gpu, &target, W, H).unwrap());
            assert_eq!(crate::work_sent_here() - before, 2);
            assert_eq!(expected.len(), (W * H * 4) as usize);
            assert!(expected.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
            assert!(expected.as_chunks::<4>().0.iter().any(|p| p != &expected[..4]));
            assert_eq!(view.picture(&gpu, W, H, clear).unwrap(), expected);
            assert_eq!(view.convert, convert);

            let (target, encoder) = encode(&mut view, W, H);
            let before = crate::work_sent_here();
            let single = rgba(read_rendered_texture(&gpu, &target, W, H, encoder).unwrap());
            assert_eq!(single, expected);
            assert_eq!(crate::work_sent_here() - before, 1);

            // The same native picture and actual odd padded row, forced
            // into small bounded strips without a huge fixture. Each copy
            // is proved and the first strip shares its render command.
            let (target, encoder) = encode(&mut view, W, H);
            let before = crate::work_sent_here();
            let striped =
                crate::canvas::read_rendered_texture_in_strips_for_test(&gpu, &target, W, H, encoder, STRIP).unwrap();
            assert_eq!(rgba(striped), expected);
            assert_eq!(crate::work_sent_here() - before, u64::from(H.div_ceil(16)));

            // Actual source witness for the previous bug: refuse only
            // the encoded render, then permit the later copy+proof. It
            // returns Ok for a target that has not rendered this model.
            let (target, encoder) = encode(&mut view, W, H);
            let stale_view = target.create_view(&Default::default());
            let mut seed = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("deliberately unrelated old target pixels"),
            });
            drop(seed.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("known earlier green target"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &stale_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.0, g: 1.0, b: 0.0, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            }));
            gpu.queue.submit([seed.finish()]);
            gpu.refuse_work(true);
            gpu.queue.submit([encoder.finish()]);
            gpu.refuse_work(false);
            let unrendered = rgba(read_texture(&gpu, &target, W, H).unwrap());
            assert_eq!(unrendered, [0u8, 255, 0, 255].repeat((W * H) as usize));
            assert_ne!(unrendered, expected, "the later proof did not prove the earlier render");

            // Same failure with the render and first copy/mark together.
            // The first proof fails, and later strips are never submitted.
            let (target, encoder) = encode(&mut view, W, H);
            let before = crate::work_sent_here();
            gpu.refuse_work(true);
            let denied = crate::canvas::read_rendered_texture_in_strips_for_test(&gpu, &target, W, H, encoder, STRIP);
            gpu.refuse_work(false);
            assert!(denied.is_err(), "no successful unrendered capture");
            assert_eq!(crate::work_sent_here() - before, 1);
            let (target, encoder) = encode(&mut view, W, H);
            let before = crate::work_sent_here();
            gpu.refuse_work(true);
            let denied = read_rendered_texture(&gpu, &target, W, H, encoder);
            gpu.refuse_work(false);
            assert!(denied.is_err());
            assert_eq!(crate::work_sent_here() - before, 1);
            assert_eq!(view.picture(&gpu, W, H, clear).unwrap(), expected);
            assert_eq!(view.convert, convert);

            // The actual row capture's temporary orientation/visibility
            // and texture-profile state still restore on a refused render.
            let hidden = view.hidden.clone();
            let kept_orbit = view.orbit;
            let has_backdrop = view.backdrop.is_some();
            let has_grid = view.grid.is_some();
            gpu.refuse_work(true);
            let refused_row = view.submesh_picture_from(&gpu, 0, 48, orbit);
            gpu.refuse_work(false);
            assert!(refused_row.is_err());
            assert_eq!(view.hidden, hidden);
            assert_eq!(view.orbit, kept_orbit);
            assert_eq!(view.backdrop.is_some(), has_backdrop);
            assert_eq!(view.grid.is_some(), has_grid);
            assert_eq!(view.convert, convert);
            assert_eq!(view.picture(&gpu, W, H, clear).unwrap(), expected);
            assert_eq!(gpu.errors(), 0);
        }
        eprintln!(
            "NATIVE PROVED MODEL PICTURES EXECUTED: same-command proof, exact RGBA/BGRA and strips, refused rendering"
        );
    }

    fn native_refused_footprint_retains_full_undo(gpu: &Gpu) {
        use crate::{Canvas, StrokeStyle, StrokeTool};
        use menrva_engine::document::Document;
        const SIDE: u32 = 257;
        const SCREEN: u32 = 64;
        let mesh = menrva_engine::mesh::read_obj(
            "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\n\
             vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvn 0 0 1\n\
             usemtl Paint\nf 1/1/1 2/2/1 3/3/1 4/4/1\n",
            None,
        )
        .unwrap();
        let mut view = MeshView::with_samples(gpu, &mesh, SIDE, ALBEDO, 1);
        view.orbit = Orbit { target: [0.0; 3], rotation: UNTURNED, distance: 6.0, fov: 0.9 };
        let texture = |side, data: &[u8]| {
            gpu.texture_with_data(
                &wgpu::TextureDescriptor {
                    label: Some("actual footprint refusal source"),
                    size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: ALBEDO,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                data,
            )
            .create_view(&Default::default())
        };
        let blank = vec![0u8; (SIDE * SIDE * 4) as usize];
        let mut earlier_bytes = blank.clone();
        earlier_bytes[..4].copy_from_slice(&[0, 177, 0, 255]);
        let earlier = texture(SIDE, &earlier_bytes);
        let empty = texture(SIDE, &blank);
        // Flush source initialization, independently of later refused
        // readback commands.
        assert!(gpu.takes_work().is_ok());
        let full = IRect::from_size(SIDE, SIDE);
        let want_earlier = vec![IRect::new(0, 0, 16, 16)];
        let want_last = vec![IRect::new(256, 256, 257, 257)];
        let read_owner = |view: &MeshView| {
            if gpu.computes() {
                (view.footprint.as_ref().unwrap().read.clone(), FOOTPRINT_BYTES)
            } else {
                (view.footprint_marks.as_ref().unwrap().read.clone(), u64::from(MARKS_ROW * FOOTPRINT_TILES))
            }
        };
        let raw_payload = |buffer: &wgpu::Buffer, bytes| {
            let (tx, rx) = std::sync::mpsc::channel();
            buffer.slice(..bytes).map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            gpu.wait().unwrap();
            rx.recv().unwrap().unwrap();
            let mapped = buffer.slice(..bytes).get_mapped_range().unwrap();
            let data = mapped.to_vec();
            drop(mapped);
            buffer.unmap();
            data
        };

        // First use: an empty readback buffer is not evidence of an
        // empty stroke when the actual work was refused.
        gpu.refuse_work(true);
        let denied_cold = view.footprint(gpu, &earlier, full);
        gpu.refuse_work(false);
        assert_eq!(denied_cold, None);
        let (owner, bytes) = read_owner(&view);
        assert_eq!(owner.size(), bytes + crate::proof::MARK_BYTES);
        assert_eq!(view.footprint(gpu, &earlier, full), Some(want_earlier.clone()));
        assert_eq!(read_owner(&view), (owner.clone(), bytes));
        let warm_payload = raw_payload(&owner, bytes);
        assert!(warm_payload.iter().any(|&b| b != 0));

        let screen = texture(SCREEN, &[255u8, 0, 0, 255].repeat((SCREEN * SCREEN) as usize));
        let mut selection = vec![0; (SIDE * SIDE) as usize];
        *selection.last_mut().unwrap() = 255;
        view.within = Some(material_source(gpu, SIDE, &selection).unwrap());
        let mut doc = Document::new(SIDE, SIDE);
        doc.background_visible = false;
        let mut paint = Canvas::new(gpu, &doc).unwrap();
        let id = doc.current();
        paint.render(gpu, &mut doc, None);
        assert_eq!(paint.read_layer(gpu, id).unwrap(), blank);
        let style = StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0);
        paint.begin_drawn_stroke(id, style);
        let mut e = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("actual stroke before refused footprint"),
        });
        let reach = view.project_stroke(
            gpu,
            &mut e,
            0,
            &screen,
            IRect::from_size(SCREEN, SCREEN),
            SCREEN,
            SCREEN,
            paint.stroke_target(),
        );
        gpu.queue.submit([e.finish()]);
        assert_eq!(reach, full);
        // Refuse only the footprint submission, not the native projected
        // stroke. The original buffer still holds the unrelated first
        // corner's marks. Unproved decoding would claim it reached there.
        gpu.refuse_work(true);
        let denied = view.footprint(gpu, paint.stroke_view(), reach);
        gpu.refuse_work(false);
        assert_eq!(denied, None);
        assert_eq!(read_owner(&view), (owner.clone(), bytes));
        assert_eq!(raw_payload(&owner, bytes), warm_payload, "real stale marks remain in the same buffer");
        assert_eq!(view.footprint(gpu, paint.stroke_view(), reach), Some(want_last.clone()));
        assert_eq!(read_owner(&view), (owner.clone(), bytes));

        // The actual caller's None branch preserves broad bounds. It
        // must snapshot the real final texel even when the earlier mark
        // would have named a disjoint tile.
        paint.stroke_drawn(reach);
        let steps = paint.steps_made();
        match denied {
            Some(rects) => paint.end_stroke_within(rects),
            None => paint.end_stroke(),
        }
        paint.render(gpu, &mut doc, None);
        let mut final_bytes = blank.clone();
        final_bytes[(SIDE * SIDE * 4 - 4) as usize..].copy_from_slice(&[255, 0, 0, 255]);
        assert_eq!(paint.steps_made(), steps + 1);
        assert_eq!(paint.read_layer(gpu, id).unwrap(), final_bytes);
        assert!(paint.undo_step().is_some());
        paint.undo();
        paint.render(gpu, &mut doc, None);
        assert_eq!(paint.read_layer(gpu, id).unwrap(), blank);
        assert!(paint.redo_step().is_some());
        paint.redo();
        paint.render(gpu, &mut doc, None);
        assert_eq!(paint.read_layer(gpu, id).unwrap(), final_bytes);

        // Repeated opposite and genuinely empty reads: a refused one
        // stays None, a proven empty one is Some(empty), and the exact
        // retained readback buffer can still be mapped after mismatch.
        for source in [&earlier, &empty, &earlier] {
            gpu.refuse_work(true);
            let denied = view.footprint(gpu, source, full);
            gpu.refuse_work(false);
            assert_eq!(denied, None);
            let expected = if source == &empty { Vec::new() } else { want_earlier.clone() };
            assert_eq!(view.footprint(gpu, source, full), Some(expected));
            assert_eq!(read_owner(&view), (owner.clone(), bytes));
        }
        assert_eq!(gpu.errors(), 0);
        eprintln!(
            "NATIVE REFUSED FOOTPRINT, EXACT BUFFER RECOVERY AND WHOLE UNDO EXECUTED: compute={}",
            gpu.computes()
        );
    }

    #[test]
    fn native_refused_projected_footprint_compute_retains_full_undo() {
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE REFUSED COMPUTE FOOTPRINT: no GPU");
        };
        if !gpu.computes() {
            return eprintln!("SKIPPED NATIVE REFUSED COMPUTE FOOTPRINT: no compute support");
        }
        native_refused_footprint_retains_full_undo(&gpu);
    }

    #[test]
    fn native_refused_projected_footprint_fragment_retains_full_undo() {
        let Ok(gpu) = Gpu::headless_old() else {
            return eprintln!("SKIPPED NATIVE REFUSED FRAGMENT FOOTPRINT: no old GPU");
        };
        assert!(!gpu.computes());
        native_refused_footprint_retains_full_undo(&gpu);
    }

    #[test]
    fn projected_footprint_grid_covers_every_admitted_side_in_fixed_storage() {
        let mut former_overflow = 0;
        for side in 64u32..=4096 {
            let old = (side / FOOTPRINT_TILES).max(8).next_multiple_of(8);
            let tile = footprint_tile(side);
            let across = side.div_ceil(tile);
            assert!(tile >= 8 && tile.is_multiple_of(8));
            assert!((1..=FOOTPRINT_TILES).contains(&across), "side {side}, tile {tile}");
            let corner = (side - 1) / tile;
            assert_eq!(corner, across - 1);
            assert!(u64::from(corner * across + corner) < FOOTPRINT_BYTES * 8);
            if side.div_ceil(old) <= FOOTPRINT_TILES {
                assert_eq!(tile, old, "previously supported grid must retain its exact tile stride");
            } else {
                former_overflow += 1;
                assert_eq!(tile, old + 8);
            }
        }
        assert_eq!(former_overflow, 465);
        assert_eq!(footprint_tile(256), 8);
        assert_eq!(footprint_tile(257), 16);
        assert_eq!(footprint_tile(287), 16);
        assert_eq!(footprint_tile(288), 16);
        assert_eq!(footprint_tile(513), 24);
    }

    fn native_projected_last_texel_footprint_and_history(gpu: &Gpu) {
        use crate::{Canvas, StrokeStyle, StrokeTool};
        use menrva_engine::document::Document;
        const SCREEN: u32 = 64;
        let mesh = menrva_engine::mesh::read_obj(
            "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\n\
             vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvn 0 0 1\n\
             usemtl Paint\nf 1/1/1 2/2/1 3/3/1 4/4/1\n",
            None,
        )
        .unwrap();
        assert_eq!(mesh.parts.len(), 1);
        let stroke = gpu.texture_with_data(
            &wgpu::TextureDescriptor {
                label: Some("actual opaque red screen source"),
                size: wgpu::Extent3d { width: SCREEN, height: SCREEN, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: ALBEDO,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            &[255u8, 0, 0, 255].repeat((SCREEN * SCREEN) as usize),
        );
        let source = stroke.create_view(&Default::default());
        for (side, corner) in [(256u32, 248), (257, 256), (287, 272), (288, 272), (513, 504)] {
            let mut view = MeshView::with_samples(gpu, &mesh, side, ALBEDO, 1);
            view.orbit = Orbit { target: [0.0; 3], rotation: UNTURNED, distance: 6.0, fov: 0.9 };
            let mut mask = vec![0; (side * side) as usize];
            *mask.last_mut().unwrap() = 255;
            view.within = Some(material_source(gpu, side, &mask).unwrap());
            let mut doc = Document::new(side, side);
            doc.background_visible = false;
            let mut paint = Canvas::new(gpu, &doc).unwrap();
            let id = doc.current();
            paint.render(gpu, &mut doc, None);
            let blank = vec![0u8; (side * side * 4) as usize];
            assert_eq!(paint.read_layer(gpu, id).unwrap(), blank);
            let mut one = blank.clone();
            one[(side * side * 4 - 4) as usize..].copy_from_slice(&[255, 0, 0, 255]);
            let style = StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0);
            // A real projected full chart, restricted by a mask to only its
            // last texel. The broad geometric stroke bounds intentionally
            // remain; the footprint alone tells Canvas what history to keep.
            let project = |view: &mut MeshView, paint: &mut Canvas| {
                paint.begin_drawn_stroke(id, style);
                let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("actual admitted last texel"),
                });
                let reach = view.project_stroke(
                    gpu,
                    &mut encoder,
                    0,
                    &source,
                    IRect::from_size(SCREEN, SCREEN),
                    SCREEN,
                    SCREEN,
                    paint.stroke_target(),
                );
                gpu.queue.submit([encoder.finish()]);
                assert_eq!(reach, IRect::from_size(side, side));
                let footprint = view.footprint(gpu, paint.stroke_view(), reach).unwrap();
                paint.stroke_drawn(reach);
                (reach, footprint)
            };
            let (reach, footprint) = project(&mut view, &mut paint);
            let want = vec![IRect::new(corner, corner, side as i32, side as i32)];
            assert_eq!(footprint, want, "whole last tile at texture side {side}");
            // Also exercise workgroup origin alignment with a reach that
            // names only the last texel, rather than the whole chart.
            let last = side as i32 - 1;
            assert_eq!(
                view.footprint(gpu, paint.stroke_view(), IRect::new(last, last, last + 1, last + 1)),
                Some(want)
            );
            assert_eq!(view.footprint(gpu, paint.stroke_view(), IRect::EMPTY), Some(Vec::new()));
            if let Some(frag) = view.footprint_marks.as_ref() {
                // A malformed future caller must refuse an unrepresentable
                // grid, not truncate it and claim a complete undo footprint.
                assert!(frag.marked(gpu, paint.stroke_view(), &[0, 0, 1, 1, 8, 33, 0, 0], 33).is_none());
                assert!(frag.marked(gpu, paint.stroke_view(), &[0, 0, 1, 1, 8, 33, 0, 0], 32).is_none());
            }
            let before = paint.steps_made();
            paint.end_stroke_within(footprint);
            paint.render(gpu, &mut doc, None);
            assert_eq!(paint.steps_made(), before + 1);
            assert_eq!(paint.read_layer(gpu, id).unwrap(), one, "actual one-pixel paint at side {side}");
            assert!(paint.undo_step().is_some());
            paint.undo();
            paint.render(gpu, &mut doc, None);
            assert_eq!(paint.read_layer(gpu, id).unwrap(), blank, "all RGBA bytes restored at side {side}");
            assert!(paint.redo_step().is_some());
            paint.redo();
            paint.render(gpu, &mut doc, None);
            assert_eq!(paint.read_layer(gpu, id).unwrap(), one, "all RGBA bytes reproduced at side {side}");

            // A truly empty admitted stroke has no footprint, does not
            // change the prior one-pixel artwork, and adds no undo step.
            *mask.last_mut().unwrap() = 0;
            view.within = Some(material_source(gpu, side, &mask).unwrap());
            let previous = paint.undo_step();
            let steps = paint.steps_made();
            let (empty_reach, empty) = project(&mut view, &mut paint);
            assert_eq!(empty_reach, reach);
            assert!(empty.is_empty());
            paint.end_stroke_within(empty);
            paint.render(gpu, &mut doc, None);
            assert_eq!(paint.steps_made(), steps);
            assert_eq!(paint.undo_step(), previous);
            assert_eq!(paint.read_layer(gpu, id).unwrap(), one);
            assert_eq!(gpu.errors(), 0);
        }
        eprintln!("NATIVE PROJECTED LAST-PIXEL FOOTPRINT AND EXACT UNDO EXECUTED: compute={}", gpu.computes());
    }

    #[test]
    fn native_projected_last_texel_footprint_compute_and_undo() {
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE LAST-TEXEL COMPUTE: no headless GPU");
        };
        if !gpu.computes() {
            return eprintln!("SKIPPED NATIVE LAST-TEXEL COMPUTE: no compute support");
        }
        native_projected_last_texel_footprint_and_history(&gpu);
    }

    #[test]
    fn native_projected_last_texel_footprint_fragment_and_undo() {
        let Ok(gpu) = Gpu::headless_old() else {
            return eprintln!("SKIPPED NATIVE LAST-TEXEL FRAGMENT: no old GPU");
        };
        assert!(!gpu.computes());
        native_projected_last_texel_footprint_and_history(&gpu);
    }

    #[test]
    fn native_projected_stroke_frontiers_keep_exact_carry_footprint_paint_and_history() {
        use crate::{Canvas, StrokeStyle, StrokeTool};
        use menrva_engine::document::Document;
        use menrva_engine::geom::Vec2;
        use menrva_engine::stroke::Stamp;

        const SIDE: u32 = 137;
        const SCREEN: u32 = 96;
        const OBJ: &str = "v -2 -1 0\nv -0.1 -1 0\nv -0.1 1 0\nv -2 1 0\n\
                          v 0.1 -1 0\nv 2 -1 0\nv 2 1 0\nv 0.1 1 0\n\
                          vt 0.05 0.05\nvt 0.4 0.05\nvt 0.4 0.95\nvt 0.05 0.95\n\
                          vt 0.6 0.05\nvt 0.95 0.05\nvt 0.95 0.95\nvt 0.6 0.95\n\
                          vn 0 0 1\no Left\nusemtl Paint\nf 1/1/1 2/2/1 3/3/1 4/4/1\n\
                          o Right\nf 5/5/1 6/6/1 7/7/1 8/8/1\n";
        let mesh = menrva_engine::mesh::read_obj(OBJ, None).unwrap();
        assert_eq!(mesh.parts.len(), 1);
        assert_eq!(mesh.submeshes.len(), 2);
        let mut executed = false;
        for old_backend in [false, true] {
            let gpu = if old_backend { Gpu::headless_old() } else { Gpu::headless() };
            let Ok(gpu) = gpu else {
                if !old_backend {
                    return eprintln!("SKIPPED NATIVE PROJECTED TILE FRONTIER: no headless GPU");
                }
                eprintln!("SKIPPED NATIVE PROJECTED TILE FRONTIER: no fragment fallback GPU");
                continue;
            };
            let run = |former: bool| {
                let mut view = MeshView::with_samples(&gpu, &mesh, SIDE, wgpu::TextureFormat::Rgba8Unorm, 1);
                view.former_tile_rects = former;
                view.orbit = Orbit { target: [0.0; 3], rotation: UNTURNED, distance: 6.0, fov: 0.9 };
                let mut screen_doc = Document::new(SCREEN, SCREEN);
                let mut screen = Canvas::new(&gpu, &screen_doc).unwrap();
                let style = StrokeStyle { hardness: 0.2, ..StrokeStyle::new(StrokeTool::Paint, [0.8, 0.2, 0.1], 0.9) };
                screen.begin_stroke(screen_doc.current(), style);
                let mut doc = Document::new(SIDE, SIDE);
                doc.background_visible = false;
                let mut paint = Canvas::new(&gpu, &doc).unwrap();
                let id = doc.current();
                paint.begin_drawn_stroke(id, style);
                let mut bounds = IRect::EMPTY;
                let mut phases = Vec::new();
                for (phase, points) in [
                    vec![Vec2::new(32.0, 45.0), Vec2::new(64.0, 51.0)],
                    vec![Vec2::new(38.0, 51.0)],
                    vec![Vec2::new(28.0, 56.0)],
                ]
                .into_iter()
                .enumerate()
                {
                    let stamps: Vec<_> = points.iter().map(|&p| Stamp::round(p, 6.0, 0.8)).collect();
                    screen.add_stamps(&stamps);
                    screen.render(&gpu, &mut screen_doc, None);
                    let fresh = points.iter().fold(IRect::EMPTY, |a, &p| a.union(IRect::around(p, 8.0)));
                    bounds = bounds.union(fresh);
                    if phase == 2 {
                        // A different landing repaints afresh; the right UV island
                        // formerly painted must now remain untouched by this stroke.
                        view.orbit.rotation = Orbit::rotation_of(0.12, 0.06);
                        view.set_painted(1, false);
                    }
                    let carry = StrokeCarry {
                        part: 0,
                        stroke: screen.stroke_view(),
                        was: None,
                        size: (SCREEN, SCREEN),
                        bounds,
                        fresh: (phase != 0).then_some(fresh),
                    };
                    let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("native tile frontier carry"),
                    });
                    let parts = view.carry_stroke(&gpu, &mut encoder, &carry, paint.stroke_target());
                    gpu.queue.submit([encoder.finish()]);
                    assert!(!parts.is_empty(), "actual changed projected regions");
                    paint.stroke_drawn_in(&parts);
                    paint.render(&gpu, &mut doc, None);
                    let all = view.carried_parts();
                    let first = if phase == 0 {
                        let reach = all.iter().copied().fold(IRect::EMPTY, IRect::union);
                        let first = view.footprint(&gpu, paint.stroke_view(), reach).unwrap();
                        assert!(
                            first.iter().any(|r| r.x0 > SIDE as i32 / 2),
                            "initial right island must really receive paint"
                        );
                        Some(first)
                    } else {
                        None
                    };
                    phases.push((parts, all, view.texels_drawn(), first));
                }
                let reach = view.carried_parts().into_iter().fold(IRect::EMPTY, IRect::union);
                let footprint = view.footprint(&gpu, paint.stroke_view(), reach).unwrap();
                assert!(!footprint.is_empty());
                paint.end_stroke_within(footprint.clone());
                paint.render(&gpu, &mut doc, None);
                let laid = paint.read_layer(&gpu, id).unwrap();
                assert!(laid.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
                assert!(laid.as_chunks::<4>().0.iter().any(|p| p[3] == 0));
                for (k, p) in laid.as_chunks::<4>().0.iter().enumerate() {
                    if p[3] != 0 {
                        let (x, y) = ((k as u32 % SIDE) as i32, (k as u32 / SIDE) as i32);
                        assert!(x < SIDE as i32 * 3 / 5, "unpainted right island may not retain the earlier carry");
                        assert!(footprint.iter().any(|r| r.x0 <= x && x < r.x1 && r.y0 <= y && y < r.y1));
                    }
                }
                assert!(paint.undo_step().is_some());
                paint.undo();
                paint.render(&gpu, &mut doc, None);
                assert!(paint.read_layer(&gpu, id).unwrap().iter().all(|&v| v == 0));
                assert!(paint.redo_step().is_some());
                paint.redo();
                paint.render(&gpu, &mut doc, None);
                assert_eq!(paint.read_layer(&gpu, id).unwrap(), laid);
                view.set_albedo_view(&gpu, 0, paint.composite_view());
                view.show_environment(&gpu, false);
                let picture = view.picture(&gpu, SCREEN, SCREEN, [0.0; 4]).unwrap();
                assert!(picture.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
                (phases, footprint, laid, picture)
            };
            assert_eq!(run(true), run(false), "actual former vectors and retained frontiers, same GPU backend");
            assert_eq!(gpu.errors(), 0);
            executed = true;
            eprintln!(
                "NATIVE PROJECTED TILE FRONTIER EXECUTED: compute={}, exact carry regions, footprint, committed bytes, undo/redo, viewport",
                gpu.computes()
            );
        }
        assert!(executed);
    }

    #[test]
    fn draw_camera_preserves_former_view_clip_and_raw_backdrop_projection_bits() {
        let bits = |m: [[f32; 4]; 4]| m.map(|col| col.map(f32::to_bits));
        let mut state = 0x45b7_8f21u32;
        let mut next = || {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 8) as f32 / 16777216.0
        };
        // Independent former public VP spelling and actual old draw camera,
        // including positive viewport ratios below the clip aspect clamp.
        for i in 0..2048 {
            let orbit = Orbit {
                target: [next() * 100.0 - 50.0, next() * 20.0 - 10.0, next() * 5.0],
                rotation: normalized_quaternion(quaternion_mul(
                    Orbit::rotation_of(next() * 6.0 - 3.0, next() * 3.0 - 1.5),
                    axis_angle([0.0, 0.0, 1.0], next() * 6.0 - 3.0),
                )),
                distance: 0.01 + next() * 100.0,
                fov: 0.12 + next() * 2.65,
            };
            let random = (1 + (next() * 8191.0) as u32, 1 + (next() * 8191.0) as u32);
            for (w, h) in [(1, u32::MAX), (1, 4096), (1, 1000), (1, 999), (801, 1207), (1280, 720), (1, 1), random] {
                let aspect = w as f32 / h as f32;
                let camera = DrawCamera::new(orbit, aspect);
                let former = DrawCamera::former(orbit, aspect);
                let clamped = aspect.max(1e-3);
                let near = (orbit.distance * 0.01).max(1e-4);
                let far = orbit.distance * 10.0 + 1.0;
                let old_vp = mul(
                    perspective(orbit.fov_y(clamped), clamped, near, far),
                    look_at(orbit.eye(), orbit.target, orbit.up()),
                );
                assert_eq!(bits(camera.view), bits(former.view), "view {i}/{w}/{h}");
                assert_eq!(bits(camera.view_proj), bits(old_vp), "clip {i}/{w}/{h}");
                assert_eq!(bits(former.view_proj), bits(old_vp));
                assert_eq!(
                    camera.backdrop_projection.map(f32::to_bits),
                    former.backdrop_projection.map(f32::to_bits),
                    "backdrop {i}/{w}/{h}"
                );
            }
        }
        let orbit = Orbit { target: [0.0; 3], rotation: UNTURNED, distance: 6.0, fov: 0.9 };
        let aspect = 1.0 / 4096.0;
        let narrow = DrawCamera::new(orbit, aspect);
        let clip = orbit.projection(aspect);
        assert_ne!(narrow.backdrop_projection[0].to_bits(), clip[0][0].to_bits(), "raw aspect is not the clip clamp");
        assert_eq!(narrow.backdrop_projection[1].to_bits(), clip[1][1].to_bits());
    }

    #[test]
    fn one_draw_camera_matches_former_actual_model_selection_studio_and_preview_pixels() {
        use menrva_engine::document::Document;
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE DRAW CAMERA GPU");
        };
        let mesh = menrva_engine::mesh::read_obj(
            "v -1.5 -1 0\nv 1.3 -0.7 0\nv 1.1 1.3 0\nv -1.2 0.9 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3 4/4\n",
            None,
        )
        .unwrap();
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut view = MeshView::with_samples(&gpu, &mesh, 16, format, 1);
        assert!(view.set_albedo(&gpu, 0, &[133u8, 74, 195, 255].repeat(16 * 16)));
        view.light_turn = Orbit::rotation_of(-0.23, 0.17);
        view.orbit = view.upright_orbit(0.13, 0.08, 6.0);
        let mut canvas = crate::Canvas::new(&gpu, &Document::new(16, 16)).unwrap();
        canvas.set_selection(&gpu, Some(&[255u8; 16 * 16]));
        let mask = canvas.selection_view().unwrap().clone();
        let clear = [0.13, 0.19, 0.27, 0.0];
        let draw = |view: &mut MeshView, route: usize, w: u32, h: u32| match route {
            0 => view.picture(&gpu, w, h, clear).unwrap(),
            1 => {
                let orbit = view.upright_orbit(-0.42, 0.24, 7.0);
                view.picture_from(&gpu, orbit, w, h, clear, false).unwrap()
            }
            _ => {
                let target = gpu.texture(&wgpu::TextureDescriptor {
                    label: Some("one draw camera comparison"),
                    size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                let target_view = target.create_view(&Default::default());
                let mut encoder =
                    gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("camera studio") });
                let studio = Orbit { rotation: Orbit::rotation_of(0.37, 0.43), ..view.studio_orbit() };
                view.render_studio(&gpu, &mut encoder, &target_view, w, h, clear, studio);
                gpu.queue.submit([encoder.finish()]);
                read_texture(&gpu, &target, w, h).unwrap()
            }
        };
        let mut plain = None;
        for selected in [false, true] {
            view.selection = selected.then(|| ShownSelection {
                mask: mask.clone(),
                part: 0,
                look: SelectionLook::Fill([0.95, 0.1, 0.65]),
            });
            for backdrop in [false, true] {
                view.show_environment(&gpu, backdrop);
                let owner = (view.orbit, view.light_turn, view.hidden.clone(), view.backdrop.clone());
                for (w, h) in [(81, 65), (65, 97), (1, 1024)] {
                    for route in 0..3 {
                        view.former_repeated_camera_matrices = true;
                        let former = draw(&mut view, route, w, h);
                        assert_eq!(view.camera_matrix_work, if selected || route == 2 { (3, 3, 2) } else { (2, 2, 1) });
                        view.former_repeated_camera_matrices = false;
                        let current = draw(&mut view, route, w, h);
                        assert_eq!(view.camera_matrix_work, (1, 1, 1));
                        assert_eq!(
                            former, current,
                            "actual RGBA route {route}, selected {selected}, backdrop {backdrop}, {w}x{h}"
                        );
                        assert_eq!((view.orbit, view.light_turn, view.hidden.clone(), view.backdrop.clone()), owner);
                        if !backdrop && w == 81 && h == 65 && route == 0 {
                            assert!(current.as_chunks::<4>().0.iter().any(|p| p[3] == 255), "actual geometry rendered");
                            if selected {
                                assert_ne!(&current, plain.as_ref().unwrap(), "actual selection contributes");
                            } else {
                                plain = Some(current);
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn a_trackball_turns_the_camera_freely() {
        let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4);
        let at = |rotation| Orbit { target: [0.0; 3], rotation, distance: 2.0, fov: 0.9 };
        // the angles' rotation puts the eye where yaw and pitch did
        let (yaw, pitch) = (0.6f32, 0.4f32);
        let want = [2.0 * pitch.cos() * yaw.sin(), 2.0 * pitch.sin(), 2.0 * pitch.cos() * yaw.cos()];
        assert!(close(at(Orbit::rotation_of(yaw, pitch)).eye(), want));
        // dragging right takes the camera left (the model follows the finger); down, up
        let mut o = at(UNTURNED);
        o.turn(10.0, 0.0, 0.3);
        assert!(o.eye()[0] < -0.5 && close(o.up(), [0.0, 1.0, 0.0]));
        let mut o = at(UNTURNED);
        o.turn(0.0, 10.0, 0.3);
        assert!(o.eye()[1] > 0.5);
        // over the top and down the far side: no stop at the pole
        let mut o = at(UNTURNED);
        for _ in 0..10 {
            o.turn(0.0, 10.0, 0.3);
        }
        assert!(o.eye()[2] < -1.9 && o.up()[1] < -0.9, "{:?} {:?}", o.eye(), o.up());
        // nothing for no drag
        let mut o = at(UNTURNED);
        o.turn(0.0, 0.0, 1.0);
        assert_eq!(o.rotation, UNTURNED);
    }

    /// A pixel takes four samples where the GPU draws and averages that many in the target's format
    /// and keeps a depth for each; one where any of it is missing, and on a weak GPU that would
    /// write them all out.
    #[test]
    fn a_gpu_without_the_samples_draws_one_a_pixel() {
        use wgpu::TextureFormatFeatureFlags as Flags;
        let (four, averaged) = (Flags::MULTISAMPLE_X4, Flags::MULTISAMPLE_RESOLVE);
        assert_eq!(samples_of(four | averaged, four, false, false), 4);
        assert_eq!(samples_of(four, four, false, false), 1);
        assert_eq!(samples_of(averaged, four, false, false), 1);
        assert_eq!(samples_of(four | averaged, averaged, false, false), 1);
        assert_eq!(samples_of(Flags::empty(), Flags::empty(), false, true), 1);
        assert_eq!(samples_of(four | averaged, four, true, false), 1);
        assert_eq!(samples_of(four | averaged, four, true, true), 4);
    }

    /// A triangle cut to the inside of its edges keeps only what lies inside, where it lies in the
    /// texture going with it.
    #[test]
    fn a_triangle_is_cut_to_what_lies_inside() {
        // x from 0 to 4, inside where x is 1 to 2
        let at = |x: f32, y: f32| Corner { inside: [x - 1.0, 2.0 - x, 1.0, 1.0, 1.0], uv: [x / 4.0, y] };
        let left = cut_to(vec![at(0.0, 0.0), at(4.0, 0.0), at(0.0, 1.0)]);
        let us: Vec<f32> = left.iter().map(|k| k.uv[0]).collect();
        assert!(left.len() == 4 && us.iter().all(|u| (0.2499..0.5001).contains(u)), "{us:?}");
        assert!(us.iter().any(|u| *u < 0.2501) && us.iter().any(|u| *u > 0.4999), "{us:?}");
        assert!(cut_to(vec![at(3.0, 0.0), at(4.0, 0.0), at(3.0, 1.0)]).is_empty());
    }

    #[test]
    fn runs_are_left_out_of_a_run() {
        let ends = |r: Vec<std::ops::Range<u32>>| r.into_iter().map(|r| (r.start, r.end)).collect::<Vec<_>>();
        let (whole, apart) = (0..10, 20..30);
        assert_eq!(ends(without(0..10, &[])), [(0, 10)]);
        assert_eq!(ends(without(0..10, std::slice::from_ref(&whole))), []);
        assert_eq!(ends(without(0..10, &[6..8, 2..4])), [(0, 2), (4, 6), (8, 10)]);
        assert_eq!(ends(without(0..10, std::slice::from_ref(&apart))), [(0, 10)]);
    }

    #[test]
    fn projected_draw_region_borrows_or_uses_the_exact_inline_union_at_former_cutoff() {
        let parts: Vec<_> = (0..16).map(|k| IRect::new(k * 3 - 1, k % 4 * 6, k * 3 + 3, k % 4 * 6 + 7)).collect();
        let old = |parts: &[IRect], runs: &[std::ops::Range<u32>]| {
            let triangles: usize = runs.iter().map(|r| r.len() / 3).sum();
            if parts.len() > 1 && triangles.saturating_mul(parts.len()) > 400_000 {
                vec![parts.iter().fold(IRect::EMPTY, |all, part| all.union(*part))]
            } else {
                parts.to_vec()
            }
        };
        let separate = DrawnParts::choose(&parts, &[std::ops::Range { start: 0, end: 75_000 }], false);
        assert!(matches!(separate, DrawnParts::Borrowed(_)));
        assert_eq!(separate.as_ptr(), parts.as_ptr());
        assert_eq!(&*separate, parts.as_slice());
        let collapsed = DrawnParts::choose(&parts, &[std::ops::Range { start: 0, end: 75_003 }], false);
        assert!(matches!(collapsed, DrawnParts::Union(_)));
        assert_eq!(collapsed.len(), 1);
        assert_eq!(&*collapsed, old(&parts, &[std::ops::Range { start: 0, end: 75_003 }]).as_slice());
        let full = IRect::from_size(40, 21);
        for n in 0..=parts.len() {
            for runs in [
                vec![],
                vec![std::ops::Range { start: 0, end: 75_000 }],
                vec![std::ops::Range { start: 0, end: 75_003 }],
                vec![2..500, 600..200_000],
            ] {
                let selected = DrawnParts::choose(&parts[..n], &runs, false);
                let expected = old(&parts[..n], &runs);
                assert_eq!(&*selected, expected.as_slice());
                // Independent former expansion, including clipping and
                // overlapping margins. All clears then all identical
                // repeated indexed draws, not a reordered interleave.
                let former_rounds = expected
                    .iter()
                    .map(|r| IRect::new(r.x0 - 2, r.y0 - 2, r.x1 + 2, r.y1 + 2).intersect(full))
                    .collect::<Vec<_>>();
                let clears: Vec<_> = selected.iter().map(|r| expanded_draw_part(r, full)).collect();
                let draws: Vec<_> = selected.iter().map(|r| expanded_draw_part(r, full)).collect();
                assert_eq!(clears, former_rounds);
                assert_eq!(draws, former_rounds);
                assert_eq!(
                    selected.iter().map(|r| r.area()).sum::<u64>(),
                    expected.iter().map(|r| r.area()).sum::<u64>()
                );
            }
        }
        assert!(matches!(
            DrawnParts::choose(&[], &[std::ops::Range { start: 0, end: 75_003 }], false),
            DrawnParts::Borrowed(_)
        ));
        assert!(matches!(
            DrawnParts::choose(&parts[..1], &[std::ops::Range { start: 0, end: 1_200_003 }], false),
            DrawnParts::Borrowed(_)
        ));
    }

    #[test]
    fn hidden_range_sweep_preserves_every_visible_boundary_and_exact_fallback() {
        let make = |mask: u16, breaks: u16| {
            let mut ranges = Vec::<std::ops::Range<u32>>::new();
            for x in 0..8u32 {
                if mask & (1 << x) == 0 {
                    continue;
                }
                if let Some(last) = ranges.last_mut()
                    && last.end == x
                    && breaks & (1 << x) == 0
                {
                    last.end = x + 1;
                } else {
                    ranges.push(x..x + 1);
                }
            }
            ranges
        };
        let former = |shown: &[std::ops::Range<u32>], painted: &[std::ops::Range<u32>]| {
            shown.iter().cloned().flat_map(|r| without(r, painted)).collect::<Vec<_>>()
        };
        let mut cases = 0;
        for visible in 0..=255u16 {
            let mut editable = visible;
            loop {
                for broken in [0, 0b0101_0101, 0xff] {
                    let shown = make(visible, broken);
                    let painted = make(editable, broken | 0b0010_1000);
                    assert_eq!(subtract_contained_runs(&shown, &painted), Some(former(&shown, &painted)));
                    cases += 1;
                }
                if editable == 0 {
                    break;
                }
                editable = (editable - 1) & visible;
            }
        }
        assert_eq!(cases, 19_683);
        let exceptional = [
            (vec![6..12, 0..6], vec![std::ops::Range { start: 0, end: 3 }]),
            (vec![std::ops::Range { start: 0, end: 12 }], vec![6..9, 0..3]),
            (vec![0..9, 6..12], vec![std::ops::Range { start: 0, end: 3 }]),
            (vec![std::ops::Range { start: 0, end: 12 }], vec![0..9, 6..12]),
            (vec![0..6, 6..12], vec![std::ops::Range { start: 3, end: 9 }]),
            (vec![0..3, 6..9], vec![std::ops::Range { start: 3, end: 6 }]),
            (vec![0..0, 3..9], vec![std::ops::Range { start: 3, end: 6 }]),
            (vec![std::ops::Range { start: 0, end: 12 }], vec![std::ops::Range { start: 6, end: 6 }]),
            (vec![std::ops::Range { start: 0, end: 12 }], vec![std::ops::Range { start: 9, end: 3 }]),
            (vec![std::ops::Range { start: 0, end: 3 }], vec![std::ops::Range { start: 6, end: 9 }]),
            (vec![], vec![std::ops::Range { start: 6, end: 9 }]),
        ];
        for (shown, painted) in exceptional {
            assert!(subtract_contained_runs(&shown, &painted).is_none());
            assert_eq!(hiding_ranges(&shown, &painted), former(&shown, &painted));
        }
        let high = u32::MAX;
        assert_eq!(
            subtract_contained_runs(
                &[std::ops::Range { start: high - 12, end: high }],
                &[std::ops::Range { start: high - 9, end: high - 3 }]
            ),
            Some(vec![high - 12..high - 9, high - 3..high])
        );
        // 8,388,608 overlap predicates in the former actual nested
        // scan. After admission, the monotonic sweep can visit at most
        // 4,096 visible boundaries and 2,048 consumed editable runs.
        let shown = (0..4096).map(|k| k * 4..k * 4 + 3).collect::<Vec<_>>();
        let painted = (0..2048).map(|k| k * 8 + 1..k * 8 + 2).collect::<Vec<_>>();
        assert_eq!(shown.len() * painted.len(), 8_388_608);
        assert_eq!(shown.len() + painted.len(), 6144);
        assert_eq!(subtract_contained_runs(&shown, &painted).unwrap(), former(&shown, &painted));
    }

    #[test]
    fn a_line_of_sight_lands_where_a_point_projects() {
        let orbit = Orbit {
            target: [0.5, -0.25, 1.0],
            rotation: Orbit::rotation_of(0.7, 0.3),
            distance: 6.0,
            fov: FIELD_OF_VIEW,
        };
        for (w, h) in [(1200u32, 800u32), (800, 1200)] {
            let m = orbit.view_proj(w as f32 / h as f32);
            let point = [1.0, 0.5, 0.25];
            let c = transform(m, point);
            let (x, y) = ((c[0] / c[3] * 0.5 + 0.5) * w as f32, (0.5 - c[1] / c[3] * 0.5) * h as f32);
            let (eye, along) = orbit.sight(x, y, w, h);
            let to = normalize(sub(point, eye));
            assert!(dot(to, along) > 0.99999, "{to:?} {along:?}");
        }
    }

    #[test]
    fn the_target_projects_to_the_middle() {
        let orbit = Orbit { target: [1.0, 2.0, 3.0], rotation: Orbit::rotation_of(0.7, 0.3), distance: 5.0, fov: 0.8 };
        let m = orbit.view_proj(1.5);
        let t = orbit.target;
        let clip: Vec<f32> = (0..4).map(|r| m[0][r] * t[0] + m[1][r] * t[1] + m[2][r] * t[2] + m[3][r]).collect();
        let (x, y, z, w) = (clip[0] / clip[3], clip[1] / clip[3], clip[2] / clip[3], clip[3]);
        assert!(x.abs() < 1e-4 && y.abs() < 1e-4, "{x} {y}");
        assert!(w > 0.0 && (0.0..1.0).contains(&z), "{z} {w}");
    }
}
