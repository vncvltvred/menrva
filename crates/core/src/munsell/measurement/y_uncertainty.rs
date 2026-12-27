//! Detached first-order propagation of explicitly declared relative-Y
//! standard uncertainties into the lightness difference of two admitted XYZ
//! samples. No inferred Y uncertainty from RGB, Lab, spectra or a white.
use super::{D, Error as ComparisonError, Input, Measurement, Origin, compare, displayed_rounded};
use crate::{tr, trf};

pub const MAX_STANDARD_Y: f64 = super::uncertainty::MAX_STANDARD;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Declaration {
    pub fixed_yn: bool,
    pub u_y_a: Option<f64>,
    pub u_y_b: Option<f64>,
    pub rho: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Comparison(ComparisonError),
    RequiresXyz,
    FixedWhite,
    StandardA,
    StandardB,
    Correlation,
    Unrepresentable,
}
impl Error {
    pub fn message(self) -> &'static str {
        match self {
            Self::Comparison(e) => e.message(),
            Self::RequiresXyz => {
                tr("Both admitted samples must have original XYZ input; no Y uncertainty is inferred from Lab or RGB.")
            }
            Self::FixedWhite => tr(
                "Explicitly assume the shared normalized Yn=100 is fixed for this calculation; reference-white uncertainty is excluded.",
            ),
            Self::StandardA => {
                tr("Declared standard uncertainty of Y_A must be finite and between 0 and 1000000 in relative Y units.")
            }
            Self::StandardB => {
                tr("Declared standard uncertainty of Y_B must be finite and between 0 and 1000000 in relative Y units.")
            }
            Self::Correlation => tr("Declared correlation of Y_A and Y_B must be finite and between -1 and +1."),
            Self::Unrepresentable => tr(
                "The first-order lightness calculation cannot represent the declared uncertainty reliably at numerical precision; no propagated result admitted.",
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Report {
    pub origin: Origin,
    pub yn: f64,
    pub y_a: f64,
    pub y_b: f64,
    pub l_a: f64,
    pub l_b: f64,
    pub delta_l: f64,
    pub sensitivity_a: f64,
    pub sensitivity_b: f64,
    pub u_y_a: f64,
    pub u_y_b: f64,
    pub rho: f64,
    pub u_l_a: f64,
    pub u_l_b: f64,
    pub standard: f64,
}
fn exact(value: f64) -> String {
    if value == 0. {
        "0".into()
    } else if value.abs() < 1e-6 || value.abs() >= 1e6 {
        format!("{value:e}")
    } else {
        value.to_string()
    }
}
impl Report {
    pub fn receipt(self) -> String {
        trf(
            "Detached relative Y → L* standard uncertainty (first-order, fixed Yn={yn})\n{origin}\nY_A {y_a}; Y_B {y_b}\nL*_A {l_a}; L*_B {l_b}; ΔL* (B-A) {delta}\nDeclared u(Y_A) {uya}; u(Y_B) {uyb}; correlation of Y_A and Y_B {rho}\nLocal dL*/dY at A {ga}; at B {gb}\nPropagated u(L*_A) {ula}; u(L*_B) {ulb}\nCombined u(ΔL*) {standard}\nPiecewise CIE 1976 lightness derivative and first-order NIST TN 1297 Appendix A covariance. Yn is explicitly assumed fixed, not measured by this tool. Uncertainty values and correlation are user declarations. Tiny computed values are numerical, not instrument precision. Does not model nonlinear distributions, physical bounds, white uncertainty, other XYZ/Lab coordinates, spectral covariance, ΔE uncertainty, coverage, accuracy, calibration or pass/fail.",
            &[
                ("yn", &exact(self.yn)),
                ("origin", &self.origin.label()),
                ("y_a", &exact(self.y_a)),
                ("y_b", &exact(self.y_b)),
                ("l_a", &displayed_rounded(self.l_a, 9, false)),
                ("l_b", &displayed_rounded(self.l_b, 9, false)),
                ("delta", &displayed_rounded(self.delta_l, 6, true)),
                ("uya", &exact(self.u_y_a)),
                ("uyb", &exact(self.u_y_b)),
                ("rho", &exact(self.rho)),
                ("ga", &displayed_rounded(self.sensitivity_a, 9, false)),
                ("gb", &displayed_rounded(self.sensitivity_b, 9, false)),
                ("ula", &displayed_rounded(self.u_l_a, 9, false)),
                ("ulb", &displayed_rounded(self.u_l_b, 9, false)),
                ("standard", &displayed_rounded(self.standard, 9, false)),
            ],
        )
    }
}

/// The actual forward CIELAB lightness law in the parent uses the same
/// threshold D³, where D=6/29 (CIE e-ILV 157). Differentiate relative Y,
/// including the scale factor 1/Yn, not a 0..1 substitute.
fn sensitivity(y: f64, yn: f64) -> f64 {
    let t = y / yn;
    let root = if t > D.powi(3) { t.cbrt() } else { D };
    116. / (3. * yn * root * root)
}

/// Optional calculation is admitted only on an existing matched A/B
/// comparison with original XYZ inputs. The derivative applies to Y
/// holding this common reference white fixed; no white/covariance inferred.
pub fn propagate(a: &Measurement, b: &Measurement, declaration: Declaration) -> Result<Option<Report>, Error> {
    let delta = compare(a, b).map_err(Error::Comparison)?;
    let (Input::Xyz(axyz), Input::Xyz(bxyz)) = (a.input(), b.input()) else {
        return Err(Error::RequiresXyz);
    };
    let yn = a.condition().white()[1];
    if !declaration.fixed_yn || yn != 100. || b.condition().white()[1] != yn {
        return Err(Error::FixedWhite);
    }
    for (v, error) in [(declaration.u_y_a, Error::StandardA), (declaration.u_y_b, Error::StandardB)] {
        if v.is_some_and(|v| !v.is_finite() || !(0.0..=MAX_STANDARD_Y).contains(&v)) {
            return Err(error);
        }
    }
    if declaration.rho.is_some_and(|v| !v.is_finite() || !(-1.0..=1.0).contains(&v)) {
        return Err(Error::Correlation);
    }
    let (Some(u_y_a), Some(u_y_b), Some(rho)) = (declaration.u_y_a, declaration.u_y_b, declaration.rho) else {
        return Ok(None);
    };
    let (y_a, y_b) = (axyz[1], bxyz[1]);
    let (ga, gb) = (sensitivity(y_a, yn), sensitivity(y_b, yn));
    let (u_l_a, u_l_b) = (ga * u_y_a, gb * u_y_b);
    if !u_l_a.is_finite() || !u_l_b.is_finite() || (u_y_a != 0. && u_l_a == 0.) || (u_y_b != 0. && u_l_b == 0.) {
        return Err(Error::Unrepresentable);
    }
    // NIST TN 1297 A-3: c_A = -ga and c_B = +gb for L*_B-L*_A.
    // Stable covariance form: hypot(p-q, sqrt(2(1-rho)*p*q)), where
    // p=ga*u(Y_A), q=gb*u(Y_B). Preserve the small multiply residual
    // near complete positive correlation instead of squaring/subtracting.
    let residual = (u_l_a - u_l_b) + (ga.mul_add(u_y_a, -u_l_a) - gb.mul_add(u_y_b, -u_l_b));
    let correlated = (2. * (1. - rho)).sqrt() * u_l_a.sqrt() * u_l_b.sqrt();
    let standard = residual.hypot(correlated);
    let both_zero = u_y_a == 0. && u_y_b == 0.;
    let cancellation = rho == 1. && residual == 0.;
    // Unequal subnormal products can round to the same number and lose
    // their multiply residuals. Do not call that an established zero.
    let ambiguous_cancellation =
        cancellation && (u_l_a.is_subnormal() || u_l_b.is_subnormal()) && !(ga == gb && u_y_a == u_y_b);
    if !standard.is_finite() || (standard == 0. && !(both_zero || cancellation)) || ambiguous_cancellation {
        return Err(Error::Unrepresentable);
    }
    Ok(Some(Report {
        origin: a.origin(),
        yn,
        y_a,
        y_b,
        l_a: a.lab()[0],
        l_b: b.lab()[0],
        delta_l: delta.dl,
        sensitivity_a: ga,
        sensitivity_b: gb,
        u_y_a,
        u_y_b,
        rho,
        u_l_a,
        u_l_b,
        standard,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::munsell::measurement::{Backing, Condition, Geometry, Illuminant, Method, Observer, Uv, xyz_lab};

    fn sample(input: Input, condition: Condition, origin: Origin) -> Measurement {
        Measurement::new(
            "Numerical control",
            condition,
            Method::new(Geometry::FortyFive0, Backing::Opaque, Uv::Controlled, "same test protocol").unwrap(),
            input,
            origin,
            true,
        )
        .unwrap()
    }
    fn xyz(y: f64) -> Measurement {
        // Use the actual source white to construct a neutral relative XYZ
        // sample; the Y coordinate is still the explicitly supplied input.
        let c = Condition::atlas_c2();
        let w = c.white();
        sample(Input::Xyz([w[0] * (y / 100.), y, w[2] * (y / 100.)]), c, Origin::Declared)
    }
    fn dec(a: f64, b: f64, rho: f64) -> Declaration {
        Declaration { fixed_yn: true, u_y_a: Some(a), u_y_b: Some(b), rho: Some(rho) }
    }
    #[test]
    fn measurement_y_lightness_first_order_derivative_knee_and_covariance() {
        // Independent Decimal oracle uses the CIE rational toe
        // coefficient 841/108, cube-root branch and NIST variance.
        let a = xyz(0.5);
        let b = xyz(25.);
        let before = (a.clone(), b.clone());
        let knee = 100. * D.powi(3);
        let toe = 116. * (841. / 108.) / 100.;
        assert!((knee - 0.8856451679035631).abs() < 1e-15);
        assert!((sensitivity(0., 100.) - toe).abs() < 1e-12);
        assert!((sensitivity(knee, 100.) - toe).abs() < 1e-12);
        assert!((sensitivity(knee - 1e-8, 100.) - toe).abs() < 1e-12);
        assert!((sensitivity(knee + 1e-8, 100.) - toe).abs() < 1e-6);
        assert!((sensitivity(100., 100.) - 116. / 300.).abs() < 1e-12);
        // The derivative matches actual CIE XYZ→Lab path on both sides
        // of the knee and through it, not merely a second copy of the expression.
        let white = Condition::atlas_c2().white();
        for y in [0.5, knee, 25., 75.] {
            let h = 1e-6;
            let finite_difference =
                (xyz_lab([0., y + h, 0.], white)[0] - xyz_lab([0., y - h, 0.], white)[0]) / (2. * h);
            assert!((finite_difference - sensitivity(y, 100.)).abs() < 1e-5, "{y}");
        }
        for (rho, expected) in
            [(-1., 1.0981640853467033), (0., 0.9240766494788191), (0.5, 0.8233433682221043), (1., 0.7084285072458892)]
        {
            let r = propagate(&a, &b, dec(0.1, 0.2, rho)).unwrap().unwrap();
            assert_eq!((r.y_a, r.y_b, r.yn), (0.5, 25., 100.));
            assert_eq!((r.l_a, r.l_b, r.delta_l), (a.lab()[0], b.lab()[0], compare(&a, &b).unwrap().dl));
            assert!((r.sensitivity_a - 9.032962962962963).abs() < 1e-12);
            assert!((r.sensitivity_b - 0.9743389452520352).abs() < 1e-12);
            assert!((r.u_l_a - 0.9032962962962963).abs() < 1e-12);
            assert!((r.u_l_b - 0.19486778905040705).abs() < 1e-12);
            assert!((r.standard - expected).abs() < 1e-12);
            let reverse = propagate(&b, &a, dec(0.2, 0.1, rho)).unwrap().unwrap();
            assert_eq!(reverse.delta_l, -r.delta_l);
            assert!((reverse.standard - r.standard).abs() < 1e-12);
            assert!(r.receipt().contains(&format!("Combined u(ΔL*) {expected:.9}")));
        }
        let identical = propagate(&a, &a, dec(0.1, 0.1, 1.)).unwrap().unwrap();
        assert_eq!(identical.standard, 0.);
        assert_eq!(propagate(&a, &b, dec(0., 0., -1.)).unwrap().unwrap().standard, 0.);
        assert_eq!((a, b), before);
    }
    #[test]
    fn measurement_y_lightness_missing_refused_source_and_tiny_guard() {
        let a = xyz(0.5);
        let b = xyz(25.);
        assert_eq!(propagate(&a, &b, Declaration::default()), Err(Error::FixedWhite));
        for d in [
            Declaration { fixed_yn: true, ..Default::default() },
            Declaration { u_y_a: None, ..dec(0.1, 0.2, 0.) },
            Declaration { u_y_b: None, ..dec(0.1, 0.2, 0.) },
            Declaration { rho: None, ..dec(0.1, 0.2, 0.) },
        ] {
            assert_eq!(propagate(&a, &b, d), Ok(None));
        }
        for bad in [-1., f64::NAN, f64::INFINITY, MAX_STANDARD_Y + 1.] {
            assert_eq!(propagate(&a, &b, dec(bad, 0.2, 0.)), Err(Error::StandardA));
            assert_eq!(propagate(&a, &b, dec(0.1, bad, 0.)), Err(Error::StandardB));
        }
        for bad in [-1.001, 1.001, f64::INFINITY, f64::NAN] {
            assert_eq!(propagate(&a, &b, dec(0.1, 0.2, bad)), Err(Error::Correlation));
        }
        let lab = sample(Input::Lab(b.lab()), b.condition().clone(), Origin::Declared);
        assert_eq!(propagate(&a, &lab, dec(0.1, 0.2, 0.)), Err(Error::RequiresXyz));
        let declared = sample(
            b.input(),
            Condition::declared(Illuminant::D50, Observer::Cie1931, 96.42, 82.52, "").unwrap(),
            Origin::Declared,
        );
        assert_eq!(
            propagate(&a, &declared, dec(0.1, 0.2, 0.)),
            Err(Error::Comparison(ComparisonError::IncompatibleCondition))
        );
        let synthetic = sample(b.input(), b.condition().clone(), Origin::Synthetic);
        assert_eq!(propagate(&a, &synthetic, dec(0.1, 0.2, 0.)), Err(Error::Comparison(ComparisonError::MixedOrigin)));
        let smallest = f64::from_bits(1);
        let tiny = propagate(&a, &b, dec(smallest, 0., 0.)).unwrap().unwrap();
        assert!(tiny.u_l_a > 0. && tiny.standard > 0.);
        assert!(tiny.receipt().contains("Declared u(Y_A) 5e-324"));
        let white = xyz(100.);
        assert_eq!(propagate(&a, &white, dec(0., smallest, 0.)), Err(Error::Unrepresentable));
    }
}
