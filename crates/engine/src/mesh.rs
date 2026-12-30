//! 3D models: the meshes 3D painting paints on. Read from their files (OBJ, with its MTL), checked
//! as 3D painting needs them (faces with texture coordinates, not too big), and described the way
//! the renderer draws them: corners with a position, a normal and a texture coordinate, triangles,
//! and the parts each material covers (a texture set each).

use std::collections::{HashMap, HashSet};
pub mod normal_diagnostic;
pub mod uv_diagnostic;

/// The most triangles a model may have.
pub const MAX_TRIANGLES: usize = 2_000_000;

/// A model's corner as drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// Texture coordinates, v up (as the files keep them).
    pub uv: [f32; 2],
}

/// The triangles one material covers: a run of [`Mesh::triangles`].
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// The material's name (empty for faces before any material).
    pub material: String,
    pub first: usize,
    pub count: usize,
}

/// One of the model's meshes (an object or group in an OBJ, a mesh in USD) within a part: its
/// name and its run of [`Mesh::triangles`], inside the part's. A part painted on is shared by
/// every submesh in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Submesh {
    pub name: String,
    pub part: usize,
    pub first: usize,
    pub count: usize,
}

/// What a material file says of one material: its colours and the images it maps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Material {
    pub name: String,
    /// The diffuse colour (Kd).
    pub color: Option<[f32; 3]>,
    /// An OBJ diffuse image's explicit plain RGB Kd, without map options and within 0..1.
    /// Kept separately from the legacy material colour, which also accepts other spellings.
    pub obj_diffuse_tint: Option<[f32; 3]>,
    /// The images for each channel, by the names the file gives them.
    pub color_map: Option<String>,
    pub roughness_map: Option<String>,
    pub metallic_map: Option<String>,
    pub normal_map: Option<String>,
    pub occlusion_map: Option<String>,
    pub roughness: Option<f32>,
    pub metallic: Option<f32>,
    /// Which of a packed image's components the roughness and metalness are (0 red to 3 alpha;
    /// none, its grey).
    pub roughness_component: Option<usize>,
    pub metallic_component: Option<usize>,
    /// Which of its image's components the occlusion is (none, its grey).
    pub occlusion_component: Option<usize>,
}

/// A part's images in an export, each a file name and its bytes: its colour, roughness and
/// metalness, and its normal map and ambient occlusion if it has them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartImages {
    pub maps: [(String, Vec<u8>); 3],
    pub normal: Option<(String, Vec<u8>)>,
    pub occlusion: Option<(String, Vec<u8>)>,
}

impl PartImages {
    /// Every image it has, colour first.
    pub fn files(&self) -> impl Iterator<Item = &(String, Vec<u8>)> {
        self.maps.iter().chain(&self.normal).chain(&self.occlusion)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub triangles: Vec<[u32; 3]>,
    pub parts: Vec<Part>,
    /// The meshes in each part, in order: each part's triangles are its submeshes' runs, one after
    /// another.
    pub submeshes: Vec<Submesh>,
    pub materials: Vec<Material>,
    /// The material file the model names, if any.
    pub material_file: Option<String>,
}

/// Where a line of sight first meets a model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceHit {
    /// The part (texture set) it lands on.
    pub part: usize,
    /// The submesh it lands on, if the part has them.
    pub submesh: Option<usize>,
    /// Texture coordinates there, v up (as the files keep them; not brought into 0..1).
    pub uv: [f32; 2],
    /// How far along the line, in lengths of the direction given. Selection
    /// compares exceptional large distances before converting to this f32;
    /// an unrepresentable distance may therefore be infinite here.
    pub distance: f32,
}

/// Why a file can't be painted on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MeshError {
    /// Nothing to draw.
    NoFaces,
    /// Points with no faces joining them.
    PointCloud,
    /// Faces without texture coordinates: there is nothing to paint into.
    NoTextureCoordinates,
    /// More triangles than [`MAX_TRIANGLES`].
    TooLarge,
    /// A line the reader can't make sense of (1-based).
    Malformed(usize),
    /// Not a model file this reader knows, or a damaged one.
    Unreadable,
}

/// A part's roughness and metalness where its material gives none.
pub const PLAIN_ROUGHNESS: f32 = 1.0;
pub const PLAIN_METALLIC: f32 = 0.0;

impl Mesh {
    /// Part `part`'s own surface, under whatever is painted on it: its material's colour (else
    /// white), roughness and metalness (else plain), each 0 to 1.
    pub fn surface(&self, part: usize) -> ([f32; 3], f32, f32) {
        let m = self.parts.get(part).and_then(|p| self.materials.iter().find(|m| m.name == p.material));
        let color = m.and_then(|m| m.color).map_or([1.0; 3], |c| c.map(|x| x.clamp(0.0, 1.0)));
        let roughness = m.and_then(|m| m.roughness).unwrap_or(PLAIN_ROUGHNESS).clamp(0.0, 1.0);
        let metallic = m.and_then(|m| m.metallic).unwrap_or(PLAIN_METALLIC).clamp(0.0, 1.0);
        (color, roughness, metallic)
    }

    /// Where the line from `from` along `along` first meets the model, either side of its
    /// triangles, leaving out the submeshes `hidden` says are. Goes through every triangle: for a
    /// touch, not for every pixel.
    pub fn first_surface(&self, from: [f32; 3], along: [f32; 3], hidden: impl Fn(usize) -> bool) -> Option<SurfaceHit> {
        // Ordinary intersections retain their exact f32 distance, widened for
        // ordering against any intersection whose arithmetic needed f64.
        let mut best: Option<(usize, f64, [f32; 2])> = None;
        for (first, count) in self.shown_runs(&hidden) {
            for (k, t) in self.triangles.get(first..first + count).unwrap_or(&[]).iter().enumerate() {
                let corners = t.map(|i| self.vertices.get(i as usize).map(|v| v.position));
                let [Some(a), Some(b), Some(c)] = corners else { continue };
                let Some((d, u, v)) = line_meets_triangle(from, along, a, b, c) else { continue };
                if best.is_none_or(|(_, nearest, _)| d < nearest) {
                    best = Some((first + k, d, [u, v]));
                }
            }
        }
        let (triangle, distance, [u, v]) = best?;
        let uvs = self.triangles.get(triangle)?.map(|i| self.vertices.get(i as usize).map_or([0.0; 2], |p| p.uv));
        let [a, b, c] = uvs;
        let w = 1.0 - u - v;
        let uv = [w * a[0] + u * b[0] + v * c[0], w * a[1] + u * b[1] + v * c[1]];
        let part = self.parts.iter().position(|p| (p.first..p.first + p.count).contains(&triangle))?;
        let submesh = self.submeshes.iter().position(|m| (m.first..m.first + m.count).contains(&triangle));
        Some(SurfaceHit { part, submesh, uv, distance: distance as f32 })
    }

    /// The runs of [`Mesh::triangles`] not hidden: each submesh's, or the parts' if there are none.
    fn shown_runs(&self, hidden: &impl Fn(usize) -> bool) -> Vec<(usize, usize)> {
        if self.submeshes.is_empty() {
            return self.parts.iter().map(|p| (p.first, p.count)).collect();
        }
        self.submeshes.iter().enumerate().filter(|(i, _)| !hidden(*i)).map(|(_, m)| (m.first, m.count)).collect()
    }

