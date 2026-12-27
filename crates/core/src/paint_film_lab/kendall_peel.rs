//! Detached Kendall (1975), J. Phys. D 8:1449–1452 Eq. (2) arithmetic.
//! An elastic, thin flexible strip against a rigid substrate under
//! constant tensile force. No material calibration, actual artwork,
//! adhesive test certification, failure forecast or treatment advice.
use std::{
    f64::consts::{FRAC_PI_2, PI},
    fmt,
};

pub const MIN_LENGTH_M: f64 = 1e-12;
pub const MAX_LENGTH_M: f64 = 1e3;
pub const MIN_MODULUS_PA: f64 = 1e-3;
pub const MAX_MODULUS_PA: f64 = 1e12;
pub const MIN_NONZERO_FORCE_N: f64 = 1e-15;
pub const MAX_FORCE_N: f64 = 1e12;
pub const MIN_NONZERO_ENERGY_J_M2: f64 = 1e-15;
pub const MAX_ENERGY_J_M2: f64 = 1e12;
pub const MIN_NONZERO_ANGLE_RAD: f64 = 1e-15;
/// Application diagnostics, not empirical validity thresholds.
pub const RELATIVE_THICKNESS_NOTICE: f64 = 0.1;
pub const STRAIN_NOTICE: f64 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dimension {
    Length,
    Modulus,
    Angle,
    Force,
    Energy,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Nanometre,
    Micrometre,
    Millimetre,
    Centimetre,
    Metre,
    Pascal,
    Kilopascal,
    Megapascal,
    Gigapascal,
    Degree,
    Radian,
    Micronewton,
    Millinewton,
    Newton,
    Kilonewton,
    MilliJoulePerSquareMetre,
    JoulePerSquareMetre,
    MilliNewtonPerMetre,
    NewtonPerMetre,
}
impl Unit {
    pub fn dimension(self) -> Dimension {
        match self {
            Self::Nanometre | Self::Micrometre | Self::Millimetre | Self::Centimetre | Self::Metre => Dimension::Length,
            Self::Pascal | Self::Kilopascal | Self::Megapascal | Self::Gigapascal => Dimension::Modulus,
            Self::Degree | Self::Radian => Dimension::Angle,
            Self::Micronewton | Self::Millinewton | Self::Newton | Self::Kilonewton => Dimension::Force,
            Self::MilliJoulePerSquareMetre
            | Self::JoulePerSquareMetre
            | Self::MilliNewtonPerMetre
            | Self::NewtonPerMetre => Dimension::Energy,
        }
    }
    pub fn for_dimension(d: Dimension) -> &'static [Self] {
        match d {
            Dimension::Length => &[Self::Nanometre, Self::Micrometre, Self::Millimetre, Self::Centimetre, Self::Metre],
            Dimension::Modulus => &[Self::Pascal, Self::Kilopascal, Self::Megapascal, Self::Gigapascal],
            Dimension::Angle => &[Self::Degree, Self::Radian],
            Dimension::Force => &[Self::Micronewton, Self::Millinewton, Self::Newton, Self::Kilonewton],
            Dimension::Energy => &[
                Self::MilliJoulePerSquareMetre,
                Self::JoulePerSquareMetre,
                Self::MilliNewtonPerMetre,
                Self::NewtonPerMetre,
            ],
        }
    }
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Nanometre => "nm",
            Self::Micrometre => "µm",
            Self::Millimetre => "mm",
            Self::Centimetre => "cm",
            Self::Metre => "m",
            Self::Pascal => "Pa", // i18n: literal
            Self::Kilopascal => "kPa",
            Self::Megapascal => "MPa",
            Self::Gigapascal => "GPa",
            Self::Degree => "°",
            Self::Radian => "rad",
            Self::Micronewton => "µN",
            Self::Millinewton => "mN",
            Self::Newton => "N",
            Self::Kilonewton => "kN",
            Self::MilliJoulePerSquareMetre => "mJ/m²",
            Self::JoulePerSquareMetre => "J/m²",
            Self::MilliNewtonPerMetre => "mN/m",
            Self::NewtonPerMetre => "N/m",
        }
    }
    fn to_si(self, value: f64) -> f64 {
        match self {
            Self::Nanometre => value * 1e-9,
            Self::Micrometre | Self::Micronewton => value * 1e-6,
            Self::Millimetre | Self::Millinewton | Self::MilliJoulePerSquareMetre | Self::MilliNewtonPerMetre => {
                value * 1e-3
            }
            Self::Centimetre => value * 1e-2,
            Self::Kilopascal | Self::Kilonewton => value * 1e3,
            Self::Megapascal => value * 1e6,
            Self::Gigapascal => value * 1e9,
            Self::Degree => match value {
                0. => 0.,
                90. => FRAC_PI_2,
                180. => PI,
                _ => value.to_radians(),
            },
            _ => value,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quantity {
    pub value: f64,
    pub unit: Unit,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Width,
    Thickness,
    Modulus,
    Angle,
    Force,
    Energy,
}
impl Field {
    pub const ALL: [Self; 6] = [Self::Width, Self::Thickness, Self::Modulus, Self::Angle, Self::Force, Self::Energy];
    pub fn dimension(self) -> Dimension {
        match self {
            Self::Width | Self::Thickness => Dimension::Length,
            Self::Modulus => Dimension::Modulus,
            Self::Angle => Dimension::Angle,
            Self::Force => Dimension::Force,
            Self::Energy => Dimension::Energy,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    WrongUnit(Field),
    Invalid(Field),
    NotThinStrip,
    Numerical,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongUnit(field) => write!(f, "Wrong dimension for strip input {field:?}"), // i18n: literal
            Self::Invalid(field) => write!(f, "Invalid strip input {field:?}"),               // i18n: literal
            Self::NotThinStrip => f.write_str("Strip thickness must be smaller than its width"), // i18n: literal
            Self::Numerical => f.write_str("Strip calculation outside numerical admission"),  // i18n: literal
        }
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strip {
    pub width: Quantity,
    pub thickness: Quantity,
    pub modulus: Quantity,
    pub angle: Quantity,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    EnergyFromForce(Quantity),
    ForceForEnergy(Quantity),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Input {
    pub strip: Strip,
    pub mode: Mode,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Normalized {
    pub width_m: f64,
    pub thickness_m: f64,
    pub modulus_pa: f64,
    pub angle_rad: f64,
}
impl Normalized {
    pub fn rigidity(self) -> f64 {
        self.modulus_pa * self.thickness_m
    }
    pub fn angular_factor(self) -> f64 {
        // 1-cos(theta) loses every significant digit at small angles.
        // Exact endpoint cases and a half-angle form avoid cancellation.
        if self.angle_rad == 0. {
            0.
        } else if self.angle_rad == FRAC_PI_2 {
            1.
        } else if self.angle_rad == PI {
            2.
        } else {
            let s = (self.angle_rad / 2.).sin();
            2. * s * s
        }
    }
}
impl Strip {
    pub fn normalized(self) -> Result<Normalized, Error> {
        let n = Normalized {
            width_m: admit(self.width, Field::Width)?,
            thickness_m: admit(self.thickness, Field::Thickness)?,
            modulus_pa: admit(self.modulus, Field::Modulus)?,
            angle_rad: admit(self.angle, Field::Angle)?,
        };
        if n.thickness_m >= n.width_m {
            return Err(Error::NotThinStrip);
        }
        Ok(n)
    }
}
fn admit(q: Quantity, f: Field) -> Result<f64, Error> {
    if q.unit.dimension() != f.dimension() {
        return Err(Error::WrongUnit(f));
    }
    if !q.value.is_finite() || q.value < 0. {
        return Err(Error::Invalid(f));
    }
    let (lo, hi, zero) = match f {
        Field::Width | Field::Thickness => (MIN_LENGTH_M, MAX_LENGTH_M, false),
        Field::Modulus => (MIN_MODULUS_PA, MAX_MODULUS_PA, false),
        Field::Angle => (MIN_NONZERO_ANGLE_RAD, PI, true),
        Field::Force => (MIN_NONZERO_FORCE_N, MAX_FORCE_N, true),
        Field::Energy => (MIN_NONZERO_ENERGY_J_M2, MAX_ENERGY_J_M2, true),
    };
    // Check authored angle upper bound before conversion as well.
    if f == Field::Angle && q.unit == Unit::Degree && q.value > 180. {
        return Err(Error::Invalid(f));
    }
    let v = q.unit.to_si(q.value);
    if !v.is_finite() || !((zero && q.value == 0.) || (lo..=hi).contains(&v)) {
        return Err(Error::Invalid(f));
    }
    Ok(if v == 0. { 0. } else { v })
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Inextensible {
    Finite {
        tension_n_m: f64,
        force_n: f64,
    },
    /// Positive target with zero peel angle; no finite geometry-only root.
    NoFiniteForce,
    /// Zero target and angle: geometry-only equation is 0=0 for all forces.
    Indeterminate,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Receipt {
    pub normalized: Normalized,
    pub rigidity_n_m: f64,
    pub angle_factor: f64,
    pub force_n: f64,
    pub tension_n_m: f64,
    pub tensile_strain: f64,
    pub tensile_stress_pa: f64,
    pub geometric_j_m2: f64,
    pub elastic_j_m2: f64,
    pub energy_j_m2: f64,
    /// None for zero total energy.
    pub elastic_share: Option<f64>,
    /// Explicit target and algebraic residual for inverse mode, not physical error.
    pub target_j_m2: Option<f64>,
    pub residual_j_m2: Option<f64>,
    pub inextensible: Option<Inextensible>,
    pub thickness_width_ratio: f64,
    pub relatively_thick: bool,
    pub relatively_large_strain: bool,
    pub zero_angle_limit: bool,
}
impl Input {
    pub fn calculate(self) -> Result<Receipt, Error> {
        let n = self.strip.normalized()?;
        let k = n.rigidity();
        let a = n.angular_factor();
        let (t, f, target, comparison) = match self.mode {
            Mode::EnergyFromForce(q) => {
                let force = admit(q, Field::Force)?;
                (force / n.width_m, force, None, None)
            }
            Mode::ForceForEnergy(q) => {
                let r = admit(q, Field::Energy)?;
                // Positive quadratic root, rationalized to avoid
                // subtracting nearly equal numbers. Angle-zero is the
                // explicit elastic mathematical limit, not a peel setup.
                let t = if r == 0. {
                    0.
                } else if a == 0. {
                    (2. * k * r).sqrt()
                } else {
                    2. * r / (a + a.hypot((2. * r / k).sqrt()))
                };
                let comparison = if a == 0. {
                    if r == 0. { Inextensible::Indeterminate } else { Inextensible::NoFiniteForce }
                } else {
                    let x = r / a;
                    Inextensible::Finite { tension_n_m: x, force_n: x * n.width_m }
                };
                (t, t * n.width_m, Some(r), Some(comparison))
            }
        };
        let strain = t / k;
        let stress = t / n.thickness_m;
        let geo = t * a;
        let elastic = (0.5 * t) * strain;
        let energy = geo + elastic;
        let ratio = n.thickness_m / n.width_m;
        let residual = target.map(|r| energy - r);
        let share = (energy > 0.).then(|| elastic / energy);
        if [k, a, t, f, strain, stress, geo, elastic, energy, ratio].into_iter().any(|x| !x.is_finite() || x < 0.)
            || residual.is_some_and(|x| !x.is_finite())
            || share.is_some_and(|x| !(0. ..=1.).contains(&x))
            || comparison.is_some_and(|c| match c {
                Inextensible::Finite { tension_n_m, force_n } => {
                    !tension_n_m.is_finite() || !force_n.is_finite() || tension_n_m < 0. || force_n < 0.
                }
                _ => false,
            })
        {
            return Err(Error::Numerical);
        }
        Ok(Receipt {
            normalized: n,
            rigidity_n_m: k,
            angle_factor: a,
            force_n: f,
            tension_n_m: t,
            tensile_strain: strain,
            tensile_stress_pa: stress,
            geometric_j_m2: geo,
            elastic_j_m2: elastic,
            energy_j_m2: energy,
            elastic_share: share,
            target_j_m2: target,
            residual_j_m2: residual,
            inextensible: comparison,
            thickness_width_ratio: ratio,
            relatively_thick: ratio >= RELATIVE_THICKNESS_NOTICE,
            relatively_large_strain: strain >= STRAIN_NOTICE,
            zero_angle_limit: n.angle_rad == 0.,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn q(v: f64, unit: Unit) -> Quantity {
        Quantity { value: v, unit }
    }
    fn specimen(angle: f64, unit: Unit) -> Strip {
        Strip {
            width: q(20., Unit::Millimetre),
            thickness: q(100., Unit::Micrometre),
            modulus: q(10., Unit::Megapascal),
            angle: q(angle, unit),
        }
    }
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() <= 2e-14 * (a.abs().max(b.abs()).max(f64::MIN_POSITIVE)), "{a:e} {b:e}");
    }
    #[test]
    fn exact_synthetic_forward_inverse_and_units() {
        let strip = specimen(90., Unit::Degree);
        let a = Input { strip, mode: Mode::EnergyFromForce(q(1., Unit::Newton)) }.calculate().unwrap();
        near(a.rigidity_n_m, 1000.);
        near(a.tension_n_m, 50.);
        near(a.tensile_strain, 0.05);
        near(a.tensile_stress_pa, 500000.);
        assert_eq!(a.angle_factor, 1.);
        near(a.geometric_j_m2, 50.);
        near(a.elastic_j_m2, 1.25);
        near(a.energy_j_m2, 51.25);
        let b =
            Input { strip, mode: Mode::ForceForEnergy(q(51250., Unit::MilliJoulePerSquareMetre)) }.calculate().unwrap();
        near(b.force_n, 1.);
        near(b.energy_j_m2, 51.25);
        assert!(b.residual_j_m2.unwrap().abs() < 1e-11);
        assert!(!b.relatively_large_strain && !b.relatively_thick);
        let c = Input {
            strip: Strip {
                width: q(0.02, Unit::Metre),
                thickness: q(0.01, Unit::Centimetre),
                modulus: q(0.01, Unit::Gigapascal),
                angle: q(FRAC_PI_2, Unit::Radian),
            },
            mode: Mode::ForceForEnergy(q(51.25, Unit::NewtonPerMetre)),
        }
        .calculate()
        .unwrap();
        near(c.force_n, b.force_n);
        near(c.rigidity_n_m, b.rigidity_n_m);
        near(c.energy_j_m2, b.energy_j_m2);
        assert_eq!(c.angle_factor, b.angle_factor);
        let d = Input { strip, mode: Mode::EnergyFromForce(q(1000., Unit::Millinewton)) }.calculate().unwrap();
        assert_eq!(d, a);
    }
    #[test]
    fn zero_parallel_limit_and_zero_energy_are_distinct() {
        let strip = specimen(0., Unit::Degree);
        let a = Input { strip, mode: Mode::ForceForEnergy(q(5., Unit::JoulePerSquareMetre)) }.calculate().unwrap();
        near(a.tension_n_m, 100.);
        near(a.force_n, 2.);
        assert_eq!(a.geometric_j_m2, 0.);
        near(a.elastic_j_m2, 5.);
        assert_eq!(a.elastic_share, Some(1.));
        assert_eq!(a.inextensible, Some(Inextensible::NoFiniteForce));
        assert!(a.zero_angle_limit);
        let b = Input { strip, mode: Mode::ForceForEnergy(q(-0., Unit::MilliNewtonPerMetre)) }.calculate().unwrap();
        assert_eq!(b.force_n.to_bits(), 0.0_f64.to_bits());
        assert_eq!(b.energy_j_m2, 0.);
        assert_eq!(b.elastic_share, None);
        assert_eq!(b.inextensible, Some(Inextensible::Indeterminate));
        let c = Input { strip: specimen(180., Unit::Degree), mode: Mode::EnergyFromForce(q(1., Unit::Newton)) }
            .calculate()
            .unwrap();
        assert_eq!(c.angle_factor, 2.);
        near(c.geometric_j_m2, 100.);
        near(c.elastic_j_m2, 1.25);
        let d =
            Input { strip: specimen(180., Unit::Degree), mode: Mode::ForceForEnergy(q(0., Unit::JoulePerSquareMetre)) }
                .calculate()
                .unwrap();
        assert_eq!(d.inextensible, Some(Inextensible::Finite { tension_n_m: 0., force_n: 0. }));
    }
    #[test]
    fn shallow_angle_and_rigid_limit_do_not_cancel() {
        let a = Input { strip: specimen(1e-12, Unit::Radian), mode: Mode::EnergyFromForce(q(1., Unit::Newton)) }
            .calculate()
            .unwrap();
        assert!(a.angle_factor > 0.);
        near(a.angle_factor, 0.5e-24);
        assert!(a.geometric_j_m2 > 0.);
        let strip = Strip {
            width: q(10., Unit::Millimetre),
            thickness: q(1., Unit::Millimetre),
            modulus: q(1e12, Unit::Pascal),
            angle: q(180., Unit::Degree),
        };
        let b = Input { strip, mode: Mode::ForceForEnergy(q(1e-12, Unit::JoulePerSquareMetre)) }.calculate().unwrap();
        assert!(b.tension_n_m > 0.);
        near(b.tension_n_m, 5e-13);
        near(b.energy_j_m2, 1e-12);
        let Inextensible::Finite { force_n, .. } = b.inextensible.unwrap() else {
            panic!("finite comparison");
        };
        near(force_n, b.force_n);
    }
    #[test]
    fn input_refusals_and_explicit_model_diagnostics() {
        let strip = specimen(90., Unit::Degree);
        assert_eq!(
            Input { strip, mode: Mode::EnergyFromForce(q(1., Unit::Pascal)) }.calculate(),
            Err(Error::WrongUnit(Field::Force))
        );
        assert_eq!(
            Input { strip, mode: Mode::ForceForEnergy(q(-1., Unit::JoulePerSquareMetre)) }.calculate(),
            Err(Error::Invalid(Field::Energy))
        );
        for angle in [f64::NAN, f64::INFINITY, -1., 180.0001, 1e-20] {
            assert_eq!(
                Input { strip: specimen(angle, Unit::Degree), mode: Mode::EnergyFromForce(q(1., Unit::Newton)) }
                    .calculate(),
                Err(Error::Invalid(Field::Angle))
            );
        }
        assert_eq!(Strip { width: q(0., Unit::Metre), ..strip }.normalized(), Err(Error::Invalid(Field::Width)));
        assert_eq!(Strip { thickness: strip.width, ..strip }.normalized(), Err(Error::NotThinStrip));
        let a = Input {
            strip: Strip { thickness: q(3., Unit::Millimetre), ..strip },
            mode: Mode::EnergyFromForce(q(1., Unit::Newton)),
        }
        .calculate()
        .unwrap();
        assert!(a.relatively_thick);
        let b = Input { strip, mode: Mode::EnergyFromForce(q(20., Unit::Newton)) }.calculate().unwrap();
        assert!(b.relatively_large_strain);
    }
    #[test]
    fn seeded_roundtrips_scale_and_angle_monotonicity() {
        let mut s = 0x950f_aa4du32;
        let mut draw = || {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            f64::from(s) / f64::from(u32::MAX)
        };
        for _ in 0..3000 {
            let w = 0.001 + draw() * 0.1;
            let d = w * (0.0001 + draw() * 0.01);
            let e = 1e5 * 10f64.powf(4. * draw());
            let theta = draw() * 180.;
            let target = 1e-3 * 10f64.powf(6. * draw());
            let strip = Strip {
                width: q(w, Unit::Metre),
                thickness: q(d, Unit::Metre),
                modulus: q(e, Unit::Pascal),
                angle: q(theta, Unit::Degree),
            };
            let inverse =
                Input { strip, mode: Mode::ForceForEnergy(q(target, Unit::JoulePerSquareMetre)) }.calculate().unwrap();
            near(inverse.energy_j_m2, target);
            let forward =
                Input { strip, mode: Mode::EnergyFromForce(q(inverse.force_n, Unit::Newton)) }.calculate().unwrap();
            near(forward.energy_j_m2, target);
            near(forward.tension_n_m, inverse.tension_n_m);
            let scaled = Input {
                strip: Strip { width: q(10. * w, Unit::Metre), ..strip },
                mode: Mode::ForceForEnergy(q(target, Unit::JoulePerSquareMetre)),
            }
            .calculate()
            .unwrap();
            near(scaled.force_n, 10. * inverse.force_n);
            near(scaled.tension_n_m, inverse.tension_n_m);
            let steeper = Input {
                strip: Strip { angle: q(theta + (180. - theta) / 2., Unit::Degree), ..strip },
                mode: Mode::ForceForEnergy(q(target, Unit::JoulePerSquareMetre)),
            }
            .calculate()
            .unwrap();
            assert!(steeper.tension_n_m <= inverse.tension_n_m * (1. + 1e-14));
        }
    }
}
