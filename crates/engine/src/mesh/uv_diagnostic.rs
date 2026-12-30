//! Bounded read-only UV atlas diagnostics for the actual selected Mesh part.
//! Sampled atlas pixel coverage, not exact continuous intersection or measured
//! physical surface area. No topology welding, UV edits, GPU, color or material.
use super::Mesh;
pub const SIDE: usize = 256;
pub const MAX_TRIANGLES: usize = 250_000;
pub const MAX_VISITS: usize = 2_000_000;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Part,
    Invalid,
    Budget,
}
impl Error {
    pub fn label(self) -> &'static str {
        match self {
            Self::Part => "No selected texture set.",
            Self::Invalid => "Invalid native mesh coordinates or indices.",
            Self::Budget => "Texture set exceeds the bounded diagnostic triangle budget.",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    Sampled {
        unused: u32,
        unique: u32,
        shared: u32,
        visits: u32,
    },
    /// Native repeat addressing cannot be reported as unique unwrapped coverage.
    OutsideUnitDomain,
    /// Full candidate scan budget would be exceeded; no partial count is returned.
    Budget,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub set: u32,
    pub texture_side: u32,
    pub triangles: u32,
    pub uv_degenerate: u32,
    pub surface_degenerate: u32,
    pub outside_unit: u32,
    pub uv_area_sum: f64,
    pub surface_area_source_units2: f64,
    /// Global ratio of summed triangle areas, not local density nor unique UV.
    /// Model coordinate units are not assumed metric.
    pub aggregate_texels_per_source_unit: Option<f64>,
    pub coverage: Coverage,
}
fn edge(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}
fn included(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> bool {
    let e = edge(a, b, p);
    e > 0. || (e == 0. && (b[1] < a[1] || (b[1] == a[1] && b[0] > a[0])))
}
fn surface_area([a, b, c]: [[f64; 3]; 3]) -> f64 {
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let cross = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    0.5 * cross[0].hypot(cross[1]).hypot(cross[2])
}

/// UVs and source positions in the same triangle corner order.
type TriangleCoords = ([[f64; 2]; 3], [[f64; 3]; 3]);

fn coords(mesh: &Mesh, [a, b, c]: [u32; 3]) -> Result<TriangleCoords, Error> {
    let [a, b, c] = [a, b, c].map(|i| mesh.vertices.get(i as usize));
    let [Some(a), Some(b), Some(c)] = [a, b, c] else { return Err(Error::Invalid) };
    let p = [a.position, b.position, c.position].map(|v| v.map(f64::from));
    let uv = [a.uv, b.uv, c.uv].map(|v| v.map(f64::from));
    if !p.into_iter().flatten().chain(uv.into_iter().flatten()).all(f64::is_finite) {
        return Err(Error::Invalid);
    }
    Ok((uv, p))
}
fn raster_bounds(p: [[f64; 2]; 3]) -> [usize; 4] {
    let lo = |axis: usize| {
        p.iter().filter_map(|v| v.get(axis).copied()).fold(f64::INFINITY, f64::min).floor().clamp(0., SIDE as f64)
            as usize
    };
    let hi = |axis: usize| {
        p.iter().filter_map(|v| v.get(axis).copied()).fold(f64::NEG_INFINITY, f64::max).ceil().clamp(0., SIDE as f64)
            as usize
    };
    [lo(0), lo(1), hi(0), hi(1)]
}
fn raster_coords(uv: [[f64; 2]; 3]) -> [[f64; 2]; 3] {
    uv.map(|[u, v]| [u * SIDE as f64, (1. - v) * SIDE as f64])
}
/// Real triangle count cap and preflight actual candidate bbox visits. Coverage
/// never silently truncates. A repeated domain is reported as unknown instead of
/// misrepresenting clipped coverage or inventing UDIM tiles.
pub fn report(mesh: &Mesh, set: usize, texture_side: u32) -> Result<Report, Error> {
    if !(1..=4096).contains(&texture_side) {
        return Err(Error::Invalid);
    }
    let part = mesh.parts.get(set).ok_or(Error::Part)?;
    if part.count > MAX_TRIANGLES {
        return Err(Error::Budget);
    }
    let tris = mesh
        .triangles
        .get(part.first..part.first.checked_add(part.count).ok_or(Error::Invalid)?)
        .ok_or(Error::Invalid)?;
    let (mut deg_uv, mut deg_surf, mut outside) = (0u32, 0u32, 0u32);
    let (mut uv_sum, mut surface_sum) = (0., 0.);
    let mut visits = 0usize;
    for &t in tris {
        let (uv, p) = coords(mesh, t)?;
        let ua = edge(uv[0], uv[1], uv[2]).abs() * 0.5;
        let sa = surface_area(p);
        if !ua.is_finite() || !sa.is_finite() {
            return Err(Error::Invalid);
        }
        uv_sum += ua;
        surface_sum += sa;
        if ua == 0. {
            deg_uv += 1;
        }
        if sa == 0. {
            deg_surf += 1;
        }
        if uv.into_iter().flatten().any(|v| !(0.0..=1.0).contains(&v)) {
            outside += 1;
        } else if ua > 0. {
            let [x0, y0, x1, y1] = raster_bounds(raster_coords(uv));
            visits = visits.saturating_add((x1 - x0) * (y1 - y0));
        }
    }
    let coverage = if outside > 0 {
        Coverage::OutsideUnitDomain
    } else if visits > MAX_VISITS {
        Coverage::Budget
    } else {
        let mut cover = vec![0u8; SIDE * SIDE];
        for &t in tris {
            let (uv, _) = coords(mesh, t)?;
            let [a, b, c] = raster_coords(uv);
            let signed = edge(a, b, c);
            if signed == 0. {
                continue;
            }
            let (b, c) = if signed < 0. { (c, b) } else { (b, c) };
            let [x0, y0, x1, y1] = raster_bounds([a, b, c]);
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = [x as f64 + 0.5, y as f64 + 0.5];
                    if included(a, b, p) && included(b, c, p) && included(c, a, p) {
                        // Saturate at two: categories do not falsely claim exact
                        // overdraw count beyond two.
                        if let Some(v) = cover.get_mut(y * SIDE + x) {
                            *v = (*v + 1).min(2);
                        }
                    }
                }
            }
        }
        let unused = cover.iter().filter(|&&c| c == 0).count() as u32;
        let unique = cover.iter().filter(|&&c| c == 1).count() as u32;
        let shared = cover.iter().filter(|&&c| c == 2).count() as u32;
        Coverage::Sampled { unused, unique, shared, visits: visits as u32 }
    };
    let density = if outside == 0 && deg_uv == 0 && deg_surf == 0 && surface_sum > 0. && uv_sum > 0. {
        let ratio = (uv_sum / surface_sum).sqrt() * f64::from(texture_side);
        ratio.is_finite().then_some(ratio)
    } else {
        None
    };
    Ok(Report {
        set: u32::try_from(set).map_err(|_| Error::Part)?,
        texture_side,
        triangles: tris.len() as u32,
        uv_degenerate: deg_uv,
        surface_degenerate: deg_surf,
        outside_unit: outside,
        uv_area_sum: uv_sum,
        surface_area_source_units2: surface_sum,
        aggregate_texels_per_source_unit: density,
        coverage,
    })
}
#[cfg(test)]
mod tests {
    use super::super::read_obj;
    use super::*;
    const SQUARE: &str =
        "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3\nf 1/1 3/3 4/4\n";
    #[test]
    fn actual_adjacent_triangles_cover_once_and_density() {
        let mesh = read_obj(SQUARE, None).unwrap();
        let r = report(&mesh, 0, 128).unwrap();
        assert_eq!(r.triangles, 2);
        assert_eq!((r.uv_area_sum, r.surface_area_source_units2), (1., 1.));
        assert_eq!(r.aggregate_texels_per_source_unit, Some(128.));
        assert!(matches!(r.coverage, Coverage::Sampled { unused: 0, unique: 65536, shared: 0, .. }));
        let mut reversed = mesh.clone();
        for t in &mut reversed.triangles {
            t.swap(1, 2);
        }
        assert_eq!(r, report(&reversed, 0, 128).unwrap());
    }
    #[test]
    fn overlapping_duplicate_is_not_unique_and_repeat_not_udim() {
        let mut mesh = read_obj(SQUARE, None).unwrap();
        mesh.triangles.extend_from_within(..);
        mesh.parts[0].count = 4;
        let r = report(&mesh, 0, 128).unwrap();
        assert!(matches!(r.coverage, Coverage::Sampled { unused: 0, unique: 0, shared: 65536, .. }));
        mesh.vertices[0].uv[0] = -0.25;
        let r = report(&mesh, 0, 128).unwrap();
        assert!(r.outside_unit > 0);
        assert_eq!(r.coverage, Coverage::OutsideUnitDomain);
        assert_eq!(r.aggregate_texels_per_source_unit, None);
    }
    #[test]
    fn refuse_budget_not_partial_counts_and_invalid_index() {
        let mut mesh = read_obj(SQUARE, None).unwrap();
        let tris = mesh.triangles.clone();
        for _ in 0..20 {
            mesh.triangles.extend(&tris);
        }
        mesh.parts[0].count = mesh.triangles.len();
        let r = report(&mesh, 0, 64).unwrap();
        assert_eq!(r.coverage, Coverage::Budget);
        mesh.triangles[0][0] = u32::MAX;
        assert_eq!(report(&mesh, 0, 64), Err(Error::Invalid));
    }
    #[test]
    fn degenerate_uv_and_source_surface_are_distinct() {
        let mut mesh = read_obj(SQUARE, None).unwrap();
        for v in &mut mesh.vertices {
            v.uv = [0.25, 0.25];
        }
        let r = report(&mesh, 0, 64).unwrap();
        assert_eq!((r.uv_degenerate, r.surface_degenerate), (2, 0));
        assert_eq!(r.aggregate_texels_per_source_unit, None);
        assert!(matches!(r.coverage, Coverage::Sampled { unused: 65536, unique: 0, shared: 0, .. }));
        let mut mesh = read_obj(SQUARE, None).unwrap();
        for v in &mut mesh.vertices {
            v.position = [0., 0., 0.];
        }
        let r = report(&mesh, 0, 64).unwrap();
        assert_eq!((r.uv_degenerate, r.surface_degenerate), (0, 2));
        assert_eq!(r.aggregate_texels_per_source_unit, None);
    }
}