    /// The smallest box holding the model: its least and most corners.
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let mut it = self.vertices.iter().map(|v| v.position);
        let first = it.next()?;
        Some(it.fold((first, first), |(lo, hi), p| {
            ([lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])], [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])])
        }))
    }

    /// Where submeshes `meshes` lie in their texture: a byte a texel of a `side` square, rows
    /// running down from v = 1, grown `grow` texels past their edges, as a stroke is.
    pub fn submesh_coverage(&self, meshes: &[usize], side: usize, grow: usize) -> Vec<u8> {
        let mut cover = vec![0u8; side * side];
        for m in meshes.iter().filter_map(|&i| self.submeshes.get(i)) {
            for t in self.triangles.get(m.first..m.first + m.count).unwrap_or(&[]) {
                let uv = t.map(|i| self.vertices.get(i as usize).map_or([0.0, 0.0], |v| v.uv));
                raster_triangle(uv, side, |k| {
                    if let Some(c) = cover.get_mut(k) {
                        *c = 255;
                    }
                });
            }
        }
        // across, then down
        let mut wide = vec![0u8; side * side];
        for y in 0..side {
            for x in (0..side).filter(|x| cover.get(y * side + x) == Some(&255)) {
                for k in x.saturating_sub(grow)..(x + grow + 1).min(side) {
                    if let Some(c) = wide.get_mut(y * side + k) {
                        *c = 255;
                    }
                }
            }
        }
        let mut out = vec![0u8; side * side];
        for y in 0..side {
            for x in (0..side).filter(|x| wide.get(y * side + x) == Some(&255)) {
                for k in y.saturating_sub(grow)..(y + grow + 1).min(side) {
                    if let Some(c) = out.get_mut(k * side + x) {
                        *c = 255;
                    }
                }
            }
        }
        out
    }

    /// Whether any of its texture coordinates lie outside the texture: it repeats there, and paint
    /// on one repeat shows on the others.
    pub fn repeats_textures(&self) -> bool {
        const SLACK: f32 = 1e-3;
        self.vertices.iter().any(|v| v.uv.iter().any(|t| !(-SLACK..=1.0 + SLACK).contains(t)))
    }

    /// How much of part `index`'s texture its triangles cover more than once: the share of the
    /// covered texels, sampled on a `side` square grid. Painting there would show in two places.
    pub fn uv_overlap(&self, index: usize, side: usize) -> f32 {
        let Some(part) = self.parts.get(index) else { return 0.0 };
        let side = side.max(8);
        let mut cover = vec![0u8; side * side];
        let tris = self.triangles.get(part.first..part.first + part.count).unwrap_or(&[]);
        for t in tris {
            let uv = t.map(|i| self.vertices.get(i as usize).map_or([0.0, 0.0], |v| v.uv));
            raster_triangle(uv, side, |k| {
                if let Some(c) = cover.get_mut(k) {
                    *c = c.saturating_add(1);
                }
            });
        }
        let covered = cover.iter().filter(|&&c| c > 0).count();
        let twice = cover.iter().filter(|&&c| c > 1).count();
        if covered == 0 { 0.0 } else { twice as f32 / covered as f32 }
    }
}

/// How far along the line from `from` along `along` the triangle `a`, `b`, `c` lies, and how far
/// towards `b` and `c` the point is: none if the line misses it or the triangle is behind `from`.
fn line_meets_triangle(
    from: [f32; 3],
    along: [f32; 3],
    a: [f32; 3],
    b: [f32; 3],
    c: [f32; 3],
) -> Option<(f64, f32, f32)> {
    let sub = |p: [f32; 3], q: [f32; 3]| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    let dot = |p: [f32; 3], q: [f32; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    let cross =
        |p: [f32; 3], q: [f32; 3]| [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]];
    let (ab, ac) = (sub(b, a), sub(c, a));
    let across = cross(along, ac);
    let det = dot(ab, across);
    if det.abs() < 1e-12 {
        return None;
    }
    let to = sub(from, a);
    let u = dot(to, across) / det;
    let up = cross(to, ab);
    let v = dot(along, up) / det;
    let d = dot(ac, up) / det;
    if det.is_finite() && u.is_finite() && v.is_finite() && d.is_finite() {
        return (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && d > 0.0).then_some((f64::from(d), u, v));
    }
    // Even a finite, well inside triangle and finite actual distance can
    // have an overflowing f32 triple product for d. Retry from the original
    // inputs, not already-rounded/overflowed edges or an infinite distance.
    line_meets_triangle_wide(from, along, a, b, c)
}

/// Exceptional arithmetic only: products of up to three finite f32 input
/// coordinates/directions fit f64. Keep the original determinant threshold,
/// two-sided hit and positive-distance tests; do not loosen edge admission
/// or re-evaluate ordinary finite f32 results.
fn line_meets_triangle_wide(
    from: [f32; 3],
    along: [f32; 3],
    a: [f32; 3],
    b: [f32; 3],
    c: [f32; 3],
) -> Option<(f64, f32, f32)> {
    let inputs = [from, along, a, b, c];
    if !inputs.iter().flatten().all(|v| v.is_finite()) {
        return None;
    }
    let [from, along, a, b, c] = inputs.map(|p| p.map(f64::from));
    let sub = |p: [f64; 3], q: [f64; 3]| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    let dot = |p: [f64; 3], q: [f64; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    let cross =
        |p: [f64; 3], q: [f64; 3]| [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]];
    let (ab, ac) = (sub(b, a), sub(c, a));
    let across = cross(along, ac);
    let det = dot(ab, across);
    if det.abs() < f64::from(1e-12f32) {
        return None;
    }
    let to = sub(from, a);
    let u = dot(to, across) / det;
    let up = cross(to, ab);
    let v = dot(along, up) / det;
    let d = dot(ac, up) / det;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && d > 0.0).then_some((d, u as f32, v as f32))
}

