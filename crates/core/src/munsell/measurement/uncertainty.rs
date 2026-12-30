//! Optional, explicitly declared scalar standard uncertainty for an
//! already-admitted same-condition A/B CIELAB coordinate. This is not
//! a model of an instrument, RGB, spectra, Lab/XYZ covariance, or ΔE.
//! NIST TN 1297 Appendix A, eq. (A-3), applied to the linear B-A scalar:
//! https://www.nist.gov/pml/nist-technical-note-1297/nist-tn-1297-appendix-law-propagation-uncertainty

use super::{Error as ComparisonError, Measurement, Origin, compare};

/// Numerical pilot bound, not an assessment of instrument uncertainty.
pub const MAX_STANDARD: f64 = 1_000_000.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Coordinate {
    #[default]
    Lightness,
    A,
    B,
}
impl Coordinate {
    pub const ALL: [Self; 3] = [Self::Lightness, Self::A, Self::B];
    pub fn label(self) -> &'static str {
        match self {
            Self::Lightness => "L*",
            Self::A => "a*",
            Self::B => "b*",
        }
    }
    fn select(self, [l, a, b]: [f64; 3]) -> f64 {
        match self {
            Self::Lightness => l,
            Self::A => a,
            Self::B => b,
        }
    }

    #[cfg(test)]
    fn index(self) -> usize {
        match self {
            Self::Lightness => 0,
            Self::A => 1,
            Self::B => 2,
        }
    }
}

