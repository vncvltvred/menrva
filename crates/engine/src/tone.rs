//! Tone tables for adjustments: a curve through points (a natural cubic spline) and a gradient
//! between colour stops, each baked into 256 entries.

/// A curve through `points` (x and y in 0..1, any order): a natural cubic spline through them,
/// held flat beyond the first and last, baked into 256 entries 0..255. With fewer than two points,
/// the straight line from (0, 0) to (1, 1).
pub fn curve_table(points: &[(f32, f32)]) -> [u8; 256] {
    let mut pts: Vec<(f32, f32)> = points.iter().copied().filter(|(x, y)| x.is_finite() && y.is_finite()).collect();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    pts.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-6);
    if pts.len() < 2 {
        pts = vec![(0.0, 0.0), (1.0, 1.0)];
    }
    let second = natural_second_derivatives(&pts);
    std::array::from_fn(|i| {
        let x = i as f32 / 255.0;
        let y = spline_at(&pts, &second, x);
        (y.clamp(0.0, 1.0) * 255.0).round() as u8
    })
}

/// The second derivatives at the points of the natural cubic spline through them (zero at both
/// ends), by the tridiagonal system's sweep.
fn natural_second_derivatives(pts: &[(f32, f32)]) -> Vec<f32> {
    let n = pts.len();
    let mut m = vec![0.0f32; n];
    if n < 3 {
        return m;
    }
    let mut up = vec![0.0f32; n];
    for i in 1..n - 1 {
        let (Some(&(x0, y0)), Some(&(x1, y1)), Some(&(x2, y2))) = (pts.get(i - 1), pts.get(i), pts.get(i + 1)) else {
            continue;
        };
        let sig = (x1 - x0) / (x2 - x0);
        let p = sig * m.get(i - 1).copied().unwrap_or(0.0) + 2.0;
        if let Some(v) = m.get_mut(i) {
            *v = (sig - 1.0) / p;
        }
        let slope = (y2 - y1) / (x2 - x1) - (y1 - y0) / (x1 - x0);
        let prev = up.get(i - 1).copied().unwrap_or(0.0);
        if let Some(u) = up.get_mut(i) {
            *u = (6.0 * slope / (x2 - x0) - sig * prev) / p;
        }
    }
    // back substitution, the last second derivative zero
    let mut second = vec![0.0f32; n];
    for i in (1..n - 1).rev() {
        let next = second.get(i + 1).copied().unwrap_or(0.0);
        let value = m.get(i).copied().unwrap_or(0.0) * next + up.get(i).copied().unwrap_or(0.0);
        if let Some(s) = second.get_mut(i) {
            *s = value;
        }
    }
    second
}

/// The spline through `pts` (with second derivatives `second`) at `x`, flat beyond its ends.
fn spline_at(pts: &[(f32, f32)], second: &[f32], x: f32) -> f32 {
    let (Some(&(first_x, first_y)), Some(&(last_x, last_y))) = (pts.first(), pts.last()) else { return x };
    if x <= first_x {
        return first_y;
    }
    if x >= last_x {
        return last_y;
    }
    let hi = pts.iter().position(|p| p.0 >= x).unwrap_or(pts.len() - 1).max(1);
    let lo = hi - 1;
    let (Some(&(x0, y0)), Some(&(x1, y1))) = (pts.get(lo), pts.get(hi)) else { return x };
    let (m0, m1) = (second.get(lo).copied().unwrap_or(0.0), second.get(hi).copied().unwrap_or(0.0));
    let h = x1 - x0;
    let a = (x1 - x) / h;
    let b = (x - x0) / h;
    a * y0 + b * y1 + ((a * a * a - a) * m0 + (b * b * b - b) * m1) * h * h / 6.0
}

/// A gradient between colour `stops` (position 0..1 and RGB 0..1, any order), baked into 256 RGB
/// entries, held at the end colours beyond the first and last stop. Black to white without stops.
pub fn gradient_table(stops: &[(f32, [f32; 3])]) -> [[u8; 3]; 256] {
    let mut s: Vec<(f32, [f32; 3])> = stops.iter().copied().filter(|(p, _)| p.is_finite()).collect();
    s.sort_by(|a, b| a.0.total_cmp(&b.0));
    if s.is_empty() {
        s = vec![(0.0, [0.0; 3]), (1.0, [1.0; 3])];
    }
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    std::array::from_fn(|i| {
        let x = i as f32 / 255.0;
        let next = s.iter().position(|st| st.0 >= x);
        let colour = match next {
            Some(0) | None => s.get(if next.is_none() { s.len() - 1 } else { 0 }).map_or([0.0; 3], |st| st.1),
            Some(k) => {
                let (Some(a), Some(b)) = (s.get(k - 1), s.get(k)) else { return [0; 3] };
                let t = if b.0 > a.0 { (x - a.0) / (b.0 - a.0) } else { 0.0 };
                [0, 1, 2]
                    .map(|c| a.1.get(c).copied().unwrap_or(0.0) * (1.0 - t) + b.1.get(c).copied().unwrap_or(0.0) * t)
            }
        };
        colour.map(byte)
    })
}

