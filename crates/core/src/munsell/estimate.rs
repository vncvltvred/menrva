//! Strict local forward/inverse estimate from the admitted real-only renotation.
//! Not the ASTM or Centore converter: no extrapolated source, no estimated point
//! promoted into the atlas, no measured spectral/physical-chip claim.
use super::solid::solid;
use super::{C, adapt_c_to_d65, chips, linear_rgb, neutral_y, preview, source_metrics, xyz};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hvc {
    pub hue: Option<f64>,
    pub value: f64,
    pub chroma: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    pub hvc: Hvc,
    /// Illuminant C chromaticity and normalized diffuser-relative Y (0–100).
    pub xy_y: [f64; 3],
    pub d65_xyz: [f64; 3],
    pub srgb_linear: [f64; 3],
    pub rgb: u32,
    pub in_gamut: bool,
    /// Some only for an exact chromatic source row, never for an estimate.
    pub exact_source: Option<usize>,
    /// Actual chromatic source vertices, lower then upper value plane.
    /// A None vertex indicates the synthetic Illuminant-C neutral pole.
    pub vertices: [Option<usize>; 6],
    pub value_bracket: [u8; 2],
}
#[derive(Clone, Copy)]
struct Plane {
    low: u8,
    high: u8,
    t: f64,
    y: f64,
    value: f64,
}
#[derive(Clone, Copy)]
struct Vertex {
    xy: [f64; 2],
    ids: [Option<usize>; 2],
}
#[derive(Clone, Copy)]
struct Triangle {
    v: [Vertex; 3],
    h: u8,
    c: u8,
    upper: bool,
}
const EPS: f64 = 1e-9;
fn plane_y() -> Option<&'static [f64; 9]> {
    static VALUES: OnceLock<Option<[f64; 9]>> = OnceLock::new();
    VALUES
        .get_or_init(|| {
            let mut out = [None; 9];
            for (i, c) in chips().iter().enumerate().filter(|(_, c)| c.hue.is_some()) {
                let slot = out.get_mut(usize::from(c.value_tenths / 10).checked_sub(1)?)?;
                let y = source_metrics(i)?.normalized_y_percent;
                if slot.is_some_and(|old: f64| (old - y).abs() > EPS) {
                    return None;
                }
                *slot = Some(y);
            }
            let mut values = [0.; 9];
            for (slot, v) in values.iter_mut().zip(out) {
                *slot = v?;
            }
            if !values.windows(2).all(|w| w[0] < w[1]) {
                return None;
            }
            Some(values)
        })
        .as_ref()
}
fn at_value(v: f64) -> Option<Plane> {
    if !v.is_finite() || !(1.0..=9.).contains(&v) {
        return None;
    }
    let values = plane_y()?;
    let low = v.floor() as u8;
    let high = v.ceil() as u8;
    let a = *values.get(usize::from(low - 1))?;
    let b = *values.get(usize::from(high - 1))?;
    if low == high {
        return Some(Plane { low, high, t: 0., y: a, value: v });
    }
    // Follow the corrected value quintic shape, anchored to the original
    // tabulated (rounded) luminance values. The small residual interpolates
    // continuously; no claim of a new standard value function.
    let f = v - f64::from(low);
    let lo_err = a - neutral_y(f64::from(low)) * 100.;
    let hi_err = b - neutral_y(f64::from(high)) * 100.;
    let y = 100. * neutral_y(v) + lo_err + (hi_err - lo_err) * f;
    if !(a..=b).contains(&y) {
        return None;
    }
    Some(Plane { low, high, t: (y - a) / (b - a), y, value: v })
}
fn at_y(y: f64) -> Option<Plane> {
    let values = plane_y()?;
    if !y.is_finite() || y < values[0] - EPS || y > values[8] + EPS {
        return None;
    }
    for (i, &v) in values.iter().enumerate() {
        if (y - v).abs() < EPS {
            return at_value((i + 1) as f64);
        }
    }
    let mut lo = 1.;
    let mut hi = 9.;
    for _ in 0..60 {
        let m = (lo + hi) * 0.5;
        if at_value(m)?.y < y { lo = m } else { hi = m }
    }
    at_value((lo + hi) * 0.5)
}
// h is the unwrapped canonical 2.5-unit sector index, 0=10RP.
fn raw_vertex(h: u8, v: u8, c: u8) -> Option<(Option<usize>, [f64; 2])> {
    if c == 0 {
        return Some((None, [C.0, C.1]));
    }
    let id = solid()?.cell(Some((h + 39) % 40), v * 10, c)?.index()?;
    Some((Some(id), source_metrics(id)?.illuminant_c_xy))
}
fn vertex(h: u8, c: u8, p: Plane) -> Option<Vertex> {
    let (a, xy) = raw_vertex(h, p.low, c)?;
    let (b, uv) = raw_vertex(h, p.high, c)?;
    Some(Vertex { xy: [xy[0] + (uv[0] - xy[0]) * p.t, xy[1] + (uv[1] - xy[1]) * p.t], ids: [a, b] })
}
fn determinant(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}
fn triangle(h: u8, c: u8, upper: bool, p: Plane) -> Option<Triangle> {
    let n = (h + 1) % 40;
    let v = if c == 0 {
        if upper {
            return None;
        }
        [vertex(h, 0, p)?, vertex(n, 2, p)?, vertex(h, 2, p)?]
    } else if upper {
        [vertex(h, c, p)?, vertex(n, c + 2, p)?, vertex(h, c + 2, p)?]
    } else {
        [vertex(h, c, p)?, vertex(n, c, p)?, vertex(n, c + 2, p)?]
    };
    // Canonical orientation of the real source; fail closed on fold or degeneracy.
    if determinant(v[0].xy, v[1].xy, v[2].xy) >= -1e-12 {
        return None;
    }
    Some(Triangle { v, h, c, upper })
}
fn cyclic_distance(a: f64, b: f64) -> f64 {
    ((a - b + 50.).rem_euclid(100.) - 50.).abs()
}
fn exact(h: Hvc, p: Plane) -> Option<usize> {
    if p.low != p.high || h.chroma <= 0. {
        return None;
    }
    let hu = h.hue?;
    let sector = (hu / 2.5).round();
    let chroma_step = (h.chroma / 2.).round();
    // Test the original normalized coordinates against the exactly
    // representable chart lattice, not a rounded division. E.g. the
    // smallest positive f64 hue divided by 2.5 underflows to zero;
    // it is not the exact 10RP seam reference.
    if hu != sector * 2.5 || h.chroma != chroma_step * 2. {
        return None;
    }
    raw_vertex(sector as u8 % 40, p.low, (chroma_step * 2.) as u8)?.0
}
fn make(h: Hvc, p: Plane, xy: [f64; 2], ids: [Option<usize>; 6], id: Option<usize>) -> Option<Estimate> {
    if !xy.iter().all(|a| a.is_finite()) || xy[0] < 0. || xy[1] <= 0. || xy[0] + xy[1] > 1. + EPS {
        return None;
    }
    let source = xyz(xy[0], xy[1], p.y / 100.);
    let d65_xyz = adapt_c_to_d65(source).map(|x| x * 100.);
    let srgb_linear = linear_rgb(source);
    let (rgb, in_gamut) = preview(srgb_linear);
    Some(Estimate {
        hvc: h,
        xy_y: [xy[0], xy[1], p.y],
        d65_xyz,
        srgb_linear,
        rgb,
        in_gamut,
        exact_source: id,
        vertices: ids,
        value_bracket: [p.low, p.high],
    })
}
fn sampled(h: Hvc, p: Plane, t: Triangle, w: [f64; 3]) -> Option<Estimate> {
    let mut xy = [0.; 2];
    let mut ids = [None; 6];
    for (i, (v, w)) in t.v.into_iter().zip(w).enumerate() {
        for (x, q) in xy.iter_mut().zip(v.xy) {
            *x += q * w
        }
        *ids.get_mut(i)? = v.ids[0];
        *ids.get_mut(i + 3)? = v.ids[1];
    }
    make(h, p, xy, ids, None)
}
/// Hue is the continuous canonical 0..100 Munsell ruler (100 wraps to 0,
/// not degrees); hue absent exactly on the neutral model axis. V1..9 only.
/// For a positive-chroma estimate, every triangle vertex at both bounding
/// planes must be admitted, even if a corner weight is zero. Exact tabulated
/// chromatic vertices are additionally accepted literally.
pub fn forward(mut h: Hvc) -> Option<Estimate> {
    let p = at_value(h.value)?;
    if !h.chroma.is_finite() || !(0.0..=38.).contains(&h.chroma) {
        return None;
    }
    if h.chroma == 0. {
        if h.hue.is_some() {
            return None;
        }
        return make(h, p, [C.0, C.1], [None; 6], None);
    }
    let hu = h.hue?;
    if !hu.is_finite() || !(0.0..=100.).contains(&hu) {
        return None;
    }
    let hu = hu.rem_euclid(100.);
    h.hue = Some(hu);
    if let Some(id) = exact(h, p) {
        let xy = source_metrics(id)?.illuminant_c_xy;
        return make(h, p, xy, [Some(id); 6], Some(id));
    }
    for sector in 0u8..40 {
        let left = f64::from(sector) * 2.5;
        let u = (hu - left).rem_euclid(100.) / 2.5;
        if u > 1. + EPS {
            continue;
        }
        let u = u.clamp(0., 1.);
        for c in (0u8..38).step_by(2) {
            let v = (h.chroma - f64::from(c)) / 2.;
            if !(-EPS..=1. + EPS).contains(&v) {
                continue;
            }
            let v = v.clamp(0., 1.);
            if c == 0 {
                if let Some(t) = triangle(sector, c, false, p) {
                    return sampled(h, p, t, [1. - v, v * u, v * (1. - u)]);
                }
            } else {
                if u >= v {
                    if let Some(t) = triangle(sector, c, false, p) {
                        return sampled(h, p, t, [1. - u, (u - v).max(0.), v]);
                    }
                }
                if v >= u {
                    if let Some(t) = triangle(sector, c, true, p) {
                        return sampled(h, p, t, [1. - v, u, (v - u).max(0.)]);
                    }
                }
            }
        }
    }
    None
}
fn barycentric(t: Triangle, q: [f64; 2]) -> Option<[f64; 3]> {
    let [a, b, c] = t.v.map(|v| v.xy);
    let d = determinant(a, b, c);
    let mut w = [determinant(q, b, c) / d, determinant(a, q, c) / d, determinant(a, b, q) / d];
    if !w.iter().all(|x| (-EPS..=1. + EPS).contains(x)) {
        return None;
    }
    w = w.map(|x| x.clamp(0., 1.));
    let sum = w.iter().sum::<f64>();
    Some(w.map(|x| x / sum))
}
fn hvc_at(t: Triangle, w: [f64; 3], value: f64) -> Option<Hvc> {
    let (u, c) = if t.c == 0 {
        let radius = w[1] + w[2];
        if radius < EPS {
            return None;
        }
        (w[1] / radius, 2. * radius)
    } else if t.upper {
        (w[1], f64::from(t.c) + 2. * (w[1] + w[2]))
    } else {
        (w[1] + w[2], f64::from(t.c) + 2. * w[2])
    };
    Some(Hvc { hue: Some((f64::from(t.h) * 2.5 + 2.5 * u).rem_euclid(100.)), value, chroma: c })
}
fn same(a: Hvc, b: Hvc) -> bool {
    (a.chroma - b.chroma).abs() < 1e-6
        && (a.value - b.value).abs() < 1e-6
        && match (a.hue, b.hue) {
            (None, None) => true,
            (Some(x), Some(y)) => cyclic_distance(x, y) < 1e-5,
            _ => false,
        }
}
/// Invert only the admitted local model. Different candidate HVCs for one
/// point are ambiguous and refused; shared edges must resolve identically.
/// Input is Illuminant C xy with diffuser-relative Y, not raw MgO Y or sRGB.
pub fn inverse(xy_y: [f64; 3]) -> Option<Estimate> {
    let [x, y, lum] = xy_y;
    if !x.is_finite() || !y.is_finite() || x < 0. || y <= 0. || x + y > 1. + EPS {
        return None;
    }
    let p = at_y(lum)?;
    let q = [x, y];
    if (x - C.0).abs() < 1e-12 && (y - C.1).abs() < 1e-12 {
        return forward(Hvc { hue: None, value: p.value, chroma: 0. });
    }
    let mut found: Option<Hvc> = None;
    if p.low == p.high {
        for (i, c) in chips().iter().enumerate().filter(|(_, c)| c.hue.is_some() && c.value_tenths == p.low * 10) {
            let xy = source_metrics(i)?.illuminant_c_xy;
            if (xy[0] - x).abs() < 1e-12 && (xy[1] - y).abs() < 1e-12 {
                let h = Hvc {
                    hue: Some(((f64::from(c.hue?) + 1.) * 2.5).rem_euclid(100.)),
                    value: p.value,
                    chroma: f64::from(c.chroma),
                };
                if found.is_some_and(|old| !same(old, h)) {
                    return None;
                }
                found = Some(h);
            }
        }
    }
    for sector in 0u8..40 {
        for c in (0u8..38).step_by(2) {
            for upper in [false, true] {
                let Some(t) = triangle(sector, c, upper, p) else { continue };
                let Some(w) = barycentric(t, q) else { continue };
                let Some(h) = hvc_at(t, w, p.value) else { continue };
                if found.is_some_and(|old| !same(old, h)) {
                    return None;
                }
                if found.is_none() {
                    found = Some(h)
                }
            }
        }
    }
    let estimate = forward(found?)?;
    if (estimate.xy_y[0] - x).abs() > 1e-7
        || (estimate.xy_y[1] - y).abs() > 1e-7
        || (estimate.xy_y[2] - lum).abs() > 1e-7
    {
        return None;
    }
    Some(estimate)
}

