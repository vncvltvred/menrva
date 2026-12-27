//! Checked geometry for either handedness of a viewport similarity.
//!
//! This is not a live mirror switch: the painting, stylus and cursor owners must agree on
//! directional and chirality semantics before a reflected view can be exposed.

use crate::geom::{Affine, Vec2};

/// A finite, invertible uniform similarity, with its checked inverse retained.
#[derive(Clone, Copy, Debug)]
pub struct SignedMap {
    map: Affine,
    back: Affine,
}

impl SignedMap {
    /// Admit either handedness, allowing the roundoff of composed f32 similarities, but not
    /// shear, anisotropic scaling, or maps outside the engine's usable f32 inverse range.
    pub fn checked(map: Affine) -> Option<Self> {
        let back = map.inverse()?;
        if !Self::is_similarity(map) || !Self::is_similarity(back) || !back.inverse()?.is_finite() {
            return None;
        }
        Some(Self { map, back })
    }

    fn is_similarity(m: Affine) -> bool {
        let det = m.determinant();
        if !m.is_finite() || !det.is_finite() || det == 0.0 {
            return false;
        }
        let h = f64::from(det.signum());
        let tolerance = 32.0 * f64::from(f32::EPSILON) * f64::from(det.abs().sqrt());
        // Compare both columns without squaring or subtracting large f32 coefficients.
        (f64::from(m.a) - h * f64::from(m.d)).abs() <= tolerance
            && (f64::from(m.b) + h * f64::from(m.c)).abs() <= tolerance
    }

    /// The checked coefficients for the parent viewport owner.
    pub(super) fn affine(self) -> Affine {
        self.map
    }

    /// The checked mapping in the opposite direction; its parity is unchanged.
    pub fn inverse(self) -> Self {
        Self { map: self.back, back: self.map }
    }

    /// Compose a reflection about the canvas-local line x = x. Points on that line stay fixed
    /// on screen; the displayed down axis and its rotation are unchanged.
    pub fn mirrored_x(self, x: f32) -> Option<Self> {
        if !x.is_finite() {
            return None;
        }
        let m = self.map;
        // Avoid intermediate f32 overflow in 2*x even when the reflected translation fits.
        let offset = 2.0 * f64::from(x);
        let e = f64::from(m.e) + offset * f64::from(m.a);
        let f = f64::from(m.f) + offset * f64::from(m.b);
        if e.abs() > f64::from(f32::MAX) || f.abs() > f64::from(f32::MAX) {
            return None;
        }
        Self::checked(Affine { a: -m.a, b: -m.b, e: e as f32, f: f as f32, ..m })
    }

    /// +1 for orientation-preserving maps, -1 for orientation-reversing maps.
    pub fn handedness(self) -> f32 {
        self.map.determinant().signum()
    }

    /// Displayed clockwise rotation measured using the unchanged down axis of the canvas.
    pub fn rotation(self) -> f32 {
        (-self.map.c).atan2(self.map.d)
    }

    /// Transport a point including translation; refuse nonfinite engine-space results.
    pub fn point(self, p: Vec2) -> Option<Vec2> {
        if !p.is_finite() {
            return None;
        }
        let q = self.map.apply(p);
        q.is_finite().then_some(q)
    }

    /// Transport a displacement by the linear part only, without applying the origin.
    pub fn vector(self, v: Vec2) -> Option<Vec2> {
        if !v.is_finite() {
            return None;
        }
        let m = self.map;
        let q = Vec2::new(m.a * v.x + m.c * v.y, m.b * v.x + m.d * v.y);
        q.is_finite().then_some(q)
    }

    /// Transport an absolute direction, radians clockwise from right (+x).
    pub fn heading(self, radians: f32) -> Option<f32> {
        if !radians.is_finite() {
            return None;
        }
        let (s, c) = radians.sin_cos();
        let v = self.vector(Vec2::new(c, s))?;
        (v != Vec2::ZERO).then(|| v.y.atan2(v.x))
    }

