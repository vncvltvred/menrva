//! Ideal smooth lossless dielectric boundary plus an independent
//! hypothetical, completely depolarized escaped-return budget. The
//! latter is not an optical stack, physical paint or camera model.
pub const MAX_INCIDENCE: f64 = 89.9;
pub const PROFILE_SAMPLES: usize = 181;
const EPS: f64 = 2e-12;

#[cfg(test)]
std::thread_local! {
    // Admitted analytical index pair, atan/Brewster and asin/critical evaluations.
    static ANALYTICAL_ANGLE_WORK: std::cell::Cell<[usize; 3]> = const { std::cell::Cell::new([0; 3]) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Index,
    Incidence,
    Analyzer,
    ReturnShare,
    Numerical,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Incident {
    #[default]
    Unpolarized,
    S,
    P,
}
impl Incident {
    pub const ALL: [Self; 3] = [Self::Unpolarized, Self::S, Self::P];
    fn s_weight(self) -> f64 {
        match self {
            Self::Unpolarized => 0.5,
            Self::S => 1.,
            Self::P => 0.,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Input {
    /// Degrees from the normal, strictly below grazing.
    pub incidence: f64,
    pub incident: Incident,
    /// Fraction of the first-pass transmitted incident power assigned
    /// to an already-escaped, fully depolarized hypothetical return.
    pub escaped_share: f64,
    /// Axis from reflected s toward reflected p; period 180 degrees.
    pub analyzer: f64,
}
impl Default for Input {
    fn default() -> Self {
        Self { incidence: 35., incident: Incident::Unpolarized, escaped_share: 0.5, analyzer: 0. }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Angles {
    /// No distinguished Brewster angle for identical indices.
    pub brewster: Option<f64>,
    /// Only when n1>n2. May lie above the admitted incidence range.
    pub critical: Option<f64>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Boundary {
    /// Specular reflected and forward transmitted power fractions for
    /// pure s, and independently for pure p; not field amplitudes.
    pub reflected: [f64; 2],
    pub transmitted: [f64; 2],
    pub refraction: Option<f64>,
    /// Critical limit or greater; no propagating normal transmitted power.
    pub critical_or_beyond: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Observation {
    pub boundary: Boundary,
    /// Already weighted by the selected incident polarization.
    pub specular: [f64; 2],
    pub transmitted: f64,
    /// Independent ideal fully depolarized escaped return, never added
    /// to the separate normal-interface backing experiment.
    pub escaped_return: f64,
    pub unreturned: f64,
    pub returned: f64,
    /// Separate orthogonal ideal analyzer readings; not simultaneous
    /// physical detectors or a calibrated camera exposure.
    pub analyzer_pair: [f64; 2],
    /// Degree of linear polarization of this incoherent virtual return;
    /// undefined when no light returns. No circular or phase component.
    pub linear_polarization: Option<f64>,
}

fn bounded(x: f64, low: f64, high: f64) -> bool {
    x.is_finite() && (low..=high).contains(&x)
}
fn valid_indices([n1, n2]: [f64; 2]) -> bool {
    bounded(n1, 1., 4.) && bounded(n2, 1., 4.)
}
pub fn angles([n1, n2]: [f64; 2]) -> Result<Angles, Error> {
    if !valid_indices([n1, n2]) {
        return Err(Error::Index);
    }
    #[cfg(test)]
    ANALYTICAL_ANGLE_WORK.with(|work| {
        let [pairs, brewster, critical] = work.get();
        work.set([pairs + 1, brewster + usize::from(n1 != n2), critical + usize::from(n1 > n2)]);
    });
    Ok(Angles {
        brewster: (n1 != n2).then(|| (n2 / n1).atan().to_degrees()),
        critical: (n1 > n2).then(|| (n2 / n1).asin().to_degrees()),
    })
}

pub fn boundary(indices: [f64; 2], incidence: f64) -> Result<Boundary, Error> {
    let special = angles(indices)?;
    boundary_at(indices, incidence, special)
}

/// The analytical angles have already been admitted for this exact pair.
/// The same numerical boundary kernel is used for independent point
/// observations and every unchanged sample of the illustrative profile.
fn boundary_at([n1, n2]: [f64; 2], incidence: f64, special: Angles) -> Result<Boundary, Error> {
    if !bounded(incidence, 0., MAX_INCIDENCE) {
        return Err(Error::Incidence);
    }
    let critical_or_beyond = special.critical.is_some_and(|c| incidence >= c);
    let (reflected, refraction) = if n1 == n2 {
        ([0.; 2], Some(incidence))
    } else if critical_or_beyond {
        // At the critical limit, refraction is tangent. Beyond it,
        // no real propagating refracted direction exists.
        ([1.; 2], (special.critical == Some(incidence)).then_some(90.))
    } else if incidence == 0. {
        // Exact parity with the existing scalar normal interface.
        let f = ((n2 - n1) / (n2 + n1)).powi(2);
        ([f; 2], Some(0.))
    } else {
        let (sin_i, cos_i) = incidence.to_radians().sin_cos();
        // At a rounded subcritical boundary, a single fp overstep has
        // the continuous critical limit, not an invalid imaginary cosine.
        let sin_t = (n1 / n2 * sin_i).min(1.);
        let cos_t = ((1. - sin_t) * (1. + sin_t)).sqrt();
        let rs = ((n1 * cos_i - n2 * cos_t) / (n1 * cos_i + n2 * cos_t)).powi(2);
        let rp = if special.brewster == Some(incidence) {
            // The explicit analytical-angle control represents the
            // exact theoretical p-null rather than its roundoff residual.
            0.
        } else {
            ((n2 * cos_i - n1 * cos_t) / (n2 * cos_i + n1 * cos_t)).powi(2)
        };
        ([rs, rp], Some(sin_t.asin().to_degrees()))
    };
    if reflected.into_iter().any(|v| !bounded(v, 0., 1.)) {
        return Err(Error::Numerical);
    }
    Ok(Boundary { reflected, transmitted: reflected.map(|r| 1. - r), refraction, critical_or_beyond })
}

/// Separate ideal Malus-law weights. Never form the smaller squared
/// projection as one minus the larger: it can be genuinely positive
/// even while the larger alone rounds to one.
fn analyzer_weights(angle: f64) -> [f64; 2] {
    if angle == 0. || angle == 180. {
        return [1., 0.];
    }
    if angle == 90. {
        return [0., 1.];
    }
    if angle == 45. || angle == 135. {
        return [0.5, 0.5];
    }
    // Period 180°, symmetric about 90°. Subtract in degrees from
    // the nearest exact cardinal before converting to radians, so
    // a represented tiny departure from 90°/180° is retained.
    let half = if angle > 90. { 180. - angle } else { angle };
    let swap = half > 45.;
    let deviation = if swap { 90. - half } else { half };
    let (sin, cos) = deviation.to_radians().sin_cos();
    let squared = [cos.powi(2), sin.powi(2)];
    if swap { [squared[1], squared[0]] } else { squared }
}

pub fn observe(indices: [f64; 2], input: Input) -> Result<Observation, Error> {
    let boundary = boundary(indices, input.incidence)?;
    if !bounded(input.escaped_share, 0., 1.) {
        return Err(Error::ReturnShare);
    }
    if !bounded(input.analyzer, 0., 180.) {
        return Err(Error::Analyzer);
    }
    let w = input.incident.s_weight();
    let [s, p] = [w * boundary.reflected[0], (1. - w) * boundary.reflected[1]];
    // Use both power channels; the transmitted complement reserves the
    // remaining incident energy without a double-counted body return.
    let reflected = s + p;
    let transmitted = 1. - reflected;
    let escaped_return = transmitted * input.escaped_share;
    let unreturned = transmitted - escaped_return;
    let returned = reflected + escaped_return;
    let [cos2, sin2] = analyzer_weights(input.analyzer);
    let analyzer_pair = [s * cos2 + p * sin2 + escaped_return * 0.5, s * sin2 + p * cos2 + escaped_return * 0.5];
    let linear_polarization = (returned > 0.).then(|| (s - p).abs() / returned);
    if [transmitted, escaped_return, unreturned, returned]
        .into_iter()
        .chain(analyzer_pair)
        .chain(linear_polarization)
        .any(|v| !bounded(v, 0., 1.))
        || (returned + unreturned - 1.).abs() > EPS
        || (analyzer_pair.iter().sum::<f64>() - returned).abs() > EPS
    {
        return Err(Error::Numerical);
    }
    Ok(Observation {
        boundary,
        specular: [s, p],
        transmitted,
        escaped_return,
        unreturned,
        returned,
        analyzer_pair,
        linear_polarization,
    })
}

/// Fixed illustrative profile; the current and analytical special angles
/// are evaluated independently, not rounded to these sample positions.
pub fn profile(indices: [f64; 2]) -> Result<[[f64; 2]; PROFILE_SAMPLES], Error> {
    let special = angles(indices)?;
    let mut values = [[0.; 2]; PROFILE_SAMPLES];
    for (i, value) in values.iter_mut().enumerate() {
        *value = boundary_at(indices, i as f64 * MAX_INCIDENCE / (PROFILE_SAMPLES - 1) as f64, special)?.reflected;
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() <= EPS, "{a} != {b}");
    }

    #[test]
    fn polarization_boundary_normal_brewster_critical_and_equal_index() {
        for indices in [[1., 1.5], [1.5, 1.], [1., 4.], [4., 1.], [1.8, 1.8]] {
            let [n1, n2] = indices;
            let old = crate::paint_film_lab::interface_study(n1, n2, [1.; 3], [0.; 3]).unwrap().f0;
            assert_eq!(boundary(indices, 0.).unwrap().reflected, [old; 2]);
            let angle = angles(indices).unwrap();
            if let Some(b) = angle.brewster {
                let f = boundary(indices, b).unwrap();
                assert_eq!(f.reflected[1], 0.);
                assert_eq!(f.transmitted[1], 1.);
                near(f.reflected[0], ((n1 * n1 - n2 * n2) / (n1 * n1 + n2 * n2)).powi(2));
            } else {
                assert_eq!(boundary(indices, 89.9).unwrap().reflected, [0.; 2]);
            }
            if let Some(c) = angle.critical {
                let at = boundary(indices, c).unwrap();
                assert_eq!(at.reflected, [1.; 2]);
                assert_eq!(at.refraction, Some(90.));
                assert!(at.critical_or_beyond);
                let above = boundary(indices, c + 1.).unwrap();
                assert_eq!(above.reflected, [1.; 2]);
                assert_eq!(above.transmitted, [0.; 2]);
                assert_eq!(above.refraction, None);
                assert!(above.critical_or_beyond);
                assert!(!boundary(indices, c - 1.).unwrap().critical_or_beyond);
            }
        }
        assert_eq!(angles([1.5, 1.5]).unwrap(), Angles { brewster: None, critical: None });
    }

    #[test]
    fn polarization_observation_exact_crossed_and_unpolarized_ambiguity() {
        let input = Input { incidence: 0., incident: Incident::S, escaped_share: 0.5, analyzer: 0. };
        let s = observe([1., 1.5], input).unwrap();
        near(s.specular[0], 0.04);
        assert_eq!(s.specular[1], 0.);
        near(s.transmitted, 0.96);
        near(s.escaped_return, 0.48);
        near(s.analyzer_pair[0], 0.28);
        near(s.analyzer_pair[1], 0.24);
        near(s.linear_polarization.unwrap(), 0.04 / 0.52);
        let cross = observe([1., 1.5], Input { analyzer: 90., ..input }).unwrap();
        assert_eq!(cross.analyzer_pair, [s.analyzer_pair[1], s.analyzer_pair[0]]);
        assert_eq!(observe([1., 1.5], Input { analyzer: 180., ..input }).unwrap(), s);
        let unpolarized = observe([1., 1.5], Input { incident: Incident::Unpolarized, ..input }).unwrap();
        near(unpolarized.analyzer_pair[0], 0.26);
        near(unpolarized.analyzer_pair[1], 0.26);
        assert_eq!(unpolarized.linear_polarization, Some(0.));
        // Crossed equals the ideal depolarized half only for pure
        // incident axes here. A no-body unpolarized case still reflects
        // into both orthogonal analyzers.
        let residual =
            observe([1., 1.5], Input { incident: Incident::Unpolarized, escaped_share: 0., analyzer: 90., ..input })
                .unwrap();
        near(residual.analyzer_pair[0], 0.02);
        near(residual.analyzer_pair[1], 0.02);
        let zero = observe([1.5, 1.5], Input { escaped_share: 0., ..input }).unwrap();
        assert_eq!(zero.returned, 0.);
        assert_eq!(zero.linear_polarization, None);
        let tir = observe([1.5, 1.], Input { incidence: 60., ..input }).unwrap();
        assert_eq!(tir.transmitted, 0.);
        assert_eq!(tir.escaped_return, 0.);
        assert_eq!(tir.analyzer_pair, [1., 0.]);
    }

    #[test]
    fn ideal_analyzer_near_crossed_direct_squared_weights_preserve_positive_power() {
        let input = Input { incidence: 0., incident: Incident::P, escaped_share: 0., analyzer: 0. };
        let indices = [1., 1.5];
        let r = boundary(indices, 0.).unwrap().reflected[1];
        assert_eq!(observe(indices, input).unwrap().analyzer_pair, [0., r]);
        assert_eq!(observe(indices, Input { analyzer: 90., ..input }).unwrap().analyzer_pair, [r, 0.]);
        assert_eq!(observe(indices, Input { analyzer: 180., ..input }).unwrap().analyzer_pair, [0., r]);
        assert_eq!(1. - 1e-7_f64.to_radians().cos().powi(2), 0., "old subtractive weight");
        for (angle, wanted) in [(0.001, 1.2184696790231124e-11_f64), (1e-7, 1.2184696791468344e-19)] {
            let p = observe(indices, Input { analyzer: angle, ..input }).unwrap();
            assert!(p.analyzer_pair[0] > 0.);
            assert!((p.analyzer_pair[0] / wanted - 1.).abs() < 1e-14);
            near(p.analyzer_pair[0] + p.analyzer_pair[1], p.returned);
            let s = observe(indices, Input { analyzer: angle, incident: Incident::S, ..input }).unwrap();
            assert_eq!(s.analyzer_pair, [p.analyzer_pair[1], p.analyzer_pair[0]]);
            assert_eq!(s.returned, p.returned);
        }
        // Near 90/180, reduce the actual represented degree distance
        // before evaluating the small projection, not a rounded radian
        // distance from pi/2 or pi.
        for (angle, side, wanted) in [
            (90_f64.next_down(), 1, 2.4606799208348864e-33_f64),
            (90_f64.next_up(), 1, 2.4606799208348864e-33),
            (180_f64.next_down(), 0, 9.842719683339545e-33),
        ] {
            let observed = observe(indices, Input { analyzer: angle, ..input }).unwrap();
            assert!((observed.analyzer_pair[side] / wanted - 1.).abs() < 1e-14);
            near(observed.analyzer_pair[0] + observed.analyzer_pair[1], observed.returned);
        }
        for a in [0.125, 37., 44.5] {
            let p = observe(indices, Input { analyzer: a, ..input }).unwrap();
            let q = observe(indices, Input { analyzer: a + 90., ..input }).unwrap();
            assert_eq!(q.analyzer_pair, [p.analyzer_pair[1], p.analyzer_pair[0]]);
        }
        for a in [45., 135.] {
            assert_eq!(observe(indices, Input { analyzer: a, ..input }).unwrap().analyzer_pair, [r * 0.5; 2]);
        }
        eprintln!("FRESNEL IDEAL DIRECT NEAR-CROSSED PROJECTIONS EXECUTED exact cardinal and tiny positive power");
    }

    #[test]
    fn native_polarization_profile_reuses_one_exact_analytical_angle_pair() {
        for indices in [[1., 1.5], [1.5, 1.], [1., 4.], [4., 1.], [1.333, 1.334], [4., 4.], [1.500001, 1.5]] {
            // Actual former profile: every sample went through the public
            // boundary's identical index/analytical-angle calculation.
            ANALYTICAL_ANGLE_WORK.with(|work| work.set([0; 3]));
            let former: [[f64; 2]; PROFILE_SAMPLES] = std::array::from_fn(|i| {
                boundary(indices, i as f64 * MAX_INCIDENCE / (PROFILE_SAMPLES - 1) as f64).unwrap().reflected
            });
            let [n1, n2] = indices;
            let expected = [1, usize::from(n1 != n2), usize::from(n1 > n2)];
            assert_eq!(ANALYTICAL_ANGLE_WORK.with(std::cell::Cell::get), expected.map(|n| n * PROFILE_SAMPLES));
            ANALYTICAL_ANGLE_WORK.with(|work| work.set([0; 3]));
            let current = profile(indices).unwrap();
            assert_eq!(ANALYTICAL_ANGLE_WORK.with(std::cell::Cell::get), expected);
            for (old, new) in former.into_iter().zip(current) {
                assert_eq!(old.map(f64::to_bits), new.map(f64::to_bits));
            }

            // The analytical controls are exact point observations, not
            // estimates from the sampled curve, and retain public admission.
            let special = angles(indices).unwrap();
            if let Some(at) = special.brewster {
                assert_eq!(boundary(indices, at).unwrap().reflected[1].to_bits(), 0_f64.to_bits());
            }
            if let Some(at) = special.critical.filter(|at| *at <= MAX_INCIDENCE) {
                let result = boundary(indices, at).unwrap();
                assert_eq!(result.reflected, [1.; 2]);
                assert_eq!(result.refraction, Some(90.));
                assert!(result.critical_or_beyond);
            }
        }
        for invalid in [[0.99, 1.], [1., 4.01], [f64::NAN, 1.], [1., f64::INFINITY]] {
            ANALYTICAL_ANGLE_WORK.with(|work| work.set([0; 3]));
            assert_eq!(profile(invalid), Err(Error::Index));
            assert_eq!(boundary(invalid, f64::NAN), Err(Error::Index));
            assert_eq!(ANALYTICAL_ANGLE_WORK.with(std::cell::Cell::get), [0; 3]);
        }
        assert_eq!(boundary([1., 1.5], f64::NAN), Err(Error::Incidence));
        assert_eq!(boundary([1., 1.5], MAX_INCIDENCE + 0.1), Err(Error::Incidence));
    }

    #[test]
    fn polarization_bounded_profile_reciprocity_and_refusals() {
        for indices in [[1., 1.5], [1.5, 1.], [1., 4.], [4., 1.], [1.333, 1.334], [4., 4.]] {
            let p = profile(indices).unwrap();
            for (i, sample) in p.into_iter().enumerate() {
                let incidence = i as f64 * MAX_INCIDENCE / (PROFILE_SAMPLES - 1) as f64;
                let f = boundary(indices, incidence).unwrap();
                assert_eq!(sample, f.reflected);
                for (r, t) in f.reflected.into_iter().zip(f.transmitted) {
                    near(r + t, 1.);
                }
                if let Some(transmitted) =
                    f.refraction.filter(|a| *a <= MAX_INCIDENCE && !f.critical_or_beyond && *a < 85.)
                {
                    let reversed = boundary([indices[1], indices[0]], transmitted).unwrap();
                    for (a, b) in f.reflected.into_iter().zip(reversed.reflected) {
                        near(a, b);
                    }
                }
                for incident in Incident::ALL {
                    for escaped_share in [0., 0.5, 1.] {
                        let input = Input { incidence, incident, escaped_share, analyzer: 37. };
                        let result = observe(indices, input).unwrap();
                        near(result.returned + result.unreturned, 1.);
                        near(result.analyzer_pair.iter().sum(), result.returned);
                        near(result.escaped_return + result.unreturned, result.transmitted);
                        let quarter = observe(indices, Input { analyzer: 127., ..input }).unwrap();
                        near(result.analyzer_pair[0], quarter.analyzer_pair[1]);
                        near(result.analyzer_pair[1], quarter.analyzer_pair[0]);
                    }
                }
            }
        }
        assert_eq!(boundary([f64::NAN, 1.], 0.), Err(Error::Index));
        assert_eq!(boundary([1., 4.001], 0.), Err(Error::Index));
        assert_eq!(boundary([1., 1.5], 90.), Err(Error::Incidence));
        assert_eq!(boundary([1., 1.5], f64::INFINITY), Err(Error::Incidence));
        let d = Input::default();
        assert_eq!(observe([1., 1.5], Input { analyzer: -1., ..d }), Err(Error::Analyzer));
        assert_eq!(observe([1., 1.5], Input { escaped_share: f64::NAN, ..d }), Err(Error::ReturnShare));
    }
}