/// A strict same-V/H display alternative, not an atlas source or perceptual
/// gamut-mapping intent. The result is the highest reachable in-gamut C within
/// one continuously supported radial segment chain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChromaMap {
    pub original: Estimate,
    pub mapped: Estimate,
    pub removed: f64,
}
fn radial(h: Hvc, c: f64) -> Option<Estimate> {
    forward(Hvc { hue: if c == 0. { None } else { h.hue }, value: h.value, chroma: c })
}
fn clip_halfspace(a: f64, b: f64, range: &mut [f64; 2]) -> bool {
    // Restrict t in [0,1] to a+(b-a)t>=0.
    if a >= 0. && b >= 0. {
        return true;
    }
    if a < 0. && b < 0. {
        return false;
    }
    let at = a / (a - b);
    if a < 0. {
        range[0] = range[0].max(at)
    } else {
        range[1] = range[1].min(at)
    }
    range[0] <= range[1]
}
/// Within a fixed-H/V triangle radial line, x,y are affine in C and Y
/// constant. Multiplying each linear sRGB channel by positive chromaticity
/// y removes the denominator; the six cube inequalities are linear in C.
/// No monotonic gamut assumption, no binary search across unsupported cells.
pub fn reduce_chroma(h: Hvc) -> Option<ChromaMap> {
    let original = forward(h)?;
    if original.in_gamut {
        return Some(ChromaMap { original, mapped: original, removed: 0. });
    }
    let mut points = vec![0., h.chroma];
    let u = h.hue?.rem_euclid(2.5) / 2.5;
    for c in (2u8..=38).step_by(2) {
        let c = f64::from(c);
        if c < h.chroma {
            points.push(c)
        }
        let split = c + 2. * u;
        if split > 0. && split < h.chroma {
            points.push(split)
        }
    }
    points.sort_by(f64::total_cmp);
    points.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    for segment in points.windows(2).rev() {
        let [lo, hi] = segment else { return None };
        let (lo, hi) = (*lo, *hi);
        let a = radial(h, lo)?;
        let b = radial(h, hi)?;
        let middle = radial(h, (lo + hi) * 0.5)?;
        // Adjacent admitted triangles share actual edge geometry. Avoid
        // treating an isolated known vertex or a discontinuity as a segment.
        for ((x, y), m) in a.xy_y[..2].iter().zip(&b.xy_y[..2]).zip(&middle.xy_y[..2]) {
            if (0.5 * (x + y) - m).abs() > 1e-9 {
                return None;
            }
        }
        let ya = a.xy_y[1];
        let yb = b.xy_y[1];
        let mut range = [0., 1.];
        let mut admitted = true;
        for (ra, rb) in a.srgb_linear.into_iter().zip(b.srgb_linear) {
            let na = ra * ya;
            let nb = rb * yb;
            if !clip_halfspace(na, nb, &mut range) || !clip_halfspace(ya - na, yb - nb, &mut range) {
                admitted = false;
                break;
            }
        }
        if admitted {
            let mut amount = lo + (hi - lo) * range[1];
            let mut mapped = radial(h, amount)?;
            // Only floating-point boundary noise; move toward the proven
            // feasible interval, never clip an output from outside it.
            if !mapped.in_gamut {
                amount = lo + (hi - lo) * (range[1] - (range[1] - range[0]) * 1e-8);
                mapped = radial(h, amount)?;
            }
            if !mapped.in_gamut {
                return None;
            }
            return Some(ChromaMap { original, mapped, removed: h.chroma - amount });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::munsell::{lookup_notation, notation};
    #[test]
    fn native_local_estimate_all_chromatic_vertices_exact_and_neutral_model_distinct() {
        for (i, c) in chips().iter().enumerate().filter(|(_, c)| c.hue.is_some()) {
            let h = Hvc {
                hue: Some(((f64::from(c.hue.unwrap()) + 1.) * 2.5).rem_euclid(100.)),
                value: f64::from(c.value_tenths) / 10.,
                chroma: f64::from(c.chroma),
            };
            let e = forward(h).unwrap();
            assert_eq!(e.exact_source, Some(i), "{}", notation(c));
            assert_eq!((e.rgb, e.in_gamut), (c.rgb, c.in_gamut));
            let m = source_metrics(i).unwrap();
            assert_eq!(&e.xy_y[..2], &m.illuminant_c_xy);
            assert_eq!(e.xy_y[2], m.normalized_y_percent);
        }
        let n = forward(Hvc { hue: None, value: 5., chroma: 0. }).unwrap();
        let ideal = source_metrics(lookup_notation("N 5/").unwrap()).unwrap();
        assert_eq!(n.exact_source, None);
        assert!((n.xy_y[2] - 19.27575).abs() < 1e-9);
        assert!((n.xy_y[2] - ideal.normalized_y_percent).abs() > 0.003);
        assert_eq!(inverse(n.xy_y).unwrap().hvc, n.hvc);
        assert!(forward(Hvc { hue: Some(0.), value: 5., chroma: 0. }).is_none());
    }
    #[test]
    fn native_local_exact_identity_hue_seam_and_representable_near_lattice() {
        let zero = Hvc { hue: Some(0.), value: 5., chroma: 2. };
        let seam = lookup_notation("10RP 5/2").unwrap();
        let next = lookup_notation("2.5R 5/2").unwrap();
        let literal = forward(zero).unwrap();
        assert_eq!(literal.exact_source, Some(seam));
        assert_eq!(forward(Hvc { hue: Some(100.), ..zero }), Some(literal));
        assert_eq!(forward(Hvc { hue: Some(-0.), ..zero }).unwrap().exact_source, Some(seam));
        let tiny = f64::from_bits(1);
        assert!(tiny > 0.);
        assert_eq!(tiny / 2.5, 0., "the old quotient equality falsely admitted the exact seam");
        let nearby = forward(Hvc { hue: Some(tiny), ..zero }).unwrap();
        assert_eq!(nearby.hvc.hue.map(f64::to_bits), Some(tiny.to_bits()));
        assert_eq!(nearby.exact_source, None);
        // Both the genuine near-seam interpolation and exact seam can
        // round to the same display code and xyY. Identity must differ.
        assert_eq!(nearby.xy_y, literal.xy_y);
        assert_eq!(nearby.rgb, literal.rgb);
        assert_eq!(nearby.vertices, [None, Some(next), Some(seam), None, Some(next), Some(seam)]);
        assert!(forward(Hvc { hue: Some(-tiny), ..zero }).is_none());
        let almost_neutral = forward(Hvc { chroma: tiny, ..zero }).unwrap();
        assert_eq!(almost_neutral.hvc.chroma.to_bits(), tiny.to_bits());
        assert_eq!(almost_neutral.exact_source, None);
        assert_eq!(almost_neutral.hvc.hue, Some(0.));

        // All exact 2.5-unit hue positions at V5/C2 have actual references.
        // Adjacent representable numbers must not be labelled as exact,
        // including the smallest positive hue and just below the 100 alias.
        let p = at_value(5.).unwrap();
        for sector in 0..40 {
            let h = f64::from(sector) * 2.5;
            let coord = Hvc { hue: Some(h), ..zero };
            let source = exact(coord, p).unwrap();
            assert_eq!(chips()[source].hue, Some(((sector + 39) % 40) as u8));
            for neighbor in [h.next_down(), h.next_up()] {
                if (0.0..100.0).contains(&neighbor) {
                    assert!(exact(Hvc { hue: Some(neighbor), ..coord }, p).is_none());
                }
            }
            for chroma in (2..=38).step_by(2) {
                let c = f64::from(chroma);
                for neighbor in [c.next_down(), c.next_up()] {
                    assert!(exact(Hvc { chroma: neighbor, ..coord }, p).is_none());
                }
            }
        }
        assert!(exact(Hvc { hue: Some(100f64.next_down()), ..zero }, p).is_none());
        assert!(exact(Hvc { chroma: tiny, ..zero }, p).is_none());
        eprintln!("NATIVE LOCAL ESTIMATE EXACT LATTICE, SUBNORMAL HUE SEAM AND ALIAS EXECUTED");
    }
    #[test]
    fn native_local_chroma_boundary_rational_halfspace_actual_source_foil() {
        let h = Hvc { hue: Some(0.), value: 1., chroma: 12. };
        let result = reduce_chroma(h).unwrap();
        assert_eq!(result.original.exact_source, lookup_notation("10RP 1/12"));
        assert!(!result.original.in_gamut);
        assert!(result.mapped.in_gamut);
        assert!(result.mapped.exact_source.is_none());
        assert_eq!(result.mapped.hvc.hue, Some(0.));
        assert_eq!(result.mapped.hvc.value, 1.);
        // Independently solved from the actual C6/C8 xy endpoints and the
        // Bradford/sRGB matrices in a separate NumPy numerical calculation.
        assert!((result.mapped.hvc.chroma - 6.675176181358777).abs() < 1e-7);
        assert!(result.mapped.srgb_linear[1].abs() < 1e-8);
        let foil = forward(Hvc { chroma: result.mapped.hvc.chroma + 0.001, ..h }).unwrap();
        assert!(!foil.in_gamut && foil.srgb_linear[1] < 0.);
        let legal = Hvc { chroma: 4., ..h };
        let direct = reduce_chroma(legal).unwrap();
        assert_eq!(direct.removed, 0.);
        assert_eq!(direct.original, direct.mapped);
    }
    #[test]
    fn native_local_estimate_independent_triangle_and_inverse_holdouts() {
        let v = 5.;
        // h=5.625 (u=.25), c=4.5 (v=.25): shared diagonal.
        // Actual endpoints 5R 5/4 and 7.5R 5/6, not nearest sample.
        let e = forward(Hvc { hue: Some(5.625), value: v, chroma: 4.5 }).unwrap();
        let a = source_metrics(lookup_notation("5R 5/4").unwrap()).unwrap();
        let b = source_metrics(lookup_notation("7.5R 5/6").unwrap()).unwrap();
        for i in 0..2 {
            assert!((e.xy_y[i] - (0.75 * a.illuminant_c_xy[i] + 0.25 * b.illuminant_c_xy[i])).abs() < 1e-12)
        }
        assert!(e.exact_source.is_none());
        for hue in [0.3, 5.625, 18.1, 44.2, 72.9, 99.2] {
            for v in [1.4, 4.5, 8.2] {
                for c in [0.6, 2.7, 4.5] {
                    let h = Hvc { hue: Some(hue), value: v, chroma: c };
                    if (hue == 18.1 && v == 1.4 || hue == 72.9 && v == 8.2) && c > 2. {
                        assert!(forward(h).is_none());
                        continue;
                    }
                    let e = forward(h).unwrap();
                    let r = inverse(e.xy_y).unwrap();
                    assert!(same(e.hvc, r.hvc), "{h:?} {r:?}");
                }
            }
        }
        assert_eq!(forward(Hvc { hue: Some(100.), value: 5., chroma: 4. }).unwrap().hvc.hue, Some(0.));
        assert!(forward(Hvc { hue: Some(5.), value: 0.5, chroma: 2. }).is_none());
        assert!(forward(Hvc { hue: Some(5.), value: 9.5, chroma: 2. }).is_none());
        // This hue/value radial source is much shorter than C38.
        assert!(forward(Hvc { hue: Some(5.), value: 1., chroma: 38. }).is_none());
        assert!(inverse([0.99, 0.005, 19.27575]).is_none());
        assert!(inverse([C.0, C.1, 99.]).is_none());
    }
}
