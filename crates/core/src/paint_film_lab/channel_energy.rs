//! Detached steady-state opening-mode channel energy comparison. The
//! elastic-matched, perfectly bonded half-space geometry is fixed. No
//! nucleation law, evolving crack geometry, drying chemistry or canvas.
use std::{cmp::Ordering, fmt};

pub const Q: u32 = 1024;
pub const STRESS_SCALE: i32 = 10_000;
pub const RESISTANCE_SCALE: u32 = 1_000_000;
pub const MIN_MODULUS: u32 = Q / 16;
pub const MAX_MODULUS: u32 = 64 * Q;
pub const MIN_THICKNESS: u32 = Q / 16;
pub const MAX_THICKNESS: u32 = 16 * Q;
pub const MAX_STRESS_RATIO: i32 = 500;
pub const MAX_RESISTANCE: u32 = 64 * RESISTANCE_SCALE;

// Published approximate zero-mismatch coefficient Z=1.976. The decimal
// is represented exactly in the virtual arithmetic, not asserted to be
// an exact analytic coefficient or a calibrated material value.
pub const Z_NUM: u128 = 247;
pub const Z_DEN: u128 = 125;
const Q2: u128 = Q as u128 * Q as u128;
const S2: u128 = STRESS_SCALE as u128 * STRESS_SCALE as u128;
const R: u128 = RESISTANCE_SCALE as u128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Modulus,
    Thickness,
    Stress,
    Resistance,
}
impl Error {
    pub fn label(self) -> &'static str {
        match self {
            Self::Modulus => "Normalized plane-strain modulus is outside 1/16..64", // i18n: literal — core diagnostic, localized by the view.
            Self::Thickness => "Each normalized film thickness must be in 1/16..16", // i18n: literal — core diagnostic, localized by the view.
            Self::Stress => "Signed stress/modulus ratio must be in −500..500 basis points", // i18n: literal — core diagnostic, localized by the view.
            Self::Resistance => "Normalized fracture resistance must be positive and at most 64", // i18n: literal — core diagnostic, localized by the view.
        }
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}
impl std::error::Error for Error {}