    /// Transport an absolute azimuth, radians clockwise from up (-y).
    pub fn azimuth(self, radians: f32) -> Option<f32> {
        if !radians.is_finite() {
            return None;
        }
        let (s, c) = radians.sin_cos();
        let v = self.vector(Vec2::new(s, -c))?;
        (v != Vec2::ZERO).then(|| v.x.atan2(-v.y))
    }

    /// Transport a signed angular increment, such as relative roll, not an absolute angle.
    pub fn angular_delta(self, radians: f32) -> Option<f32> {
        radians.is_finite().then_some(self.handedness() * radians)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{PI, TAU};

    fn near_vec(actual: Vec2, expected: Vec2, tolerance: f32) {
        assert!(actual.distance(expected) < tolerance, "{actual:?} != {expected:?}");
    }

    fn near_angle(actual: f32, expected: f32) {
        let error = (actual - expected + PI).rem_euclid(TAU) - PI;
        assert!(error.abs() < 2e-5, "{actual} != {expected} (wrapped error {error})");
    }

    fn fixture() -> SignedMap {
        SignedMap::checked(Affine { a: 3.0, b: 4.0, c: -4.0, d: 3.0, e: 101.0, f: -17.0 }).unwrap()
    }

    #[test]
    fn asymmetric_reflection_keeps_pivot_down_axis_and_signed_directions() {
        let a = fixture();
        let b = a.mirrored_x(7.0).unwrap();
        assert_eq!(b.map, Affine { a: -3.0, b: -4.0, c: -4.0, d: 3.0, e: 143.0, f: 39.0 });
        assert_eq!(b.mirrored_x(7.0).unwrap().map, a.map);
        assert_eq!(a.map.determinant(), 25.0);
        assert_eq!(b.map.determinant(), -25.0);
        assert_eq!(a.handedness(), 1.0);
        assert_eq!(b.handedness(), -1.0);
        assert_eq!(b.inverse().handedness(), -1.0);
        let turn = 4.0f32.atan2(3.0);
        near_angle(a.rotation(), turn);
        near_angle(b.rotation(), turn);
        for m in [a, b] {
            assert_eq!(m.point(Vec2::new(7.0, 11.0)).unwrap(), Vec2::new(78.0, 44.0));
            assert_eq!(m.vector(Vec2::new(0.0, 1.0)).unwrap(), Vec2::new(-4.0, 3.0));
        }
        assert_eq!(a.point(Vec2::new(9.0, 14.0)).unwrap(), Vec2::new(72.0, 61.0));
        assert_eq!(b.point(Vec2::new(9.0, 14.0)).unwrap(), Vec2::new(60.0, 45.0));
        assert_eq!(a.vector(Vec2::new(2.0, 3.0)).unwrap(), Vec2::new(-6.0, 17.0));
        assert_eq!(b.vector(Vec2::new(2.0, 3.0)).unwrap(), Vec2::new(-18.0, 1.0));
        near_angle(a.inverse().heading(0.0).unwrap(), -turn);
        near_angle(b.inverse().heading(0.0).unwrap(), turn - PI);
        near_angle(a.inverse().azimuth(0.0).unwrap(), -turn);
        near_angle(b.inverse().azimuth(0.0).unwrap(), turn);
        assert_eq!(a.angular_delta(0.25), Some(0.25));
        assert_eq!(b.angular_delta(0.25), Some(-0.25));
        assert_eq!(b.inverse().angular_delta(-0.25), Some(0.25));

        let u = Vec2::new(2.0, 3.0);
        let v = Vec2::new(-1.0, 4.0);
        let cross = u.cross(v);
        for m in [a, b] {
            let winding = m.vector(u).unwrap().cross(m.vector(v).unwrap());
            assert_eq!(winding, m.handedness() * 25.0 * cross);
            let other_origin = SignedMap::checked(Affine { e: -103.0, f: 57.0, ..m.map }).unwrap();
            assert_eq!(other_origin.vector(u), m.vector(u));
            assert_eq!(other_origin.heading(0.4), m.heading(0.4));
            assert_eq!(other_origin.azimuth(-0.4), m.azimuth(-0.4));
        }
    }

    #[test]
    fn signed_similarity_roundtrips_points_vectors_headings_and_azimuths() {
        for turn in [-3.0, -1.7, -0.4, 0.0, 0.65, 1.6, 3.12] {
            for zoom in [0.02, 0.17, 2.3, 64.0] {
                let normal = SignedMap::checked(
                    Affine::rotate(turn).then(Affine::scale(zoom)).then(Affine::translate(Vec2::new(101.0, -17.0))),
                )
                .unwrap();
                for reflected in [false, true] {
                    let m = if reflected { normal.mirrored_x(7.0).unwrap() } else { normal };
                    near_angle(m.rotation(), turn);
                    for p in [Vec2::ZERO, Vec2::new(7.0, 11.0), Vec2::new(9.0, 14.0), Vec2::new(-13.5, 8.25)] {
                        near_vec(m.inverse().point(m.point(p).unwrap()).unwrap(), p, 0.002);
                        near_vec(m.point(m.inverse().point(p).unwrap()).unwrap(), p, 0.002);
                        near_vec(m.inverse().vector(m.vector(p).unwrap()).unwrap(), p, 0.002);
                        near_vec(m.vector(m.inverse().vector(p).unwrap()).unwrap(), p, 0.002);
                        let reflected_p = if reflected { Vec2::new(14.0 - p.x, p.y) } else { p };
                        near_vec(m.point(p).unwrap(), normal.point(reflected_p).unwrap(), 0.002);
                    }
                    for angle in [-3.1, -1.1, 0.0, 0.4, 1.6, 3.0] {
                        let heading = m.heading(angle).unwrap();
                        let azimuth = m.azimuth(angle).unwrap();
                        near_angle(heading, turn + if reflected { PI - angle } else { angle });
                        near_angle(azimuth, turn + if reflected { -angle } else { angle });
                        near_angle(m.inverse().heading(heading).unwrap(), angle);
                        near_angle(m.inverse().azimuth(azimuth).unwrap(), angle);
                        near_angle(m.heading(m.inverse().heading(angle).unwrap()).unwrap(), angle);
                        near_angle(m.azimuth(m.inverse().azimuth(angle).unwrap()).unwrap(), angle);
                    }
                }
            }
        }
    }

    #[test]
    fn signed_map_refuses_invalid_matrices_inputs_and_overflow() {
        for bad in [
            Affine::scale(0.0),
            Affine::scale(1e-9), // determinant below engine inverse limit
            Affine::scale(1e20), // f32 determinant overflow
            Affine::scale(1e7),  // inverse determinant below engine inverse limit
            Affine { c: 0.125, ..Affine::IDENTITY },
            Affine { d: -1.125, ..Affine::IDENTITY },
            Affine { b: f32::NAN, ..Affine::IDENTITY },
            Affine { e: f32::INFINITY, ..Affine::IDENTITY },
            Affine { e: f32::MAX, ..Affine::scale(0.02) }, // inverse translation overflow
        ] {
            assert!(SignedMap::checked(bad).is_none(), "admitted {bad:?}");
        }
        let m = SignedMap::checked(Affine::scale(2.0)).unwrap();
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(m.mirrored_x(bad).is_none());
            assert!(m.heading(bad).is_none());
            assert!(m.azimuth(bad).is_none());
            assert!(m.angular_delta(bad).is_none());
            assert!(m.point(Vec2::new(bad, 0.0)).is_none());
            assert!(m.vector(Vec2::new(0.0, bad)).is_none());
        }
        assert!(m.mirrored_x(f32::MAX).is_none());
        assert!(m.mirrored_x(-f32::MAX).is_none());
        assert!(m.point(Vec2::new(f32::MAX, 0.0)).is_none());
        assert!(m.vector(Vec2::new(0.0, f32::MAX)).is_none());
        assert_eq!(m.vector(Vec2::ZERO), Some(Vec2::ZERO));

        // 2*x by itself is too large for f32, but the full scaled offset and the inverse
        // translation are representable; don't reject only because of the intermediate.
        let x = f32::MAX * 0.6;
        let small = SignedMap::checked(Affine { e: -0.25 * x, ..Affine::scale(0.25) }).unwrap();
        assert!(small.mirrored_x(x).is_some());
    }
}