/// Calls `hit` with the index of each texel (row-major, `side` square, v up: row 0 at v = 1)
/// whose centre a texture-space triangle covers.
fn raster_triangle(uv: [[f32; 2]; 3], side: usize, mut hit: impl FnMut(usize)) {
    let n = side as f32;
    let p = uv.map(|[u, v]| [u * n, (1.0 - v) * n]);
    let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
    if area.abs() < 1e-9 {
        return;
    }
    let (x0, x1) = (p.iter().map(|q| q[0]).fold(f32::MAX, f32::min), p.iter().map(|q| q[0]).fold(f32::MIN, f32::max));
    let (y0, y1) = (p.iter().map(|q| q[1]).fold(f32::MAX, f32::min), p.iter().map(|q| q[1]).fold(f32::MIN, f32::max));
    let clampi = |v: f32| (v.max(0.0) as usize).min(side);
    for y in clampi(y0.floor())..clampi(y1.ceil()) {
        for x in clampi(x0.floor())..clampi(x1.ceil()) {
            let c = [x as f32 + 0.5, y as f32 + 0.5];
            let edge = |a: [f32; 2], b: [f32; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
            let (w0, w1, w2) = (edge(p[1], p[2]), edge(p[2], p[0]), edge(p[0], p[1]));
            // inside, either winding; edges shared by neighbours count for one side only
            let inside = if area > 0.0 { w0 > 0.0 && w1 > 0.0 && w2 > 0.0 } else { w0 < 0.0 && w1 < 0.0 && w2 < 0.0 };
            if inside {
                hit(y * side + x);
            }
        }
    }
}

/// Reads an OBJ model (and the materials of `mtl`, its material file, if given). Polygons are
/// fanned into triangles; corners sharing a position, texture coordinate and normal are kept
/// once; normals the file lacks are made smooth from the faces around each position.
pub fn read_obj(obj: &str, mtl: Option<&str>) -> Result<Mesh, MeshError> {
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    // corners: (position, uv, normal) indices, 0-based; usize::MAX for none
    let mut corners: Vec<[usize; 3]> = Vec::new();
    let mut faces: Vec<[usize; 3]> = Vec::new(); // into `corners`
    let mut parts: Vec<Part> = Vec::new();
    // each run's object (or group), and the one faces go in now
    let mut objects: Vec<String> = Vec::new();
    let mut object = String::new();
    let mut material = String::new();
    let mut material_file = None;
    let mut any_face_without_uv = false;
    let mut known: HashMap<[usize; 3], usize> = HashMap::new();

    for (n, line) in obj.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        let mut words = line.split_whitespace();
        let Some(key) = words.next() else { continue };
        let bad = || MeshError::Malformed(n + 1);
        let floats = |words: std::str::SplitWhitespace<'_>| -> Result<Vec<f32>, MeshError> {
            words.map(|w| w.parse::<f32>().map_err(|_| bad())).collect()
        };
        match key {
            "v" => {
                let f = floats(words)?;
                let (Some(&x), Some(&y), Some(&z)) = (f.first(), f.get(1), f.get(2)) else { return Err(bad()) };
                positions.push([x, y, z]);
            }
            "vt" => {
                let f = floats(words)?;
                let Some(&u) = f.first() else { return Err(bad()) };
                uvs.push([u, f.get(1).copied().unwrap_or(0.0)]);
            }
            "vn" => {
                let f = floats(words)?;
                let (Some(&x), Some(&y), Some(&z)) = (f.first(), f.get(1), f.get(2)) else { return Err(bad()) };
                normals.push([x, y, z]);
            }
            "f" => {
                let mut poly = Vec::new();
                for w in words {
                    let mut fields = w.split('/');
                    let index = |field: Option<&str>, count: usize| -> Result<usize, MeshError> {
                        match field {
                            None | Some("") => Ok(usize::MAX),
                            Some(s) => {
                                let i: i64 = s.parse().map_err(|_| bad())?;
                                // 1-based, or counting back from the latest
                                let at = if i > 0 { i - 1 } else { count as i64 + i };
                                if at < 0 || at as usize >= count { Err(bad()) } else { Ok(at as usize) }
                            }
                        }
                    };
                    let p = index(fields.next(), positions.len())?;
                    if p == usize::MAX {
                        return Err(bad());
                    }
                    let t = index(fields.next(), uvs.len())?;
                    let nrm = index(fields.next(), normals.len())?;
                    if t == usize::MAX {
                        any_face_without_uv = true;
                    }
                    let key = [p, t, nrm];
                    let c = *known.entry(key).or_insert_with(|| {
                        corners.push(key);
                        corners.len() - 1
                    });
                    poly.push(c);
                }
                if poly.len() < 3 {
                    continue;
                }
                if parts.is_empty() {
                    parts.push(Part { material: material.clone(), first: faces.len(), count: 0 });
                    objects.push(object.clone());
                }
                for k in 1..poly.len() - 1 {
                    if let (Some(&a), Some(&b), Some(&c)) = (poly.first(), poly.get(k), poly.get(k + 1)) {
                        faces.push([a, b, c]);
                    }
                }
                if faces.len() > MAX_TRIANGLES {
                    return Err(MeshError::TooLarge);
                }
            }
            "usemtl" => {
                material = words.collect::<Vec<_>>().join(" ");
                // a new run, or back into a material already used (kept apart: parts are runs)
                parts.push(Part { material: material.clone(), first: faces.len(), count: 0 });
                objects.push(object.clone());
            }
            "o" | "g" => {
                object = words.collect::<Vec<_>>().join(" ");
                parts.push(Part { material: material.clone(), first: faces.len(), count: 0 });
                objects.push(object.clone());
            }
            "mtllib" => material_file = Some(words.collect::<Vec<_>>().join(" ")),
            _ => {}
        }
    }
    if any_face_without_uv {
        return Err(MeshError::NoTextureCoordinates);
    }
    let materials = mtl.map(read_mtl).unwrap_or_default();
    let gathered = Gathered { positions, uvs, normals, corners, faces, parts, objects };
    gathered.into_mesh(materials, material_file)
}

/// A model's faces as a file gives them, before they are made a [`Mesh`]: positions, texture
/// coordinates and normals; corners, each an index into those three (`usize::MAX` for none);
/// triangles of corners; runs of triangles by material, and each run's object (its mesh's name).
pub(crate) struct Gathered {
    pub(crate) positions: Vec<[f32; 3]>,
    pub(crate) uvs: Vec<[f32; 2]>,
    pub(crate) normals: Vec<[f32; 3]>,
    pub(crate) corners: Vec<[usize; 3]>,
    pub(crate) faces: Vec<[usize; 3]>,
    pub(crate) parts: Vec<Part>,
    pub(crate) objects: Vec<String>,
}

impl Gathered {
    /// The model: triangles grouped by material in the order materials first appear, and within
    /// a material by object, normals the file lacks made smooth from the faces around each
    /// position.
    pub(crate) fn into_mesh(self, materials: Vec<Material>, material_file: Option<String>) -> Result<Mesh, MeshError> {
        let Gathered { positions, uvs, normals, corners, faces, parts, objects } = self;
        if faces.is_empty() {
            return Err(if positions.is_empty() { MeshError::NoFaces } else { MeshError::PointCloud });
        }
        if faces.len() > MAX_TRIANGLES {
            return Err(MeshError::TooLarge);
        }
        if uvs.is_empty() || corners.iter().any(|c| c[1] == usize::MAX) {
            return Err(MeshError::NoTextureCoordinates);
        }
        // the runs' sizes and objects, empty ones dropped
        let mut counted: Vec<Part> = Vec::new();
        let mut counted_objects: Vec<&str> = Vec::new();
        for (i, p) in parts.iter().enumerate() {
            let end = parts.get(i + 1).map_or(faces.len(), |q| q.first);
            if end > p.first {
                counted.push(Part { material: p.material.clone(), first: p.first, count: end - p.first });
                counted_objects.push(objects.get(i).map_or("", String::as_str));
            }
        }
        // faces grouped by material, in the order materials first appear
        let mut order: Vec<String> = Vec::new();
        for p in &counted {
            if !order.contains(&p.material) {
                order.push(p.material.clone());
            }
        }
        let mut triangles_by_corner: Vec<[usize; 3]> = Vec::with_capacity(faces.len());
        let mut grouped: Vec<Part> = Vec::new();
        let mut submeshes: Vec<Submesh> = Vec::new();
        for (index, m) in order.iter().enumerate() {
            let first = triangles_by_corner.len();
            // the material's objects in the order they first appear in it, each one's runs together
            let runs: Vec<(&Part, &str)> =
                counted.iter().zip(counted_objects.iter().copied()).filter(|(p, _)| &p.material == m).collect();
            let mut names: Vec<&str> = Vec::new();
            for (_, o) in &runs {
                if !names.contains(o) {
                    names.push(o);
                }
            }
            for name in names {
                let start = triangles_by_corner.len();
                for (p, _) in runs.iter().filter(|(_, o)| *o == name) {
                    triangles_by_corner.extend(faces.get(p.first..p.first + p.count).unwrap_or(&[]));
                }
                let name = if !name.is_empty() {
                    name.to_owned()
                } else if !m.is_empty() {
                    m.clone()
                } else {
                    format!("Mesh {}", submeshes.len() + 1)
                };
                submeshes.push(Submesh { name, part: index, first: start, count: triangles_by_corner.len() - start });
            }
            grouped.push(Part { material: m.clone(), first, count: triangles_by_corner.len() - first });
        }

        // smooth normals for corners without one: each position's faces, weighted by their area
        let needs_normals = corners.iter().any(|c| c[2] == usize::MAX);
        let mut smooth = vec![[0.0f32; 3]; if needs_normals { positions.len() } else { 0 }];
        if needs_normals {
            for f in &triangles_by_corner {
                let p = f.map(|c| corners.get(c).and_then(|k| positions.get(k[0])).copied().unwrap_or([0.0; 3]));
                let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                for c in f {
                    if let Some(s) = corners.get(*c).and_then(|k| smooth.get_mut(k[0])) {
                        *s = [s[0] + n[0], s[1] + n[1], s[2] + n[2]];
                    }
                }
            }
        }
        let vertices = corners
            .iter()
            .map(|&[p, t, nrm]| Vertex {
                position: positions.get(p).copied().unwrap_or([0.0; 3]),
                uv: uvs.get(t).copied().unwrap_or([0.0; 2]),
                normal: normalized(
                    normals.get(nrm).copied().or_else(|| smooth.get(p).copied()).unwrap_or([0.0, 1.0, 0.0]),
                ),
            })
            .collect();
        let triangles = triangles_by_corner.iter().map(|f| f.map(|c| c as u32)).collect();
        Ok(Mesh { vertices, triangles, parts: grouped, submeshes, materials, material_file })
    }
}

