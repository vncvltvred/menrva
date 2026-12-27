//! Detached user-supplied specimen calculation from Janas et al. (2022),
//! Heritage Science 10:181, pp. 3–4, DOI 10.1186/s40494-022-00814-2.
//! This evaluates the published deflection-based equations, not the
//! virtual oil model, a direct measurement, a certified ASTM test,
//! a failure forecast, or an inference from a painted digital layer.
use std::fmt;

// Explicit numerical admission bounds of this calculator, not limits for
// which the paper established its measurement method's accuracy.
pub const MIN_LENGTH_MM: f64 = 1.0e-9;
pub const MAX_LENGTH_MM: f64 = 1.0e6;
pub const MIN_MODULUS_MPA: f64 = 1.0e-6;
pub const MAX_MODULUS_MPA: f64 = 1.0e6;
/// A conservative diagnostic about a comparatively large slenderness or
/// deflection ratio, not a validated cutoff from the source paper.
pub const LARGE_RATIO_NOTICE: f64 = 0.1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LengthUnit {
    Micrometre,
    #[default]
    Millimetre,
    Centimetre,
    Metre,
}
impl LengthUnit {
    pub const ALL: [Self; 4] = [Self::Micrometre, Self::Millimetre, Self::Centimetre, Self::Metre];
    pub fn label(self) -> &'static str {
        match self {
            Self::Micrometre => "µm",
            Self::Millimetre => "mm",
            Self::Centimetre => "cm",
            Self::Metre => "m",
        }
    }
    fn to_mm(self, value: f64) -> f64 {
        value
            * match self {
                Self::Micrometre => 0.001,
                Self::Millimetre => 1.,
                Self::Centimetre => 10.,
                Self::Metre => 1000.,
            }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModulusUnit {
    Pascal,
    Kilopascal,
    #[default]
    Megapascal,
    Gigapascal,
}
impl ModulusUnit {
    pub const ALL: [Self; 4] = [Self::Pascal, Self::Kilopascal, Self::Megapascal, Self::Gigapascal];
    pub fn label(self) -> &'static str {
        match self {
            Self::Pascal => "Pa",
            Self::Kilopascal => "kPa",
            Self::Megapascal => "MPa",
            Self::Gigapascal => "GPa",
        }
    }
    fn to_mpa(self, value: f64) -> f64 {
        value
            * match self {
                Self::Pascal => 0.000_001,
                Self::Kilopascal => 0.001,
                Self::Megapascal => 1.,
                Self::Gigapascal => 1000.,
            }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Length {
    pub value: f64,
    pub unit: LengthUnit,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Modulus {
    pub value: f64,
    pub unit: ModulusUnit,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Deflection,
    Span,
    SubstrateThickness,
    CoatingThickness,
    SubstrateModulus,
    CoatingModulus,
    SubstratePoisson,
    CoatingPoisson,
}
impl Field {
    pub const ALL: [Self; 8] = [
        Self::Deflection,
        Self::Span,
        Self::SubstrateThickness,
        Self::CoatingThickness,
        Self::SubstrateModulus,
        Self::CoatingModulus,
        Self::SubstratePoisson,
        Self::CoatingPoisson,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Deflection => "Deflection magnitude h",
            Self::Span => "Contact span L",
            Self::SubstrateThickness => "Substrate thickness t",
            Self::CoatingThickness => "Coating thickness c",
            Self::SubstrateModulus => "Substrate modulus E_s",
            Self::CoatingModulus => "Coating modulus E_c",
            Self::SubstratePoisson => "Substrate apparent Poisson ratio ν_s",
            Self::CoatingPoisson => "Coating apparent Poisson ratio ν_c",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid(Field),
    DeflectionNotBelowSpan,
    ThicknessNotBelowSpan,
    Numerical,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(field) => write!(f, "Invalid specimen input: {}", field.label()),
            Self::DeflectionNotBelowSpan => f.write_str("Deflection magnitude must be smaller than contact span"),
            Self::ThicknessNotBelowSpan => f.write_str("Combined thickness must be smaller than contact span"),
            Self::Numerical => f.write_str("Specimen calculation produced a nonfinite or inadmissible result"),
        }
    }
}
impl std::error::Error for Error {}

/// All eight quantities must be explicitly supplied. There is deliberately
/// no default material or specimen. h is a nonnegative measured magnitude
/// for the shrinkage arrangement used by the paper; its sign is not inferred.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Input {
    pub deflection: Length,
    pub span: Length,
    pub substrate_thickness: Length,
    pub coating_thickness: Length,
    pub substrate_modulus: Modulus,
    pub coating_modulus: Modulus,
    pub substrate_poisson: f64,
    pub coating_poisson: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Normalized {
    pub deflection_mm: f64,
    pub span_mm: f64,
    pub substrate_thickness_mm: f64,
    pub coating_thickness_mm: f64,
    pub substrate_modulus_mpa: f64,
    pub coating_modulus_mpa: f64,
    pub substrate_poisson: f64,
    pub coating_poisson: f64,
}
fn length(v: Length, field: Field, zero_allowed: bool) -> Result<f64, Error> {
    let value = v.unit.to_mm(v.value);
    if !v.value.is_finite()
        || !value.is_finite()
        || v.value < 0.
        || !((zero_allowed && v.value == 0.) || (MIN_LENGTH_MM..=MAX_LENGTH_MM).contains(&value))
    {
        return Err(Error::Invalid(field));
    }
    // A nonzero entered value cannot underflow to an admitted zero.
    Ok(if value == 0. { 0. } else { value })
}
fn modulus(v: Modulus, field: Field) -> Result<f64, Error> {
    let value = v.unit.to_mpa(v.value);
    if !v.value.is_finite() || !(MIN_MODULUS_MPA..=MAX_MODULUS_MPA).contains(&value) {
        return Err(Error::Invalid(field));
    }
    Ok(value)
}
fn poisson(v: f64, field: Field) -> Result<f64, Error> {
    // The paper's Table 2 reports an apparent ratio 0.6 for one specimen.
    // The equation uses (1-ν), not (1-2ν). Support its reported
    // denominator-positive arithmetic while explicitly marking values
    // at/above the isotropic elastic upper bound as apparent/diagnostic.
    if !v.is_finite() || !(-1. < v && v < 1.) {
        return Err(Error::Invalid(field));
    }
    Ok(if v == 0. { 0. } else { v })
}
impl Input {
    pub fn normalized(self) -> Result<Normalized, Error> {
        let n = Normalized {
            deflection_mm: length(self.deflection, Field::Deflection, true)?,
            span_mm: length(self.span, Field::Span, false)?,
            substrate_thickness_mm: length(self.substrate_thickness, Field::SubstrateThickness, false)?,
            coating_thickness_mm: length(self.coating_thickness, Field::CoatingThickness, false)?,
            substrate_modulus_mpa: modulus(self.substrate_modulus, Field::SubstrateModulus)?,
            coating_modulus_mpa: modulus(self.coating_modulus, Field::CoatingModulus)?,
            substrate_poisson: poisson(self.substrate_poisson, Field::SubstratePoisson)?,
            coating_poisson: poisson(self.coating_poisson, Field::CoatingPoisson)?,
        };
        // The source describes a coated specimen supported over a
        // contact span. Refuse these plainly non-slender arrangements;
        // this is an explicit application guard, not a reported paper limit.
        if n.deflection_mm >= n.span_mm {
            return Err(Error::DeflectionNotBelowSpan);
        }
        if n.substrate_thickness_mm + n.coating_thickness_mm >= n.span_mm {
            return Err(Error::ThicknessNotBelowSpan);
        }
        Ok(n)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Receipt {
    pub normalized: Normalized,
    pub substrate_term_mpa: f64,
    pub coating_term_mpa: f64,
    pub inferred_stress_mpa: f64,
    /// Fraction, not percent.
    pub inferred_shrinkage_fraction: f64,
    pub inferred_shrinkage_percent: f64,
    pub deflection_span_ratio: f64,
    pub combined_thickness_span_ratio: f64,
    pub apparent_substrate_ratio: bool,
    pub apparent_coating_ratio: bool,
    pub relatively_large_geometry: bool,
}
/// Exact published two-term expression (Janas 2022, rewritten with
/// dimensionless length ratios, not a thin-film Stoney approximation):
///
/// S = h*Es*t³/[3*L²*c*(t+c)*(1-νs)] + h*Ec*(t+c)/[L²*(1-νc)]
/// ε (%) = 100*S*(1-νc)/Ec
///
/// Inputs normalized to mm and MPa give S in MPa and ε as percent;
/// cancellation of the common length unit is explicit.
pub fn calculate(input: Input) -> Result<Receipt, Error> {
    let n = input.normalized()?;
    let h_l = n.deflection_mm / n.span_mm;
    let t = n.substrate_thickness_mm;
    let c = n.coating_thickness_mm;
    let sum = t + c;
    let sum_l = sum / n.span_mm;
    let substrate_term_mpa =
        n.substrate_modulus_mpa * h_l * (t / n.span_mm) * (t / c) * (t / sum) / (3. * (1. - n.substrate_poisson));
    let coating_term_mpa = n.coating_modulus_mpa * h_l * sum_l / (1. - n.coating_poisson);
    let inferred_stress_mpa = substrate_term_mpa + coating_term_mpa;
    let inferred_shrinkage_fraction = inferred_stress_mpa * (1. - n.coating_poisson) / n.coating_modulus_mpa;
    let inferred_shrinkage_percent = 100. * inferred_shrinkage_fraction;
    if ![
        h_l,
        sum_l,
        substrate_term_mpa,
        coating_term_mpa,
        inferred_stress_mpa,
        inferred_shrinkage_fraction,
        inferred_shrinkage_percent,
    ]
    .into_iter()
    .all(|v| v.is_finite() && v >= 0.)
        || (n.deflection_mm > 0.
            && (substrate_term_mpa == 0. || coating_term_mpa == 0. || inferred_shrinkage_fraction == 0.))
    {
        return Err(Error::Numerical);
    }
    Ok(Receipt {
        normalized: n,
        substrate_term_mpa,
        coating_term_mpa,
        inferred_stress_mpa,
        inferred_shrinkage_fraction,
        inferred_shrinkage_percent,
        deflection_span_ratio: h_l,
        combined_thickness_span_ratio: sum_l,
        apparent_substrate_ratio: n.substrate_poisson >= 0.5,
        apparent_coating_ratio: n.coating_poisson >= 0.5,
        relatively_large_geometry: h_l >= LARGE_RATIO_NOTICE || sum_l >= LARGE_RATIO_NOTICE,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mm(value: f64) -> Length {
        Length { value, unit: LengthUnit::Millimetre }
    }
    fn mpa(value: f64) -> Modulus {
        Modulus { value, unit: ModulusUnit::Megapascal }
    }
    fn synthetic() -> Input {
        Input {
            deflection: mm(0.2),
            span: mm(20.),
            substrate_thickness: mm(0.4),
            coating_thickness: mm(0.1),
            substrate_modulus: mpa(2500.),
            coating_modulus: mpa(1000.),
            substrate_poisson: 0.3,
            coating_poisson: 0.25,
        }
    }
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() <= 2e-13 * (a.abs().max(b.abs())).max(1e-20), "{a:.16e} != {b:.16e}");
    }
    #[test]
    fn exact_two_term_synthetic_paper_formula_and_percentage() {
        let input = synthetic();
        let r = calculate(input).unwrap();
        close(r.substrate_term_mpa, 16. / 21.);
        close(r.coating_term_mpa, 1. / 3.);
        close(r.inferred_stress_mpa, 23. / 21.);
        close(r.inferred_shrinkage_fraction, 23. / 28000.);
        close(r.inferred_shrinkage_percent, 23. / 280.);
        close(r.deflection_span_ratio, 0.01);
        close(r.combined_thickness_span_ratio, 0.025);
        assert!(!r.apparent_substrate_ratio && !r.apparent_coating_ratio && !r.relatively_large_geometry);
        let zero = calculate(Input { deflection: mm(0.), ..input }).unwrap();
        assert_eq!(zero.substrate_term_mpa, 0.);
        assert_eq!(zero.coating_term_mpa, 0.);
        assert_eq!(zero.inferred_stress_mpa, 0.);
        assert_eq!(zero.inferred_shrinkage_fraction, 0.);
        assert_eq!(zero.inferred_shrinkage_percent, 0.);
        let double = calculate(Input { deflection: mm(0.4), ..input }).unwrap();
        close(double.substrate_term_mpa, 2. * r.substrate_term_mpa);
        close(double.coating_term_mpa, 2. * r.coating_term_mpa);
        close(double.inferred_shrinkage_percent, 2. * r.inferred_shrinkage_percent);
    }
    #[test]
    fn mixed_units_and_common_length_scale_preserve_full_expression() {
        let input = synthetic();
        let base = calculate(input).unwrap();
        let mix = calculate(Input {
            deflection: Length { value: 200., unit: LengthUnit::Micrometre },
            span: Length { value: 2., unit: LengthUnit::Centimetre },
            substrate_thickness: Length { value: 0.0004, unit: LengthUnit::Metre },
            coating_thickness: Length { value: 100., unit: LengthUnit::Micrometre },
            substrate_modulus: Modulus { value: 2.5, unit: ModulusUnit::Gigapascal },
            coating_modulus: Modulus { value: 1_000_000., unit: ModulusUnit::Kilopascal },
            ..input
        })
        .unwrap();
        assert_eq!(mix.normalized, base.normalized);
        assert_eq!(mix, base);
        let pa =
            calculate(Input { coating_modulus: Modulus { value: 1_000_000_000., unit: ModulusUnit::Pascal }, ..input })
                .unwrap();
        close(pa.inferred_stress_mpa, base.inferred_stress_mpa);
        for scale in [0.01, 0.1, 1., 10., 100., 1000.] {
            let r = calculate(Input {
                deflection: mm(input.deflection.value * scale),
                span: mm(input.span.value * scale),
                substrate_thickness: mm(input.substrate_thickness.value * scale),
                coating_thickness: mm(input.coating_thickness.value * scale),
                ..input
            })
            .unwrap();
            close(r.substrate_term_mpa, base.substrate_term_mpa);
            close(r.coating_term_mpa, base.coating_term_mpa);
            close(r.inferred_stress_mpa, base.inferred_stress_mpa);
            close(r.inferred_shrinkage_percent, base.inferred_shrinkage_percent);
            close(r.combined_thickness_span_ratio, base.combined_thickness_span_ratio);
        }
        let both = calculate(Input { substrate_modulus: mpa(5000.), coating_modulus: mpa(2000.), ..input }).unwrap();
        close(both.inferred_stress_mpa, 2. * base.inferred_stress_mpa);
        close(both.inferred_shrinkage_percent, base.inferred_shrinkage_percent);
    }
    #[test]
    fn each_input_is_required_and_invalid_geometry_or_arithmetic_is_refused() {
        let base = synthetic();
        // Zero deflection is valid but cannot mask an independently bad input.
        let zero = Input { deflection: mm(0.), ..base };
        for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.1, MIN_LENGTH_MM / 2., MAX_LENGTH_MM * 2.] {
            assert_eq!(calculate(Input { deflection: mm(v), ..base }), Err(Error::Invalid(Field::Deflection)));
            assert_eq!(calculate(Input { span: mm(v), ..zero }), Err(Error::Invalid(Field::Span)));
            assert_eq!(
                calculate(Input { substrate_thickness: mm(v), ..zero }),
                Err(Error::Invalid(Field::SubstrateThickness))
            );
            assert_eq!(
                calculate(Input { coating_thickness: mm(v), ..zero }),
                Err(Error::Invalid(Field::CoatingThickness))
            );
        }
        assert_eq!(calculate(Input { span: mm(0.), ..zero }), Err(Error::Invalid(Field::Span)));
        assert_eq!(
            calculate(Input { substrate_thickness: mm(0.), ..zero }),
            Err(Error::Invalid(Field::SubstrateThickness))
        );
        assert_eq!(
            calculate(Input { coating_thickness: mm(0.), ..zero }),
            Err(Error::Invalid(Field::CoatingThickness))
        );
        for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1., 0., MIN_MODULUS_MPA / 2., MAX_MODULUS_MPA * 2.] {
            assert_eq!(
                calculate(Input { substrate_modulus: mpa(v), ..zero }),
                Err(Error::Invalid(Field::SubstrateModulus))
            );
            assert_eq!(
                calculate(Input { coating_modulus: mpa(v), ..zero }),
                Err(Error::Invalid(Field::CoatingModulus))
            );
        }
        for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1., 1., -2., 2.] {
            assert_eq!(calculate(Input { substrate_poisson: v, ..zero }), Err(Error::Invalid(Field::SubstratePoisson)));
            assert_eq!(calculate(Input { coating_poisson: v, ..zero }), Err(Error::Invalid(Field::CoatingPoisson)));
        }
        assert_eq!(calculate(Input { deflection: mm(20.), ..base }), Err(Error::DeflectionNotBelowSpan));
        assert_eq!(calculate(Input { substrate_thickness: mm(19.95), ..base }), Err(Error::ThicknessNotBelowSpan));
        assert_eq!(
            calculate(Input { deflection: Length { value: f64::MAX, unit: LengthUnit::Metre }, ..base }),
            Err(Error::Invalid(Field::Deflection))
        );
        assert_eq!(
            calculate(Input { deflection: Length { value: f64::MIN_POSITIVE, unit: LengthUnit::Micrometre }, ..base }),
            Err(Error::Invalid(Field::Deflection))
        );
    }
    #[test]
    fn apparent_poisson_and_large_geometry_notices_are_not_material_certification() {
        let base = synthetic();
        let r = calculate(Input { substrate_poisson: 0.6, coating_poisson: 0.5, ..base }).unwrap();
        assert!(r.apparent_substrate_ratio && r.apparent_coating_ratio);
        assert!(r.inferred_stress_mpa.is_finite() && r.inferred_shrinkage_percent > 0.);
        let auxetic = calculate(Input { substrate_poisson: -0.5, coating_poisson: -0.2, ..base }).unwrap();
        assert!(!auxetic.apparent_substrate_ratio && !auxetic.apparent_coating_ratio);
        let h = calculate(Input { deflection: mm(2.), ..base }).unwrap();
        assert!(h.relatively_large_geometry);
        let thick = calculate(Input { substrate_thickness: mm(2.), ..base }).unwrap();
        assert!(thick.relatively_large_geometry);
    }
    #[test]
    fn ratio_arithmetic_agrees_with_direct_published_expression() {
        let mut seed = 0x26ca92b40315u64;
        let mut unit = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (seed >> 32) as f64 / u32::MAX as f64
        };
        for _ in 0..3000 {
            let span = 10. + 990. * unit();
            let h = span * 0.5 * unit();
            let t = span * (0.00001 + 0.1 * unit());
            let c = span * (0.00001 + 0.1 * unit());
            let es = 10. + 100000. * unit();
            let ec = 10. + 100000. * unit();
            let ns = -0.9 + 1.8 * unit();
            let nc = -0.9 + 1.8 * unit();
            let r = calculate(Input {
                deflection: mm(h),
                span: mm(span),
                substrate_thickness: mm(t),
                coating_thickness: mm(c),
                substrate_modulus: mpa(es),
                coating_modulus: mpa(ec),
                substrate_poisson: ns,
                coating_poisson: nc,
            })
            .unwrap();
            let aa = h * es * t.powi(3) / (3. * span.powi(2) * c * (t + c) * (1. - ns));
            let bb = h * ec * (t + c) / (span.powi(2) * (1. - nc));
            close(r.substrate_term_mpa, aa);
            close(r.coating_term_mpa, bb);
            close(r.inferred_stress_mpa, aa + bb);
            close(r.inferred_shrinkage_percent, 100. * (aa + bb) * (1. - nc) / ec);
        }
    }
}