/// An exact ratio in the declared virtual model. Fraction reduction is
/// solely for inspectable receipts; no classification uses rounded f64.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ratio {
    numerator: u128,
    denominator: u128,
}
impl Ratio {
    fn new(numerator: u128, denominator: u128) -> Self {
        debug_assert!(denominator > 0);
        let (mut a, mut b) = (numerator, denominator);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Self { numerator: numerator / a, denominator: denominator / a }
    }
    pub fn value(self) -> f64 {
        self.numerator as f64 / self.denominator as f64
    }
}
impl fmt::Display for Ratio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.numerator, self.denominator)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    /// Ebar / E_ref, Q10; Ebar is already the plane-strain modulus.
    pub modulus: u32,
    /// h / h_ref, Q10. The comparison does not assume an ordering.
    pub thickness: [u32; 2],
    /// Signed declared residual stress / Ebar, in basis points. This is
    /// not a free-shrinkage, measured strain or imposed drying coefficient.
    pub stress_ratio: i32,
    /// Gamma / (E_ref h_ref), in millionths.
    pub resistance: u32,
}
impl Default for Input {
    fn default() -> Self {
        Self { modulus: 8 * Q, thickness: [Q, 4 * Q], stress_ratio: 250, resistance: 19_760 }
    }
}
impl Input {
    fn validate(self) -> Result<(), Error> {
        if !(MIN_MODULUS..=MAX_MODULUS).contains(&self.modulus) {
            return Err(Error::Modulus);
        }
        if self.thickness.iter().any(|v| !(MIN_THICKNESS..=MAX_THICKNESS).contains(v)) {
            return Err(Error::Thickness);
        }
        if !(-MAX_STRESS_RATIO..=MAX_STRESS_RATIO).contains(&self.stress_ratio) {
            return Err(Error::Stress);
        }
        if !(1..=MAX_RESISTANCE).contains(&self.resistance) {
            return Err(Error::Resistance);
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Criterion {
    Below,
    Equal,
    Above,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Opening {
    /// Gss / (E_ref h_ref), not total stored energy.
    pub driving_energy: Ratio,
    /// Gss / Gamma, exact relative numerical criterion.
    pub driving_to_resistance: Ratio,
    pub criterion: Criterion,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Row {
    pub thickness: u32,
    /// Absence for compressive loading. At exactly zero stress the
    /// opening drive is exactly zero; no finite thickness threshold.
    pub opening: Option<Opening>,
    /// Ratio squared; square root is a display-only approximation to
    /// the alternative positive tensile stress/modulus threshold.
    pub critical_tension_squared: Ratio,
}
impl Row {
    pub fn critical_tension_above_limit(self) -> bool {
        let r = self.critical_tension_squared;
        r.numerator * S2 > r.denominator * MAX_STRESS_RATIO as u128 * MAX_STRESS_RATIO as u128
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Comparison {
    pub input: Input,
    pub rows: [Row; 2],
    /// Same declared tensile stress across thicknesses. None if zero or
    /// compression; not a finite threshold under those assumptions.
    pub critical_thickness: Option<Ratio>,
}
impl Comparison {
    pub fn critical_thickness_outside_limit(self) -> bool {
        self.critical_thickness.is_some_and(|h| {
            h.numerator * u128::from(Q) < h.denominator * u128::from(MIN_THICKNESS)
                || h.numerator * u128::from(Q) > h.denominator * u128::from(MAX_THICKNESS)
        })
    }
}

/// Eq. (1), Mei/Pang/Huang, DOI 10.1007/s10704-008-9205-7.
/// Gss = Z sigma^2 h / Ebar = Z Ebar r^2 h, r=sigma/Ebar.
/// Normalizing stresses by E_ref and lengths by h_ref leaves the same
/// expression for normalized energy Gss/(E_ref*h_ref). Exact u128
/// products are bounded by the validated declared integers (largest
/// cross-product < 10^25). Compression is not an opening-mode solution.
pub fn compare(input: Input) -> Result<Comparison, Error> {
    input.validate()?;
    let e = u128::from(input.modulus);
    let gamma = u128::from(input.resistance);
    let positive = input.stress_ratio >= 0;
    let r = u128::from(input.stress_ratio.unsigned_abs());
    let r2 = r * r;
    let rows = input.thickness.map(|thickness| {
        let h = u128::from(thickness);
        let critical_tension_squared = Ratio::new(gamma * Z_DEN * Q2, R * Z_NUM * e * h);
        let opening = positive.then(|| {
            let n = Z_NUM * e * h * r2;
            let d = Z_DEN * Q2 * S2;
            let driving_energy = Ratio::new(n, d);
            let ratio = Ratio::new(n * R, d * gamma);
            let criterion = match ratio.numerator.cmp(&ratio.denominator) {
                Ordering::Less => Criterion::Below,
                Ordering::Equal => Criterion::Equal,
                Ordering::Greater => Criterion::Above,
            };
            Opening { driving_energy, driving_to_resistance: ratio, criterion }
        });
        Row { thickness, opening, critical_tension_squared }
    });
    let critical_thickness =
        (input.stress_ratio > 0).then(|| Ratio::new(gamma * Z_DEN * u128::from(Q) * S2, R * Z_NUM * e * r2));
    Ok(Comparison { input, rows, critical_thickness })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn channel_energy_matched_film_thickness_ratio_and_exact_equality() {
        let input = Input::default();
        let c = compare(input).unwrap();
        assert_eq!(c.critical_thickness, Some(Ratio::new(2, 1)));
        assert_eq!(c.rows[0].opening.unwrap().driving_energy, Ratio::new(247, 25_000));
        assert_eq!(c.rows[1].opening.unwrap().driving_energy, Ratio::new(247, 6_250));
        assert_eq!(c.rows[0].opening.unwrap().driving_to_resistance, Ratio::new(1, 2));
        assert_eq!(c.rows[1].opening.unwrap().driving_to_resistance, Ratio::new(2, 1));
        assert_eq!(c.rows.map(|r| r.opening.unwrap().criterion), [Criterion::Below, Criterion::Above]);
        assert_eq!(c.rows[0].critical_tension_squared, Ratio::new(1, 800));
        assert_eq!(c.rows[1].critical_tension_squared, Ratio::new(1, 3200));
        let at = compare(Input { thickness: [2 * Q, 2 * Q + 1], ..input }).unwrap();
        assert_eq!(at.rows[0].opening.unwrap().criterion, Criterion::Equal);
        assert_eq!(at.rows[1].opening.unwrap().criterion, Criterion::Above);
        assert_eq!(at.rows[0].critical_tension_squared, Ratio::new(1, 1600));
        let just_under = compare(Input { thickness: [2 * Q - 1, Q], ..input }).unwrap();
        assert_eq!(just_under.rows[0].opening.unwrap().criterion, Criterion::Below);
        // At unchanged film and Ebar, halving stress quarters Gss.
        let half = compare(Input { stress_ratio: 125, ..input }).unwrap();
        assert_eq!(half.rows[1].opening.unwrap().driving_to_resistance, Ratio::new(1, 2));
        assert_eq!(half.critical_thickness, Some(Ratio::new(8, 1)));
    }
    #[test]
    fn channel_opening_refuses_compression_retains_exact_zero_and_checks_all_bounds() {
        let input = Input::default();
        let compression = compare(Input { stress_ratio: -250, ..input }).unwrap();
        assert!(compression.rows.iter().all(|r| r.opening.is_none()));
        assert_eq!(compression.critical_thickness, None);
        let zero = compare(Input { stress_ratio: 0, ..input }).unwrap();
        assert_eq!(zero.rows[0].opening.unwrap().driving_energy, Ratio::new(0, 1));
        assert_eq!(zero.rows[1].opening.unwrap().criterion, Criterion::Below);
        assert_eq!(zero.critical_thickness, None);
        assert_eq!(zero.rows[0].critical_tension_squared, compare(input).unwrap().rows[0].critical_tension_squared);
        assert_eq!(compare(Input { modulus: 0, ..input }), Err(Error::Modulus));
        assert_eq!(compare(Input { thickness: [Q, MIN_THICKNESS - 1], ..input }), Err(Error::Thickness));
        assert_eq!(compare(Input { stress_ratio: i32::MIN, ..input }), Err(Error::Stress));
        assert_eq!(compare(Input { resistance: 0, ..input }), Err(Error::Resistance));
        let extreme = compare(Input {
            modulus: MIN_MODULUS,
            thickness: [MIN_THICKNESS, MAX_THICKNESS],
            stress_ratio: 1,
            resistance: MAX_RESISTANCE,
        })
        .unwrap();
        assert!(extreme.critical_thickness_outside_limit());
        assert!(extreme.rows.iter().all(|r| r.critical_tension_above_limit()));
        let strong = compare(Input {
            modulus: MAX_MODULUS,
            thickness: [MIN_THICKNESS, MAX_THICKNESS],
            stress_ratio: MAX_STRESS_RATIO,
            resistance: 1,
        })
        .unwrap();
        assert!(strong.critical_thickness_outside_limit());
        assert!(strong.rows.iter().all(|r| !r.critical_tension_above_limit()));
        assert!(strong.rows.iter().all(|r| r.opening.unwrap().criterion == Criterion::Above));
    }
}