/// Distinct names for already sanitized export stems/identifiers, in exact part order.
/// Reserve authored stems first so a generated suffix cannot steal a later authored name.
/// The uppercase key also avoids ordinary case-only filename collisions. Preserve the
/// first authored spelling and the old index-based suffix when it actually is available.
pub fn distinct_part_names(bases: Vec<String>) -> Vec<String> {
    let key = |s: &str| s.to_uppercase();
    let authored: HashSet<String> = bases.iter().map(|s| key(s)).collect();
    let mut used = HashSet::with_capacity(bases.len());
    let mut next: HashMap<String, usize> = HashMap::new();
    bases
        .into_iter()
        .enumerate()
        .map(|(i, base)| {
            let folded = key(&base);
            if used.insert(folded.clone()) {
                return base;
            }
            // Subsequent collisions of this same stem never retry a blocked suffix.
            let suffix = next.entry(folded).or_insert(i + 1);
            *suffix = (*suffix).max(i + 1);
            loop {
                let name = format!("{base}_{suffix}");
                *suffix += 1;
                let folded = key(&name);
                if !authored.contains(&folded) && used.insert(folded) {
                    return name;
                }
            }
        })
        .collect()
}

/// A retained submesh name can be written as one object directive and read back unchanged.
/// The OBJ reader joins name words with single spaces and treats # as a comment. A line
/// continuation, control character or ambiguous spacing must not become an OBJ directive.
fn obj_object_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && !name.contains("  ")
        && !name.contains('#')
        && !name.ends_with('\\')
        && !name.chars().any(|c| c.is_control() || (c.is_whitespace() && c != ' '))
}

/// OBJ's named runs can express the canonical flat submeshes only when they partition each
/// part and have distinct names within it. The importer has already grouped object/group
/// names together and supplied names for unnamed meshes; it does not retain that provenance.
/// An unnamed mesh and an authored object can have the same displayed name, which cannot
/// be separated by repeating that name in OBJ. Retain the prior material-only geometry
/// export in such ambiguous/unrepresentable cases, rather than inventing names or dropping faces.
fn obj_submesh_runs(mesh: &Mesh) -> bool {
    if mesh.submeshes.is_empty() {
        return false;
    }
    let mut objects = mesh.submeshes.iter().peekable();
    let mut names = HashSet::new();
    for (i, part) in mesh.parts.iter().enumerate() {
        let Some(end) = part.first.checked_add(part.count).filter(|&end| end <= mesh.triangles.len()) else {
            return false;
        };
        let mut first = part.first;
        names.clear();
        while let Some(object) = objects.next_if(|m| m.part == i) {
            if object.first != first
                || object.count == 0
                || !obj_object_name(&object.name)
                || !names.insert(object.name.as_str())
            {
                return false;
            }
            let Some(next) = first.checked_add(object.count).filter(|&next| next <= end) else {
                return false;
            };
            first = next;
        }
        if first != end || names.is_empty() {
            return false;
        }
    }
    objects.next().is_none()
}

/// The model as an OBJ file: each corner's position, texture coordinate and normal, then each
/// part's triangles under its material (`names`, by part), naming `mtl` as its material file.
/// Retained representable submesh runs get object names without changing triangle or texture-set
/// ownership; this is not a reconstruction of the source's object/group hierarchy.
pub fn write_obj(mesh: &Mesh, mtl: &str, names: &[String]) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = writeln!(out, "mtllib {mtl}");
    for v in &mesh.vertices {
        let [x, y, z] = v.position;
        let _ = writeln!(out, "v {x} {y} {z}");
    }
    for v in &mesh.vertices {
        let [u, w] = v.uv;
        let _ = writeln!(out, "vt {u} {w}");
    }
    for v in &mesh.vertices {
        let [x, y, z] = v.normal;
        let _ = writeln!(out, "vn {x} {y} {z}");
    }
    let write_faces = |out: &mut String, first: usize, count: usize| {
        let Some(end) = first.checked_add(count) else { return };
        for t in mesh.triangles.get(first..end).unwrap_or(&[]) {
            let [a, b, c] = t.map(|k| u64::from(k) + 1);
            let _ = writeln!(out, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}");
        }
    };
    let named = obj_submesh_runs(mesh);
    let mut objects = mesh.submeshes.iter().peekable();
    for (i, part) in mesh.parts.iter().enumerate() {
        let _ = writeln!(out, "usemtl {}", names.get(i).map_or("default", String::as_str));
        if named {
            while let Some(object) = objects.next_if(|m| m.part == i) {
                let _ = writeln!(out, "o {}", object.name);
                write_faces(&mut out, object.first, object.count);
            }
        } else {
            write_faces(&mut out, part.first, part.count);
        }
    }
    out
}

/// A material file for [`write_obj`]: each material (its name, and the images beside it) white
/// and physically shaded, its properties indented.
pub fn write_mtl(materials: &[(&str, &PartImages)]) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for (name, images) in materials {
        let [(color, _), (roughness, _), (metallic, _)] = &images.maps;
        let _ = write!(out, "newmtl {name}\n\tmap_Kd {color}\n\tKd 1 1 1\n\tKa 0 0 0\n\tKs 0\n");
        if let Some((occlusion, _)) = &images.occlusion {
            let _ = writeln!(out, "\tmap_ao {occlusion}");
        }
        let _ = write!(
            out,
            "\tao 0\n\tsubsurface 0\n\tmap_metallic {metallic}\n\tspecularTint 0\n\tmap_roughness {roughness}\n\
             \tanisotropicRotation 0\n\tsheen 0.05\n\tsheenTint 0\n\tclearCoat 0\n\tclearCoatGloss 0\n"
        );
        if let Some((normal, _)) = &images.normal {
            let _ = writeln!(out, "\tmap_tangentSpaceNormal {normal}");
        }
        out.push('\n');
    }
    out
}

