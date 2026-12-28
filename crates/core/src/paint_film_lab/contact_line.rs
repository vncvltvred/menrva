//! Fixed-volume spherical-cap geometry, not evaporation kinetics or a
//! wetting law: pinned, constant-angle and prescribed stick/slide paths.
use std::fmt;

pub const MIN_ANGLE_TENTHS: u32 = 10;
pub const MAX_ANGLE_TENTHS: u32 = 1500;
pub const VOLUME_SCALE: u32 = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    AngleRange,
    RecedingOrder,
    Volume,
    Numerical,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::AngleRange => "Both authored contact angles must be within 1–150 degrees", // i18n: literal — localized by the view.
            Self::RecedingOrder => "Receding contact angle must not exceed the initial angle", // i18n: literal — localized by the view.
            Self::Volume => "Remaining volume fraction must be within zero and one", // i18n: literal — localized by the view.
            Self::Numerical => "Normalized spherical-cap volume check failed", // i18n: literal — localized by the view.
        })
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    /// Authored angles through liquid, in tenths of degrees.
    pub initial_angle: u32,
    pub receding_angle: u32,
    /// Remaining volume as millionths of initial volume, not time.
    pub remaining: u32,
}
impl Default for Input {
    fn default() -> Self {
        Self { initial_angle: 1200, receding_angle: 600, remaining: 125_000 }
    }
}
impl Input {
    fn validate(self) -> Result<(), Error> {
        if !(MIN_ANGLE_TENTHS..=MAX_ANGLE_TENTHS).contains(&self.initial_angle)
            || !(MIN_ANGLE_TENTHS..=MAX_ANGLE_TENTHS).contains(&self.receding_angle)
        {
            return Err(Error::AngleRange);
        }
        if self.receding_angle > self.initial_angle {
            return Err(Error::RecedingOrder);
        }
        if self.remaining > VOLUME_SCALE {
            return Err(Error::Volume);
        }
        Ok(())
    }
}
/// h/a = tan(theta/2), with a the contact radius. This representation
/// avoids cancellation from (1-cos(theta)) at a very shallow pinned cap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cap {
    radius: f64,
    half_tan: f64,
}
impl Cap {
    fn from_angle(radius: f64, tenths: u32) -> Self {
        Self { radius, half_tan: (f64::from(tenths) / 20.).to_radians().tan() }
    }
    pub fn radius(self) -> f64 {
        self.radius
    }
    pub fn height(self) -> f64 {
        self.radius * self.half_tan
    }
    fn angle_rad(self) -> f64 {
        2. * self.half_tan.atan()
    }
    pub fn angle_degrees(self) -> f64 {
        self.angle_rad().to_degrees()
    }
    /// V/(pi/6), in lengths normalized by initial contact radius.
    fn scaled_volume(self) -> f64 {
        self.radius.powi(3) * w(self.half_tan)
    }
    pub fn volume_fraction(self, initial: Self) -> f64 {
        self.scaled_volume() / initial.scaled_volume()
    }
    /// Contact area relative to the initial contact disk (radius=1).
    pub fn contact_area_fraction(self) -> f64 {
        self.radius * self.radius
    }
    /// Free spherical surface area relative to the initial free surface.
    /// S=pi(a²+h²), not the wetted projected disk or the evaporation rate.
    pub fn free_surface_area_fraction(self, initial: Self) -> f64 {
        (self.radius.powi(2) + self.height().powi(2)) / (initial.radius.powi(2) + initial.height().powi(2))
    }
    pub fn max_half_width(self) -> f64 {
        if self.half_tan <= 1. { self.radius } else { self.radius / self.angle_rad().sin() }
    }
    /// Actual circle arc relative to the substrate and symmetry axis.
    /// u spans left contact point to right contact point, including
    /// overhangs for theta>90°. It is not a single-valued height field.
    pub fn section(self, u: f64) -> Option<[f64; 2]> {
        if !u.is_finite() || !(-1.0..=1.0).contains(&u) {
            return None;
        }
        if u == -1. || u == 1. {
            return Some([self.radius * u, 0.]);
        }
        if u == 0. {
            return Some([0., self.height()]);
        }
        let theta = self.angle_rad();
        let phi = theta * u;
        let curvature_r = self.radius / theta.sin();
        // cos(phi)-cos(theta) uses a product of sines, stable at small
        // angles rather than subtracting two nearly equal cosines.
        Some([curvature_r * phi.sin(), 2. * curvature_r * ((theta + phi) / 2.).sin() * ((theta - phi) / 2.).sin()])
    }
}
fn w(t: f64) -> f64 {
    t * (3. + t * t)
}
fn pinned(initial: Cap, v: f64) -> Cap {
    if v == 1. {
        return initial;
    }
    let target = w(initial.half_tan) * v;
    // t^3+3t=2*sinh(3u) for t=2*sinh(u), monotone t>=0.
    let t = 2. * ((target / 2.).asinh() / 3.).sinh();
    Cap { radius: 1., half_tan: t }
}
fn sliding(source: Cap, v_from_source: f64) -> Cap {
    Cap { radius: source.radius * v_from_source.cbrt(), half_tan: source.half_tan }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Pinned,
    Sliding,
    Threshold,
    NoLiquid,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub phase: Phase,
    /// Absent at exactly zero prescribed liquid volume. A vanished
    /// cap has no modeled contact angle, footprint or stain.
    pub cap: Option<Cap>,
}
impl Row {
    fn wet(phase: Phase, cap: Cap) -> Self {
        Self { phase, cap: Some(cap) }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Comparison {
    pub input: Input,
    pub initial: Cap,
    /// Remaining volume at the declared single pinned→sliding switch.
    /// Geometric result, not a measured threshold or predicted switch time.
    pub transition_fraction: f64,
    /// Constant-radius, constant-initial-angle and prescribed switch.
    pub rows: [Row; 3],
}
/// Compare geometries at equal remaining volume, not equal elapsed time.
/// Stauber et al., DOI 10.1017/jfm.2014.94 eq.2.1, half-angle form.
/// No physical reference radius, fluid, measured angle, surface tension,
/// gravity calculation or contact-line kinetic law.
pub fn compare(input: Input) -> Result<Comparison, Error> {
    input.validate()?;
    let initial = Cap::from_angle(1., input.initial_angle);
    let threshold = Cap::from_angle(1., input.receding_angle);
    let transition_fraction = threshold.volume_fraction(initial);
    let v = f64::from(input.remaining) / f64::from(VOLUME_SCALE);
    let rows = if input.remaining == 0 {
        [Row { phase: Phase::NoLiquid, cap: None }; 3]
    } else {
        let constant_radius = pinned(initial, v);
        let constant_angle = sliding(initial, v);
        let switched = if input.initial_angle == input.receding_angle {
            // No initial pinned interval; same exact CA branch as row B.
            Row::wet(Phase::Sliding, constant_angle)
        } else if v == transition_fraction {
            Row::wet(Phase::Threshold, threshold)
        } else if v > transition_fraction {
            Row::wet(Phase::Pinned, constant_radius)
        } else {
            Row::wet(Phase::Sliding, sliding(threshold, v / transition_fraction))
        };
        [Row::wet(Phase::Pinned, constant_radius), Row::wet(Phase::Sliding, constant_angle), switched]
    };
    if !transition_fraction.is_finite()
        || !(0. < transition_fraction && transition_fraction <= 1.)
        || rows.iter().filter_map(|r| r.cap).any(|g| {
            let recovered = g.volume_fraction(initial);
            !recovered.is_finite()
                || g.radius() <= 0.
                || g.height() <= 0.
                || (recovered - v).abs() > 256. * f64::EPSILON * v
        })
    {
        return Err(Error::Numerical);
    }
    Ok(Comparison { input, initial, transition_fraction, rows })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(x: f64, expected: f64) {
        assert!((x - expected).abs() <= 2e-12 * expected.abs().max(1.), "{x} != {expected}");
    }
    #[test]
    fn contact_line_common_volume_threshold_branches_and_overhang() {
        let c = compare(Input::default()).unwrap();
        near(c.transition_fraction, 5. / 27.);
        near(c.initial.height(), 3f64.sqrt());
        assert_eq!(c.rows.map(|r| r.phase), [Phase::Pinned, Phase::Sliding, Phase::Sliding]);
        let [a, b, s] = c.rows.map(|r| r.cap.unwrap());
        near(a.radius(), 1.);
        near(b.radius(), 0.5);
        near(b.height(), 3f64.sqrt() / 2.);
        near(b.contact_area_fraction(), 0.25);
        near(b.free_surface_area_fraction(c.initial), 0.25);
        near(s.radius(), (27.0f64 / 40.).cbrt());
        near(s.angle_degrees(), 60.);
        for g in [a, b, s] {
            near(g.volume_fraction(c.initial), 0.125);
        }
        // Initial 120-degree cap overhang: at phi=90 degrees, x exceeds
        // the actual unit contact radius. The contact endpoints stay exact.
        assert_eq!(c.initial.section(-1.), Some([-1., 0.]));
        assert_eq!(c.initial.section(1.), Some([1., 0.]));
        near(c.initial.section(0.75).unwrap()[0], 2. / 3f64.sqrt());
        near(c.initial.section(0.75).unwrap()[1], 1. / 3f64.sqrt());
        assert!(c.initial.max_half_width() > c.initial.radius());
        assert!(c.initial.section(f64::NAN).is_none());
        assert!(c.initial.section(1.01).is_none());
        let pinned_side = compare(Input { remaining: 185_186, ..c.input }).unwrap();
        let sliding_side = compare(Input { remaining: 185_185, ..c.input }).unwrap();
        assert_eq!(pinned_side.rows[2].phase, Phase::Pinned);
        assert_eq!(sliding_side.rows[2].phase, Phase::Sliding);
        assert_eq!(pinned_side.rows[2], pinned_side.rows[0]);
        assert!(sliding_side.rows[2].cap.unwrap().radius() < 1.);
        near(sliding_side.rows[2].cap.unwrap().angle_degrees(), 60.);
    }
    #[test]
    fn contact_line_dry_angle_undefined_validity_gates_and_shallow_volume() {
        let input = Input::default();
        let dry = compare(Input { remaining: 0, ..input }).unwrap();
        assert_eq!(dry.rows, [Row { phase: Phase::NoLiquid, cap: None }; 3]);
        assert_eq!(compare(Input { remaining: 0, initial_angle: 0, ..input }), Err(Error::AngleRange));
        assert_eq!(compare(Input { receding_angle: 1300, ..input }), Err(Error::RecedingOrder));
        assert_eq!(compare(Input { remaining: VOLUME_SCALE + 1, ..input }), Err(Error::Volume));
        for angle in [MIN_ANGLE_TENTHS, 900, MAX_ANGLE_TENTHS] {
            for fraction in [1, 125_000, VOLUME_SCALE] {
                let c = compare(Input { initial_angle: angle, receding_angle: angle, remaining: fraction }).unwrap();
                assert_eq!(c.transition_fraction, 1.);
                assert_eq!(c.rows[1], c.rows[2]);
                let wet = c.rows[0].cap.unwrap();
                assert!(wet.height() > 0.);
                assert!(wet.section(0.5).unwrap()[1] > 0.);
                let v = f64::from(fraction) / f64::from(VOLUME_SCALE);
                near(wet.volume_fraction(c.initial), v);
                near(c.rows[1].cap.unwrap().volume_fraction(c.initial), v);
            }
        }
    }
}