/// Opt-in interpolation of opaque RGB gradient stops. RGB numbers are
/// unchanged at the stops. P3 and sRGB share the same transfer curve;
/// their OKLab paths differ by primaries. A different ICC profile is not
/// inferred from numbers alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GradientInterpolation {
    #[default]
    Encoded,
    Linear,
    OklabSrgb,
    OklabP3,
}
impl GradientInterpolation {
    pub const fn code(self) -> u32 {
        match self {
            Self::Encoded => 0,
            Self::Linear => 1,
            Self::OklabSrgb => 2,
            Self::OklabP3 => 3,
        }
    }
    pub const fn from_code(code: u32) -> Self {
        match code {
            1 => Self::Linear,
            2 => Self::OklabSrgb,
            3 => Self::OklabP3,
            _ => Self::Encoded,
        }
    }
    pub fn from_table(values: Option<&[f32]>) -> Self {
        match values {
            Some([1.]) => Self::Linear,
            Some([2.]) => Self::OklabSrgb,
            Some([3.]) => Self::OklabP3,
            _ => Self::Encoded,
        }
    }
}
// Same OKLab transforms as the existing core colour-model picker.
// Extended linear sRGB is intentional for P3; never clip the
// intermediate conversion or the interpolated Lab coordinates.
fn linear_to_lab([r, g, b]: [f32; 3]) -> [f32; 3] {
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}
fn lab_to_linear([l, a, b]: [f32; 3]) -> [f32; 3] {
    let (l, m, s) = (
        (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3),
        (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3),
        (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3),
    );
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}
/// Interpolate a pair in its explicit numerical RGB basis. OKLab is
/// rectangular, not OKLCH or pigment mixing. Out-of-gamut result channels
/// are clipped only at final output; this is not a CSS gamut-map claim.
pub fn gradient_mix(a: [f32; 3], b: [f32; 3], t: f32, mode: GradientInterpolation) -> [f32; 3] {
    use crate::profile::{Profile, apply, decode, encode};
    if t <= 0. {
        return a;
    }
    if t >= 1. {
        return b;
    }
    let lerp =
        |[ax, ay, az]: [f32; 3], [bx, by, bz]: [f32; 3]| [ax + (bx - ax) * t, ay + (by - ay) * t, az + (bz - az) * t];
    if mode == GradientInterpolation::Encoded {
        return lerp(a, b);
    }
    let a = a.map(|v| decode(v.clamp(0., 1.)));
    let b = b.map(|v| decode(v.clamp(0., 1.)));
    let linear = match mode {
        GradientInterpolation::Linear => lerp(a, b),
        GradientInterpolation::OklabSrgb => lab_to_linear(lerp(linear_to_lab(a), linear_to_lab(b))),
        GradientInterpolation::OklabP3 => {
            let f = Profile::DisplayP3.matrix_to(Profile::Srgb);
            let v = lab_to_linear(lerp(linear_to_lab(apply(f, a)), linear_to_lab(apply(f, b))));
            apply(Profile::Srgb.matrix_to(Profile::DisplayP3), v)
        }
        GradientInterpolation::Encoded => lerp(a, b),
    };
    linear.map(|v| encode(v.clamp(0., 1.)))
}
/// Both destructive and layer filter paths use this same nonlegacy
/// 256-entry table. The original encoded path remains byte-identical.
pub fn gradient_table_with(stops: &[(f32, [f32; 3])], mode: GradientInterpolation) -> [[u8; 3]; 256] {
    if mode == GradientInterpolation::Encoded {
        return gradient_table(stops);
    }
    let mut s: Vec<_> =
        stops.iter().copied().filter(|(p, c)| p.is_finite() && c.iter().all(|v| v.is_finite())).collect();
    s.sort_by(|a, b| a.0.total_cmp(&b.0));
    let black = (0., [0.; 3]);
    let white = [(1., [1.; 3])];
    let (first, rest) = s.split_first().unwrap_or((&black, &white));
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    std::array::from_fn(|i| {
        let x = i as f32 / 255.;
        if x <= first.0 {
            return first.1.map(byte);
        }
        let mut a = first;
        for b in rest {
            // First stop at or above x wins ties. The preceding
            // stop is strictly below x, even with repeated positions.
            if b.0 >= x {
                return gradient_mix(a.1, b.1, (x - a.0) / (b.0 - a.0), mode).map(byte);
            }
            a = b;
        }
        a.1.map(byte)
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_straight_curve_leaves_tones_alone_and_points_bend_it() {
        let straight = curve_table(&[]);
        assert_eq!(straight[0], 0);
        assert_eq!(straight[128], 128);
        assert_eq!(straight[255], 255);
        // through (0.5, 0.75): the midtones lift, the ends stay
        let lifted = curve_table(&[(0.0, 0.0), (0.5, 0.75), (1.0, 1.0)]);
        assert_eq!(lifted[0], 0);
        assert!((i32::from(lifted[128]) - 191).abs() <= 2, "{}", lifted[128]);
        assert_eq!(lifted[255], 255);
        assert!(lifted[64] > 64 && lifted[192] > 192);
        // held flat beyond its ends
        let short = curve_table(&[(0.25, 0.1), (0.75, 0.9)]);
        assert_eq!(short[0], short[60]);
        assert_eq!(short[255], 230);
    }

    #[test]
    fn gradient_interpolation_analytic_midpoints_endpoints_and_legacy_table() {
        use GradientInterpolation::*;
        let stops = [(0., [0.; 3]), (1., [1.; 3])];
        let byte = |v: f32| (v * 255.).round() as u8;
        assert_eq!(gradient_mix([0.; 3], [1.; 3], 0.5, Encoded).map(byte), [128; 3]);
        assert_eq!(gradient_mix([0.; 3], [1.; 3], 0.5, Linear).map(byte), [188; 3]);
        assert_eq!(gradient_mix([0.; 3], [1.; 3], 0.5, OklabSrgb).map(byte), [99; 3]);
        assert_eq!(gradient_mix([0.; 3], [1.; 3], 0.5, OklabP3).map(byte), [99; 3]);
        let a = [0.12, 0.82, 0.06];
        let b = [0.94, 0.11, 0.63];
        for mode in [Encoded, Linear, OklabSrgb, OklabP3] {
            assert_eq!(gradient_mix(a, b, 0., mode), a);
            assert_eq!(gradient_mix(a, b, 1., mode), b);
            let m = gradient_mix(a, b, 0.5, mode);
            assert!(m.iter().all(|v| (0.0..=1.0).contains(v)));
            let t = gradient_table_with(&stops, mode);
            assert_eq!(t[0], [0; 3]);
            assert_eq!(t[255], [255; 3]);
            if mode == Encoded {
                assert_eq!(t, gradient_table(&stops));
            }
        }
        assert_ne!(gradient_mix(a, b, 0.5, OklabSrgb).map(byte), gradient_mix(a, b, 0.5, OklabP3).map(byte));
        assert_eq!(GradientInterpolation::from_table(Some(&[1., 2.])), Encoded);
        assert_eq!(GradientInterpolation::from_table(Some(&[2.5])), Encoded);
        // Keep held endpoints and duplicate ordering, including a boundary
        // falling exactly on the first stop of a hard edge.
        let hard = [(0.4, [1., 0., 0.]), (0.4, [0., 0., 1.]), (0.6, [0., 1., 0.])];
        for mode in [Linear, OklabSrgb, OklabP3] {
            let t = gradient_table_with(&hard, mode);
            assert_eq!(t[0], [255, 0, 0]);
            assert_eq!(t[102], [255, 0, 0]);
            assert!(t[103][2] > t[103][0]);
            assert_eq!(t[255], [0, 255, 0]);
        }
    }

    #[test]
    fn a_gradient_runs_between_its_stops() {
        let g = gradient_table(&[(1.0, [1.0, 1.0, 0.0]), (0.0, [0.0, 0.0, 1.0])]);
        assert_eq!(g[0], [0, 0, 255]);
        assert_eq!(g[255], [255, 255, 0]);
        assert_eq!(g[128], [128, 128, 127]);
        assert_eq!(gradient_table(&[])[255], [255, 255, 255]);
    }
}