/// Reads a material file: each material's colour, roughness and metalness, and the images it
/// maps to its colour, roughness, metallic, normal and occlusion channels.
pub fn read_mtl(mtl: &str) -> Vec<Material> {
    let mut out: Vec<Material> = Vec::new();
    let mut plain_map = false;
    let mut diffuse_decal = false;
    for line in mtl.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        let mut words = line.split_whitespace();
        let Some(key) = words.next() else { continue };
        let rest: Vec<&str> = words.collect();
        if key == "newmtl" {
            if let Some(previous) = out.last_mut()
                && (!plain_map || diffuse_decal)
            {
                previous.obj_diffuse_tint = None;
            }
            plain_map = false;
            diffuse_decal = false;
            out.push(Material { name: rest.join(" "), ..Material::default() });
            continue;
        }
        let Some(m) = out.last_mut() else { continue };
        let file = || map_file(&rest);
        let number = || rest.first().and_then(|s| s.parse::<f32>().ok());
        match key {
            "Kd" => {
                let f: Vec<f32> = rest.iter().filter_map(|s| s.parse().ok()).collect();
                if let (Some(&r), Some(&g), Some(&b)) = (f.first(), f.get(1), f.get(2)) {
                    m.color = Some([r, g, b]);
                }
                // Do not reinterpret XYZ, spectral, malformed or out-of-range
                // Kd as an RGB multiplier merely because the old reader found numbers.
                m.obj_diffuse_tint = match f.as_slice() {
                    &[r, g, b] if rest.len() == 3 && f.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)) => {
                        Some([r, g, b])
                    }
                    _ => None,
                };
            }
            "Pr" | "roughness" => m.roughness = number(),
            "Pm" | "metallic" => m.metallic = number(),
            "map_Kd" => {
                m.color_map = file();
                plain_map = m.color_map.is_some() && rest.first().is_some_and(|w| !w.starts_with('-'));
            }
            // A decal blends rather than using the simple whole-map product.
            "decal" => diffuse_decal = true,
            "map_Pr" | "map_roughness" => m.roughness_map = file(),
            "map_Pm" | "map_metallic" => m.metallic_map = file(),
            "map_Bump" | "map_bump" | "bump" | "norm" | "map_Kn" | "map_tangentSpaceNormal" => m.normal_map = file(),
            "map_Ka" | "map_ao" | "map_AO" => m.occlusion_map = file(),
            _ => {}
        }
    }
    if let Some(previous) = out.last_mut()
        && (!plain_map || diffuse_decal)
    {
        previous.obj_diffuse_tint = None;
    }
    out
}