/// All three are explicit user declarations, not defaults. A missing
/// correlation is unknown, not an assumption of independence.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Declaration {
    pub u_a: Option<f64>,
    pub u_b: Option<f64>,
    pub rho: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Comparison(ComparisonError),
    StandardA,
    StandardB,
    Correlation,
    Unrepresentable,
}
impl Error {
    pub fn message(self) -> &'static str {
        match self {
            Self::Comparison(e) => e.message(),
            Self::StandardA => {
                "Standard uncertainty u(A) must be finite and between 0 and 1000000 in the selected coordinate units."
            }
            Self::StandardB => {
                "Standard uncertainty u(B) must be finite and between 0 and 1000000 in the selected coordinate units."
            }
            Self::Correlation => "Declared correlation rho must be finite and between -1 and +1.",
            Self::Unrepresentable => {
                "The calculation cannot represent this nonzero standard uncertainty; no numerical result admitted."
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Report {
    pub coordinate: Coordinate,
    pub origin: Origin,
    pub a: f64,
    pub b: f64,
    pub difference: f64,
    pub u_a: f64,
    pub u_b: f64,
    pub rho: f64,
    pub standard: f64,
}

fn number(value: f64) -> String {
    if value == 0.0 {
        "0".to_owned()
    } else if value.abs() < 1e-6 || value.abs() >= 1e6 {
        format!("{value:e}")
    } else {
        value.to_string()
    }
}
// Match the existing measurement precision, including when a subprecision
// nonzero would otherwise be displayed as zero. Safe with either the
// original or the updated measurement receipt formatter.
fn model_display(value: f64, precision: usize, signed: bool) -> String {
    let fixed = super::displayed_rounded(value, precision, signed);
    if value != 0.0 && fixed.trim_start_matches(['+', '-']).bytes().all(|b| b == b'0' || b == b'.') {
        if signed { format!("{value:+.precision$e}") } else { format!("{value:.precision$e}") }
    } else {
        fixed
    }
}
impl Report {
    pub fn receipt(self) -> String {
        let c = self.coordinate.label();
        let [a, b] = [self.a, self.b].map(|v| model_display(v, 9, false));
        let delta = model_display(self.difference, 6, true);
        let [ua, ub, rho] = [self.u_a, self.u_b, self.rho].map(number);
        let standard = model_display(self.standard, 6, false);
        format!(
            "User-declared scalar standard uncertainty: {c} (B-A, same CIELAB coordinate units)\n{}\nA {a}; B {b}; difference {delta}\nDeclared u(A) {ua}; u(B) {ub}; correlation rho {rho}\nCombined u(B-A) {standard}\nLinear covariance propagation (NIST TN 1297, Appendix A); inputs are solely the user's declarations. Computed values rounded for display; tiny nonzero values use scientific notation. No transform of uncertainty between XYZ and Lab, no ΔE uncertainty, coverage probability, accuracy, calibration or pass/fail claim.",
            self.origin.label()
        )
    }
}

/// Combine explicitly supplied standard uncertainties for one existing
/// coordinate of the admitted comparison. No result for an incomplete
/// declaration, regardless of the values of the other entries.
pub fn scalar(
    a: &Measurement,
    b: &Measurement,
    coordinate: Coordinate,
    declaration: Declaration,
) -> Result<Option<Report>, Error> {
    let difference = compare(a, b).map_err(Error::Comparison)?;
    for (v, error) in [(declaration.u_a, Error::StandardA), (declaration.u_b, Error::StandardB)] {
        if v.is_some_and(|v| !v.is_finite() || !(0.0..=MAX_STANDARD).contains(&v)) {
            return Err(error);
        }
    }
    if declaration.rho.is_some_and(|v| !v.is_finite() || !(-1.0..=1.0).contains(&v)) {
        return Err(Error::Correlation);
    }
    let (Some(u_a), Some(u_b), Some(rho)) = (declaration.u_a, declaration.u_b, declaration.rho) else {
        return Ok(None);
    };
    // u²(B-A) = uA² + uB² - 2 rho uA uB.
    // Evaluate the equivalent hypot form without catastrophic cancellation
    // near rho=1; factor the square roots to avoid premature underflow
    // of the product of two small standard uncertainty values.
    let correlated = (2.0 * (1.0 - rho)).sqrt() * u_a.sqrt() * u_b.sqrt();
    let standard = (u_a - u_b).hypot(correlated);
    let exact_zero = u_a == u_b && (u_a == 0.0 || rho == 1.0);
    if !standard.is_finite() || (standard == 0.0 && !exact_zero) {
        return Err(Error::Unrepresentable);
    }
    let delta = coordinate.select([difference.dl, difference.da, difference.db]);
    Ok(Some(Report {
        coordinate,
        origin: a.origin(),
        a: coordinate.select(a.lab()),
        b: coordinate.select(b.lab()),
        difference: delta,
        u_a,
        u_b,
        rho,
        standard,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::munsell::measurement::{Backing, Condition, Geometry, Illuminant, Input, Method, Observer, Uv};

    fn sample(lab: [f64; 3], condition: Condition, origin: Origin) -> Measurement {
        Measurement::new(
            "Declared control",
            condition,
            Method::new(Geometry::FortyFive0, Backing::Opaque, Uv::Controlled, "same synthetic protocol").unwrap(),
            Input::Lab(lab),
            origin,
            true,
        )
        .unwrap()
    }
    fn pair() -> (Measurement, Measurement) {
        (
            sample([50., 20., -5.], Condition::atlas_c2(), Origin::Synthetic),
            sample([52., 18., -3.], Condition::atlas_c2(), Origin::Synthetic),
        )
    }
    fn dec(a: f64, b: f64, rho: f64) -> Declaration {
        Declaration { u_a: Some(a), u_b: Some(b), rho: Some(rho) }
    }

    #[test]
    fn measurement_scalar_uncertainty_actual_same_condition_covariance_and_identity() {
        let (a, b) = pair();
        let before = (a.clone(), b.clone());
        let difference = compare(&a, &b).unwrap();
        for (coordinate, delta) in
            [(Coordinate::Lightness, difference.dl), (Coordinate::A, difference.da), (Coordinate::B, difference.db)]
        {
            for (rho, expected) in [(-1., 7.), (0., 5.), (1., 1.)] {
                let r = scalar(&a, &b, coordinate, dec(3., 4., rho)).unwrap().unwrap();
                assert_eq!(r.difference, delta);
                assert_eq!((r.a, r.b), (a.lab()[coordinate.index()], b.lab()[coordinate.index()]));
                assert_eq!((r.u_a, r.u_b, r.rho), (3., 4., rho));
                assert!((r.standard - expected).abs() < 1e-12, "{rho}: {}", r.standard);
                assert!(r.receipt().contains(&format!("Combined u(B-A) {expected:.6}")));
                assert!(r.receipt().contains("No transform of uncertainty between XYZ and Lab"));
                let reversed = scalar(&b, &a, coordinate, dec(4., 3., rho)).unwrap().unwrap();
                assert_eq!(reversed.difference, -delta);
                assert!((r.standard - reversed.standard).abs() < 1e-12);
            }
        }
        let identical = scalar(&a, &a, Coordinate::Lightness, dec(4., 4., 1.)).unwrap().unwrap();
        assert_eq!(identical.standard, 0.);
        assert_eq!(identical.difference, 0.);
        assert_eq!(scalar(&a, &b, Coordinate::Lightness, dec(0., 0., 0.)).unwrap().unwrap().standard, 0.);
        // A declared zero uncertainty is distinct from a missing declaration.
        assert_eq!(scalar(&a, &b, Coordinate::Lightness, dec(0., 4., -1.)).unwrap().unwrap().standard, 4.);
        assert_eq!(scalar(&a, &b, Coordinate::Lightness, dec(0., 4., 1.)).unwrap().unwrap().standard, 4.);
        assert_eq!((a, b), before);
    }

    #[test]
    fn measurement_scalar_uncertainty_missing_refused_and_tiny_stable() {
        let (a, b) = pair();
        for missing in [
            Declaration::default(),
            Declaration { u_a: None, ..dec(3., 4., 0.) },
            Declaration { u_b: None, ..dec(3., 4., 0.) },
            Declaration { rho: None, ..dec(3., 4., 0.) },
        ] {
            assert_eq!(scalar(&a, &b, Coordinate::B, missing), Ok(None));
        }
        for bad in [-1., f64::NAN, f64::INFINITY, MAX_STANDARD + 1.] {
            assert_eq!(scalar(&a, &b, Coordinate::B, dec(bad, 4., 0.)), Err(Error::StandardA));
            assert_eq!(scalar(&a, &b, Coordinate::B, dec(3., bad, 0.)), Err(Error::StandardB));
        }
        for bad in [-1.0001, 1.0001, f64::NAN, f64::INFINITY] {
            assert_eq!(scalar(&a, &b, Coordinate::B, dec(3., 4., bad)), Err(Error::Correlation));
        }
        assert_eq!(
            scalar(&a, &b, Coordinate::B, Declaration { rho: Some(1.01), ..Default::default() }),
            Err(Error::Correlation)
        );
        let declared = sample(
            [52., 18., -3.],
            Condition::declared(Illuminant::D50, Observer::Cie1931, 96.42, 82.52, "").unwrap(),
            Origin::Synthetic,
        );
        assert_eq!(
            scalar(&a, &declared, Coordinate::B, dec(3., 4., 0.)),
            Err(Error::Comparison(ComparisonError::IncompatibleCondition))
        );
        let mixed = sample([52., 18., -3.], Condition::atlas_c2(), Origin::Declared);
        assert_eq!(
            scalar(&a, &mixed, Coordinate::B, dec(3., 4., 0.)),
            Err(Error::Comparison(ComparisonError::MixedOrigin))
        );
        // Finite scale and true zero are separate from intermediate
        // underflow. Equal tiny values at rho=0 still have nonzero u.
        let tiny = scalar(&a, &b, Coordinate::B, dec(1e-300, 1e-300, 0.)).unwrap().unwrap();
        assert!((tiny.standard / 1e-300 - 2f64.sqrt()).abs() < 1e-12);
        assert!(tiny.receipt().contains("Combined u(B-A) 1.414214e-300"));
        let max = scalar(&a, &b, Coordinate::B, dec(MAX_STANDARD, MAX_STANDARD, -1.)).unwrap().unwrap();
        assert_eq!(max.standard, 2. * MAX_STANDARD);
        let closest = scalar(&a, &b, Coordinate::B, dec(3., 3., 1. - f64::EPSILON)).unwrap().unwrap();
        assert!(closest.standard > 0. && closest.standard < 1e-6);
        let smallest = f64::from_bits(1);
        assert_eq!(
            scalar(&a, &b, Coordinate::B, dec(smallest, smallest, 1. - f64::EPSILON)),
            Err(Error::Unrepresentable)
        );
    }
}