/// A map line's file: what follows its options (such as `-bm 1` or `-s 1 1 1`), spaces and all.
fn map_file(words: &[&str]) -> Option<String> {
    let mut rest = words;
    while let Some((option, after)) = rest.split_first().filter(|(w, _)| w.starts_with('-')) {
        let takes = match *option {
            "-mm" => 2,
            // up to three numbers
            "-o" | "-s" | "-t" => after.iter().take(3).take_while(|w| w.parse::<f32>().is_ok()).count(),
            _ => 1,
        };
        rest = after.get(takes..).unwrap_or(&[]);
    }
    (!rest.is_empty()).then(|| rest.join(" "))
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn normalized(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-12 && l.is_finite() { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 1.0, 0.0] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_export_names_reserve_authored_suffixes_and_case_collisions() {
        let names = |parts: &[&str]| distinct_part_names(parts.iter().map(|n| (*n).to_owned()).collect());
        assert_eq!(names(&["A", "B", "C"]), ["A", "B", "C"]);
        assert_eq!(names(&["A", "A", "B"]), ["A", "A_2", "B"]);
        assert_eq!(names(&["Paint_A", "Paint_A_3", "Paint_A"]), ["Paint_A", "Paint_A_3", "Paint_A_4"]);
        assert_eq!(
            names(&["Paint_A", "Paint_A_3", "Paint_A", "paint_a", "Paint_A_5", "Paint_A_4", "Other"]),
            ["Paint_A", "Paint_A_3", "Paint_A_6", "paint_a_7", "Paint_A_5", "Paint_A_4", "Other"]
        );
        assert_eq!(names(&["A", "A", "a_2"]), ["A", "A_3", "a_2"]);
        // Dense adversarial authored suffixes and repeated stems must all stay distinct.
        let mut dense = vec!["Ink".to_owned(); 512];
        dense.extend((2..=513).map(|n| format!("ink_{n}")));
        let kept = distinct_part_names(dense.clone());
        assert_eq!(kept.len(), dense.len());
        assert_eq!(kept.iter().map(|s| s.to_uppercase()).collect::<HashSet<_>>().len(), kept.len());
        assert_eq!(&kept[512..], &dense[512..], "generated stems cannot displace authored ones");
    }

    /// A unit cube, each face wound outwards, all using one quarter of the texture.
    const CUBE: &str = "mtllib cube.mtl
o Cube
v 0 0 0
v 1 0 0
v 1 1 0
v 0 1 0
v 0 0 1
v 1 0 1
v 1 1 1
v 0 1 1
vt 0 0
vt 0.5 0
vt 0.5 0.5
vt 0 0.5
usemtl body
f 1/1 4/4 3/3 2/2
f 5/1 6/2 7/3 8/4
usemtl lid
f 4/1 8/2 7/3 3/4
f 1/1 2/2 6/3 5/4
usemtl body
f 2/1 3/2 7/3 6/4
f -8/1 -4/2 -1/3 -5/4
";

    const SHARED_OBJECTS: &str = "v -1 -1 0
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

    fn same_obj_corners(a: &Mesh, b: &Mesh) {
        assert_eq!(a.triangles.len(), b.triangles.len());
        assert_eq!(a.parts, b.parts);
        for (ta, tb) in a.triangles.iter().zip(&b.triangles) {
            let corners = |m: &Mesh, t: &[u32; 3]| t.map(|i| m.vertices[i as usize]);
            assert_eq!(corners(a, ta), corners(b, tb));
        }
    }

    #[test]
    fn obj_writer_preserves_exact_named_shared_material_objects_and_corner_attributes() {
        let mesh = read_obj(SHARED_OBJECTS, None).unwrap();
        assert_eq!(mesh.parts, [Part { material: "Shared".into(), first: 0, count: 3 }]);
        assert_eq!(
            mesh.submeshes,
            [
                Submesh { name: "Lower Panel".into(), part: 0, first: 0, count: 1 },
                Submesh { name: "Tall Fin".into(), part: 0, first: 1, count: 2 },
            ]
        );
        let text = write_obj(&mesh, "shared.mtl", &["Shared".into()]);
        let runs: Vec<_> = text.lines().filter(|l| l.starts_with("usemtl ") || l.starts_with("o ")).collect();
        assert_eq!(runs, ["usemtl Shared", "o Lower Panel", "o Tall Fin"]);
        let again = read_obj(&text, None).unwrap();
        assert_eq!(again.submeshes, mesh.submeshes);
        same_obj_corners(&again, &mesh);

        // The same retained object may belong to two material parts; no extra
        // texture set, renamed object or reordering of either part is required.
        let two = SHARED_OBJECTS.replace("o Tall Fin", "usemtl Other\no Lower Panel");
        let mesh = read_obj(&two, None).unwrap();
        assert_eq!(mesh.parts.len(), 2);
        assert_eq!(mesh.submeshes.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Lower Panel"; 2]);
        let text = write_obj(&mesh, "two.mtl", &["Shared".into(), "Other".into()]);
        let again = read_obj(&text, None).unwrap();
        assert_eq!(again.submeshes, mesh.submeshes);
        same_obj_corners(&again, &mesh);
    }

    #[test]
    fn obj_writer_never_invents_or_writes_ambiguous_object_labels_or_drops_faces() {
        // The reader supplies "Shared" to the unnamed run, which is distinct
        // from but displays the same name as the authored run.
        let ambiguous = SHARED_OBJECTS.replace("o Lower Panel\n", "").replace("o Tall Fin", "o Shared");
        let ambiguous = read_obj(&ambiguous, None).unwrap();
        assert_eq!(ambiguous.submeshes.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Shared"; 2]);
        assert!(!obj_submesh_runs(&ambiguous));
        let check_legacy = |m: &Mesh| {
            let text = write_obj(m, "shared.mtl", &["Shared".into()]);
            assert!(!text.lines().any(|l| l.starts_with("o ")));
            assert_eq!(text.lines().filter(|l| l.starts_with("usemtl ")).count(), 1);
            let again = read_obj(&text, None).unwrap();
            same_obj_corners(&again, m);
        };
        check_legacy(&ambiguous);
        let mesh = read_obj(SHARED_OBJECTS, None).unwrap();
        for name in [
            "",
            " leading",
            "trailing ",
            "double  space",
            "a#comment",
            "line\nbreak",
            "carriage\rreturn",
            "tab\tname",
            "backslash\\",
        ] {
            let mut m = mesh.clone();
            m.submeshes[1].name = name.into();
            assert!(!obj_submesh_runs(&m));
            check_legacy(&m);
        }
        let mut missing = mesh.clone();
        missing.submeshes.pop();
        assert!(!obj_submesh_runs(&missing));
        check_legacy(&missing);
        let mut wrong_part = mesh.clone();
        wrong_part.submeshes[1].part = 1;
        assert!(!obj_submesh_runs(&wrong_part));
        check_legacy(&wrong_part);
        let mut overlapping = mesh.clone();
        overlapping.submeshes[1].first = 0;
        assert!(!obj_submesh_runs(&overlapping));
        check_legacy(&overlapping);
    }

    #[test]
    fn a_written_model_reads_back_the_same() {
        let mesh = read_obj(CUBE, None).unwrap();
        let names: Vec<String> = mesh.parts.iter().map(|p| p.material.clone()).collect();
        let text = write_obj(&mesh, "cube.mtl", &names);
        let images = PartImages {
            maps: ["color", "roughness", "metallic"].map(|c| (format!("body-{c}.png"), Vec::new())),
            normal: Some(("body-normal.png".into(), Vec::new())),
            occlusion: Some(("body-ambient_occlusion.png".into(), Vec::new())),
        };
        let mtl = write_mtl(&[("body", &images)]);
        assert!(mtl.contains("\tKs 0\n\tmap_ao body-ambient_occlusion.png\n\tao 0\n"));
        assert!(mtl.ends_with("\tclearCoatGloss 0\n\tmap_tangentSpaceNormal body-normal.png\n\n"));
        let again = read_obj(&text, Some(&mtl)).unwrap();
        assert_eq!(again.triangles.len(), mesh.triangles.len());
        assert_eq!(again.parts, mesh.parts);
        assert_eq!(again.submeshes, mesh.submeshes);
        assert_eq!(again.vertices.len(), mesh.vertices.len());
        // the same corners, triangle by triangle (numbered afresh as they are met)
        for (ta, tb) in again.triangles.iter().zip(&mesh.triangles) {
            for (&ca, &cb) in ta.iter().zip(tb) {
                let (a, b) = (again.vertices[ca as usize], mesh.vertices[cb as usize]);
                assert_eq!((a.position, a.uv), (b.position, b.uv));
                assert!(a.normal.iter().zip(&b.normal).all(|(x, y)| (x - y).abs() < 1e-6));
            }
        }
        assert_eq!(again.material_file.as_deref(), Some("cube.mtl"));
        let m = &again.materials[0];
        assert_eq!(m.color_map.as_deref(), Some("body-color.png"));
        assert_eq!(m.roughness_map.as_deref(), Some("body-roughness.png"));
        assert_eq!(m.metallic_map.as_deref(), Some("body-metallic.png"));
        assert_eq!(m.normal_map.as_deref(), Some("body-normal.png"));
        assert_eq!(m.occlusion_map.as_deref(), Some("body-ambient_occlusion.png"));
        assert_eq!(m.color, Some([1.0; 3]));
    }

    #[test]
    fn material_values_read_by_either_name() {
        let both = read_mtl(
            "newmtl a
Pr 0.25
Pm 0.75
newmtl b
	roughness 0.5
	metallic 1
",
        );
        assert_eq!(
            both.iter().map(|m| (m.roughness, m.metallic)).collect::<Vec<_>>(),
            [(Some(0.25), Some(0.75)), (Some(0.5), Some(1.0))]
        );
    }

    #[test]
    fn obj_diffuse_tint_admits_only_literal_rgb_and_plain_map_without_changing_legacy_material() {
        let rgb = Some([0.5, 0.25, 0.8]);
        let cases = [
            ("Kd .5 .25 .8\nmap_Kd color with spaces.png", rgb),
            ("map_Kd color.png\nKd .5 .25 .8", rgb),
            ("Kd 1 1 1\nmap_Kd color.png", Some([1.0; 3])),
            ("Kd 0 1 0\nmap_Kd color.png", Some([0.0, 1.0, 0.0])),
            ("Kd xyz .5 .25 .8\nmap_Kd color.png", None),
            ("Kd spectral curve.rfl .5\nmap_Kd color.png", None),
            ("Kd .5 bogus .25 .8\nmap_Kd color.png", None),
            ("Kd .5 .25 .8\nmap_Kd color.png\nKd .5 .25", None),
            ("Kd .5 .25 .8 .9\nmap_Kd color.png", None),
            ("Kd .5 .25 2\nmap_Kd color.png", None),
            ("Kd .5 NaN .8\nmap_Kd color.png", None),
            ("Kd .5 .25 .8", None),
            ("map_Kd color.png", None),
            ("Kd .5 .25 .8\nmap_Kd -mm 0 1 color.png", None),
            ("Kd .5 .25 .8\nmap_Kd -s 1 1 1 color.png", None),
            ("Kd .5 .25 .8\nmap_Kd color.png\ndecal mask.png", None),
            ("Kd .5 .25 .8\nmap_Kd color.png\nKd xyz .5 .25 .8", None),
            ("Kd .5 .25 .8\nmap_Kd color.png\nmap_Kd -clamp on next.png", None),
            ("Kd .5 .25 .8\nmap_Kd -clamp on first.png\nmap_Kd next.png", rgb),
        ];
        for (body, want) in cases {
            let m = read_mtl(&format!("newmtl first\n{body}\nnewmtl second\nmap_Kd second.png\n"));
            assert_eq!(m[0].obj_diffuse_tint, want, "{body}");
            assert_eq!(m[1].obj_diffuse_tint, None, "no previous material's factor");
        }
        let old = read_mtl("newmtl A\nKd xyz .5 .25 .8\nmap_Kd -s 1 2 A.png");
        assert_eq!(old[0].color, rgb);
        assert_eq!(old[0].color_map.as_deref(), Some("A.png"));
        assert_eq!(old[0].obj_diffuse_tint, None);
    }

    #[test]
    fn a_parts_surface_is_its_materials_else_plain() {
        let mut mesh = read_obj(CUBE, Some("newmtl body\nKd 1 0.5 2\nPr 0.25\n")).unwrap();
        assert_eq!(mesh.surface(0), ([1.0, 0.5, 1.0], 0.25, PLAIN_METALLIC));
        // a part without a material of its own, and one that isn't there
        assert_eq!(mesh.surface(1), ([1.0; 3], PLAIN_ROUGHNESS, PLAIN_METALLIC));
        assert_eq!(mesh.surface(9), ([1.0; 3], PLAIN_ROUGHNESS, PLAIN_METALLIC));
        mesh.materials.clear();
        assert_eq!(mesh.surface(0).0, [1.0; 3]);
    }

    #[test]
    fn a_cube_reads_as_triangles_by_material() {
        let mesh = read_obj(
            CUBE,
            Some("newmtl body\nKd 1 0 0\nmap_Kd -bm 1 -s 2 2 body color.png\nnewmtl lid\nmap_Pr rough.png\n"),
        )
        .unwrap();
        // six quads, fanned
        assert_eq!(mesh.triangles.len(), 12);
        // the two bodies' runs joined, first as they first came
        assert_eq!(
            mesh.parts,
            vec![
                Part { material: "body".into(), first: 0, count: 8 },
                Part { material: "lid".into(), first: 8, count: 4 },
            ]
        );
        assert_eq!(mesh.material_file.as_deref(), Some("cube.mtl"));
        assert_eq!(mesh.materials.len(), 2);
        assert_eq!(mesh.materials.first().unwrap().color, Some([1.0, 0.0, 0.0]));
        // a map's file after its options, spaces kept
        assert_eq!(mesh.materials.first().unwrap().color_map.as_deref(), Some("body color.png"));
        assert_eq!(mesh.materials.get(1).unwrap().roughness_map.as_deref(), Some("rough.png"));
        assert_eq!(mesh.bounds(), Some(([0.0; 3], [1.0; 3])));
        // corners sharing position and texture coordinate kept once
        assert!(mesh.vertices.len() < 24, "{}", mesh.vertices.len());
        // smooth normals made: unit length, pointing out of the cube's middle
        for v in &mesh.vertices {
            let n = v.normal;
            assert!(((n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() - 1.0).abs() < 1e-4);
            let out = [v.position[0] - 0.5, v.position[1] - 0.5, v.position[2] - 0.5];
            assert!(n[0] * out[0] + n[1] * out[1] + n[2] * out[2] > 0.0, "{v:?}");
        }
    }

    #[test]
    fn objects_are_submeshes_within_their_materials() {
        // a lid and its tab sharing one material, the can in another; more lid at the end
        let obj = "v 0 0 0
v 1 0 0
v 1 1 0
vt 0 0
vt 1 0
vt 1 1
o Lid
usemtl lid
f 1/1 2/2 3/3
o Tab
usemtl lid
f 1/1 2/2 3/3
f 1/1 2/2 3/3
o Can
usemtl can
f 1/1 2/2 3/3
o Lid
usemtl lid
f 1/1 2/2 3/3
";
        let mesh = read_obj(obj, None).unwrap();
        let parts: Vec<(&str, usize, usize)> =
            mesh.parts.iter().map(|p| (p.material.as_str(), p.first, p.count)).collect();
        assert_eq!(parts, [("lid", 0, 4), ("can", 4, 1)]);
        let subs: Vec<(&str, usize, usize, usize)> =
            mesh.submeshes.iter().map(|m| (m.name.as_str(), m.part, m.first, m.count)).collect();
        assert_eq!(subs, [("Lid", 0, 0, 2), ("Tab", 0, 2, 2), ("Can", 1, 4, 1)]);
        // without objects, each material is one, named after it
        let plain = read_obj(
            "v 0 0 0
v 1 0 0
v 1 1 0
vt 0 0
vt 1 0
vt 1 1
f 1/1 2/2 3/3
usemtl red
f 1/1 2/2 3/3
",
            None,
        )
        .unwrap();
        let names: Vec<&str> = plain.submeshes.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["Mesh 1", "red"]);
    }

    #[test]
    fn models_without_faces_or_texture_coordinates_are_refused() {
        assert_eq!(read_obj("v 0 0 0\nv 1 0 0\nv 0 1 0\n", None), Err(MeshError::PointCloud));
        assert_eq!(read_obj("# nothing\n", None), Err(MeshError::NoFaces));
        assert_eq!(read_obj("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n", None), Err(MeshError::NoTextureCoordinates));
        assert_eq!(read_obj("v 0 0 0\nf 1 2 3\n", None), Err(MeshError::Malformed(2)));
        assert_eq!(read_obj("v 0 zero 0\n", None), Err(MeshError::Malformed(1)));
    }

    #[test]
    fn a_line_finds_the_nearest_surface_and_its_texture_coordinates() {
        let square = |z: f32, name: &str| {
            format!("o {name}\nv -1 -1 {z}\nv 1 -1 {z}\nv 1 1 {z}\nv -1 1 {z}\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n")
        };
        let text = format!("{}f 1/1 2/2 3/3 4/4\n{}f 5/1 6/2 7/3 8/4\n", square(0.0, "near"), square(-1.0, "far"));
        let mesh = read_obj(&text, None).unwrap();
        let along = [0.0, 0.0, -1.0];
        // from in front, on the first square a quarter of the way along each side
        let hit = mesh.first_surface([-0.5, -0.5, 4.0], along, |_| false).unwrap();
        assert_eq!(hit.submesh, Some(0));
        assert!((hit.uv[0] - 0.25).abs() < 1e-5 && (hit.uv[1] - 0.25).abs() < 1e-5, "{:?}", hit.uv);
        assert!((hit.distance - 4.0).abs() < 1e-4);
        // the near one hidden, the far one is met; off the squares, nothing
        let hit = mesh.first_surface([0.0, 0.0, 4.0], along, |i| i == 0).unwrap();
        assert_eq!(hit.submesh, Some(1));
        assert!(mesh.first_surface([3.0, 0.0, 4.0], along, |_| false).is_none());
        // behind the line's start is not ahead of it
        assert!(mesh.first_surface([0.0, 0.0, -4.0], along, |_| false).is_none());
    }

    /// Literal original f32 arithmetic, for the ordinary-path bit comparison
    /// and the former both-infinite and lost-intersection witnesses.
    fn former_line_meets_triangle(
        from: [f32; 3],
        along: [f32; 3],
        a: [f32; 3],
        b: [f32; 3],
        c: [f32; 3],
    ) -> Option<(f32, f32, f32)> {
        let sub = |p: [f32; 3], q: [f32; 3]| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
        let dot = |p: [f32; 3], q: [f32; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
        let cross = |p: [f32; 3], q: [f32; 3]| {
            [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]]
        };
        let (ab, ac) = (sub(b, a), sub(c, a));
        let across = cross(along, ac);
        let det = dot(ab, across);
        if det.abs() < 1e-12 {
            return None;
        }
        let to = sub(from, a);
        let u = dot(to, across) / det;
        let up = cross(to, ab);
        let v = dot(along, up) / det;
        let d = dot(ac, up) / det;
        (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && d > 0.0).then_some((d, u, v))
    }

    fn depth_charts(half: f32, far: f32, near: f32) -> Mesh {
        // Both triangles cross the camera's centre; each has a distinct
        // material and UV chart. Far first is intentional, not an input sort.
        let obj = format!(
            "v -{half} -{half} {far}\nv {half} -{half} {far}\nv 0 {half} {far}\n\
             v -{half} -{half} {near}\nv {half} -{half} {near}\nv 0 {half} {near}\n\
             vt 0 0\nvt 0.5 0\nvt 0.25 0.5\nvt 0.5 0.5\nvt 1 0.5\nvt 0.75 1\nvn 0 0 1\n\
             o Far chart\nusemtl far_ink\nf 1/1/1 2/2/1 3/3/1\n\
             o Near chart\nusemtl near_ink\nf 4/4/1 5/5/1 6/6/1\n"
        );
        let mesh = read_obj(&obj, None).unwrap();
        assert_eq!(mesh.triangles.len(), 2);
        assert_eq!(
            mesh.submeshes.iter().map(|m| (m.name.as_str(), m.part)).collect::<Vec<_>>(),
            [("Far chart", 0), ("Near chart", 1)]
        );
        assert!(mesh.vertices.iter().all(|v| v.position.iter().all(|x| x.is_finite())));
        mesh
    }

    #[test]
    fn large_imported_ray_depth_orders_finite_distances_before_f32_output() {
        let down = [0.0, 0.0, -1.0];
        // 2^44 has a finite determinant and barycentrics, but the distance
        // numerator for *both* charts exceeds f32::MAX. 2^65 also overflows
        // intermediate determinant arithmetic; both are real finite OBJ data.
        for e in [0, 20, 44, 65] {
            let half = 2.0f32.powi(e);
            let mesh = depth_charts(half, -half, 0.0);
            let from = [0.0, 0.0, 4.0 * half];
            let triangle = |k: usize| mesh.triangles[k].map(|i| mesh.vertices[i as usize].position);
            if e == 44 {
                for k in [0, 1] {
                    let [a, b, c] = triangle(k);
                    let former = former_line_meets_triangle(from, down, a, b, c).unwrap();
                    assert_eq!(former, (f32::INFINITY, 0.25, 0.5));
                }
            } else if e == 65 {
                let [a, b, c] = triangle(0);
                assert!(former_line_meets_triangle(from, down, a, b, c).is_none());
            }
            let hit = mesh.first_surface(from, down, |_| false).unwrap();
            assert_eq!(hit, SurfaceHit { part: 1, submesh: Some(1), uv: [0.75, 0.75], distance: 4.0 * half });
            let far = mesh.first_surface(from, down, |i| i == 1).unwrap();
            assert_eq!(far, SurfaceHit { part: 0, submesh: Some(0), uv: [0.25, 0.25], distance: 5.0 * half });
            assert_eq!(mesh.first_surface(from, down, |i| i == 0), Some(hit));
            assert!(mesh.first_surface(from, down, |_| true).is_none());
            assert!(mesh.first_surface([3.0 * half, 0.0, from[2]], down, |_| false).is_none());
            assert!(mesh.first_surface([0.0, 0.0, -2.0 * half], down, |_| false).is_none());
            assert!(mesh.first_surface(from, [1.0, 0.0, 0.0], |_| false).is_none());
            // A genuine equal-depth tie still takes the first surviving run.
            let equal = depth_charts(half, 0.0, 0.0);
            assert_eq!(equal.first_surface(from, down, |_| false).unwrap().part, 0);
            assert_eq!(equal.first_surface(from, down, |i| i == 0).unwrap().part, 1);
        }

        // The existing public distance type can itself overflow. Ranking must
        // not compare those rounded infinities: only its final report is f32.
        let mesh = depth_charts(1.0, -f32::MAX, -2.0f32.powi(126));
        let from = [0.0, 0.0, f32::MAX];
        let near = mesh.first_surface(from, down, |_| false).unwrap();
        let far = mesh.first_surface(from, down, |i| i == 1).unwrap();
        assert_eq!((near.part, near.uv, near.distance), (1, [0.75, 0.75], f32::INFINITY));
        assert_eq!((far.part, far.uv, far.distance), (0, [0.25, 0.25], f32::INFINITY));
        let [a, b, c] = mesh.triangles[0].map(|i| mesh.vertices[i as usize].position);
        let [d, e, f] = mesh.triangles[1].map(|i| mesh.vertices[i as usize].position);
        assert!(
            line_meets_triangle(from, down, d, e, f).unwrap().0 < line_meets_triangle(from, down, a, b, c).unwrap().0
        );
        assert!(line_meets_triangle([0.0, 0.0, f32::INFINITY], down, a, b, c).is_none());
        assert!(line_meets_triangle(from, [0.0, f32::NAN, -1.0], a, b, c).is_none());
        eprintln!(
            "NATIVE LARGE OBJ RAY EXECUTED: finite distances after intermediate overflow, hidden and tie controls, internal ordering beyond f32 range"
        );
    }

    #[test]
    fn ordinary_ray_intersection_keeps_exact_former_f32_distance_and_barycentrics() {
        let mut rng = 0x91d2a56bu32;
        let mut coordinate = || {
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            ((rng % 8193) as i32 - 4096) as f32 / 128.0
        };
        let mut hits = 0;
        for _ in 0..16384 {
            let [from, along, a, b, c] = std::array::from_fn(|_| std::array::from_fn(|_| coordinate()));
            let old = former_line_meets_triangle(from, along, a, b, c);
            let actual = line_meets_triangle(from, along, a, b, c);
            hits += usize::from(old.is_some());
            assert_eq!(
                actual.map(|(d, u, v)| (d.to_bits(), u.to_bits(), v.to_bits())),
                old.map(|(d, u, v)| (f64::from(d).to_bits(), u.to_bits(), v.to_bits())),
            );
        }
        assert!(hits > 100);
        // Small determinant and two-sided exact edge/vertex behavior are not
        // changed by the exceptional retry, including a degenerate triangle.
        for half in [0.0, 2.0f32.powi(-24), 0.125, 1.0, 16.0, 16384.0] {
            let a = [-half, -half, 0.0];
            let b = [half, -half, 0.0];
            let c = [0.0, half, 0.0];
            for from in [[0.0, 0.0, 4.0], [half, -half, 4.0], [0.0, half, -4.0]] {
                for along in [[0.0, 0.0, -1.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]] {
                    assert_eq!(
                        line_meets_triangle(from, along, a, b, c).map(|(d, u, v)| (
                            d.to_bits(),
                            u.to_bits(),
                            v.to_bits()
                        )),
                        former_line_meets_triangle(from, along, a, b, c).map(|(d, u, v)| (
                            f64::from(d).to_bits(),
                            u.to_bits(),
                            v.to_bits()
                        )),
                    );
                }
            }
        }
        eprintln!(
            "NATIVE ORDINARY OBJ RAY EXACT BITS EXECUTED: {hits} random hits, plus misses and edge/degenerate controls"
        );
    }

    #[test]
    fn overlapping_texture_coordinates_are_found() {
        // the cube's faces all use the same quarter of the texture: almost all of it twice over
        let mesh = read_obj(CUBE, None).unwrap();
        assert!(mesh.uv_overlap(0, 64) > 0.9, "{}", mesh.uv_overlap(0, 64));
        // two triangles side by side, sharing an edge: none
        let flat = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3 4/4\n";
        let mesh = read_obj(flat, None).unwrap();
        assert_eq!(mesh.uv_overlap(0, 64), 0.0);
    }

    #[test]
    fn file_normals_are_kept() {
        let tri = "v 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nvn 0 0 -2\nf 1/1/1 2/2/1 3/3/1\n";
        let mesh = read_obj(tri, None).unwrap();
        assert!(mesh.vertices.iter().all(|v| v.normal == [0.0, 0.0, -1.0]));
    }
}
