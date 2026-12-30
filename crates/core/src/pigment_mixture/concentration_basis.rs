//! Detached concentration-basis comparison, not pigment identification
//! or a calibrated mass-specific mixing law. Compare applying the same
//! linear volume-additive K/S model to authored mass-number proxy parts
//! and to volumes converted from declared whole-constituent densities.
//! Dichter (2023) doi:10.82019/JAIC.3207, "Specifying concentration":
//! actual fitted mass/volume proxy formulations need separate calibration.

use super::{Coefficients, FilmResult, Mixture, N, Origin, Pigment, Portion, Protocol, Units};

pub const MAX_MASS_MG: u32 = 100_000;
pub const MAX_DENSITY_MG_ML: u32 = 10_000;
pub const MAX_DEPTH_MILLI: u32 = 64_000;
pub const MAX_BACKING_PERMILLE: u32 = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    pub mass_mg: [u32; 2],
    /// Bulk density of the complete respective coefficient constituent.
    /// Not the isolated dry pigment density unless the whole constituent
    /// actually is that material. Hypothetical for virtual model inputs.
    pub density_mg_ml: [u32; 2],
    pub depth_milli: u32,
    pub backing_permille: u32,
}
impl Default for Input {
    fn default() -> Self {
        Self { mass_mg: [1000, 1000], density_mg_ml: [1000, 2000], depth_milli: 1000, backing_permille: 0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Mass,
    Density,
    Conditions,
    Incompatible,
    Optical(super::Error),
}
impl From<super::Error> for Error {
    fn from(error: super::Error) -> Self {
        Self::Optical(error)
    }
}

/// Exact reduced homogeneous weighting integers. All raw cross-multiplied
/// volume weights are <= 1e9, so admitted parts (and sum) convert exactly
/// to f64. No intermediate m/rho rounding affects ratio construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts {
    values: [u64; 2],
}
impl Parts {
    fn new(values: [u64; 2]) -> Self {
        let [mut a, mut b] = values;
        while b != 0 {
            let t = a % b;
            a = b;
            b = t;
        }
        // The caller has checked that at least one mass is positive and
        // both densities positive, so gcd cannot be zero.
        Self { values: values.map(|v| v / a) }
    }
    pub fn values(self) -> [u64; 2] {
        self.values
    }
    pub fn fractions(self) -> [f64; 2] {
        let sum = self.values.iter().sum::<u64>() as f64;
        self.values.map(|v| v as f64 / sum)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Condition {
    pub parts: Parts,
    pub mixture: Mixture,
    pub film: FilmResult,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Study {
    pub input: Input,
    pub nominal_volume_ml: [f64; 2],
    pub mass_as_volume_proxy: Condition,
    pub density_converted: Condition,
}

pub fn compare(input: Input, pigments: [&Pigment; 2]) -> Result<Study, Error> {
    if input.mass_mg == [0, 0] || input.mass_mg.iter().any(|&n| n > MAX_MASS_MG) {
        return Err(Error::Mass);
    }
    if input.density_mg_ml.iter().any(|&n| n == 0 || n > MAX_DENSITY_MG_ML) {
        return Err(Error::Density);
    }
    if input.depth_milli > MAX_DEPTH_MILLI || input.backing_permille > MAX_BACKING_PERMILLE {
        return Err(Error::Conditions);
    }
    if pigments[0].protocol() != pigments[1].protocol() {
        return Err(Error::Incompatible);
    }
    let [ma, mb] = input.mass_mg.map(u64::from);
    let [ra, rb] = input.density_mg_ml.map(u64::from);
    let nominal_volume_ml = [ma as f64 / ra as f64, mb as f64 / rb as f64];
    let proxy = Parts::new([ma, mb]);
    // Normalize ideal additive volumes ma/ra, mb/rb by equivalent exact
    // cross-products. Both mass and density bounds make each <= 1e9.
    let converted = Parts::new([ma * rb, mb * ra]);
    let ground = [f64::from(input.backing_permille) / 1000.; N];
    let depth = f64::from(input.depth_milli) / 1000.;
    let build = |parts: Parts| -> Result<Condition, Error> {
        let portions = [
            Portion { pigment: pigments[0], volume: parts.values[0] as f64 },
            Portion { pigment: pigments[1], volume: parts.values[1] as f64 },
        ];
        let mixture = Mixture::new(&portions)?;
        let film = mixture.film(depth, &ground)?;
        Ok(Condition { parts, mixture, film })
    };
    let mass_as_volume_proxy = build(proxy)?;
    let density_converted = if proxy == converted { mass_as_volume_proxy.clone() } else { build(converted)? };
    Ok(Study { input, nominal_volume_ml, mass_as_volume_proxy, density_converted })
}

/// Original dimensionless K=0/S=0 and K=0/S=3 spectral control. No real
/// paint/pigment, concentration-dependent calibration or lookup density.
pub fn example() -> Result<[Pigment; 2], Error> {
    let p = Protocol::new(
        Units::VirtualInverseLength,
        Origin::Model,
        "Authored virtual two-component optical control", // i18n: literal — fixed model source provenance.
        "Declared additive volume K/S basis",             // i18n: literal — fixed model protocol provenance.
    )?;
    let p0 = Pigment::new(
        "Virtual nonabsorbing nonscattering constituent", // i18n: literal — authored source identity.
        p.clone(),
        Coefficients::new([0.; N], [0.; N])?,
    )?;
    let p1 = Pigment::new(
        "Virtual nonabsorbing scattering constituent", // i18n: literal — authored source identity.
        p,
        Coefficients::new([0.; N], [3.; N])?,
    )?;
    Ok([p0, p1])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 2e-14, "{a} != {b}");
    }
    #[test]
    fn gravimetric_volume_basis_exact_fractions_and_shared_film() {
        let [a, b] = example().unwrap();
        let input = Input::default();
        let study = compare(input, [&a, &b]).unwrap();
        assert_eq!(study.nominal_volume_ml, [1., 0.5]);
        assert_eq!(study.mass_as_volume_proxy.parts.values, [1, 1]);
        assert_eq!(study.density_converted.parts.values, [2, 1]);
        for j in 0..N {
            assert_eq!(study.mass_as_volume_proxy.mixture.coefficients().scattering()[j], 1.5);
            assert_eq!(study.density_converted.mixture.coefficients().scattering()[j], 1.);
            // Independent conservative layer: R=Sd/(1+Sd) at K=0
            // over black; for unit depth proxy R=3/5, volume R=1/2.
            close(study.mass_as_volume_proxy.film.reflectance[j], 0.6);
            close(study.density_converted.film.reflectance[j], 0.5);
            assert_eq!(study.mass_as_volume_proxy.film.film_absorption[j], 0.);
            assert_eq!(study.density_converted.film.film_absorption[j], 0.);
            close(study.mass_as_volume_proxy.film.backing_absorption[j], 0.4);
            close(study.density_converted.film.backing_absorption[j], 0.5);
        }
        let equal = compare(Input { density_mg_ml: [3000, 3000], ..input }, [&a, &b]).unwrap();
        assert_eq!(equal.mass_as_volume_proxy, equal.density_converted);
        let single = compare(Input { mass_mg: [0, 1000], ..input }, [&a, &b]).unwrap();
        assert_eq!(single.mass_as_volume_proxy, single.density_converted);
        assert_eq!(single.density_converted.parts.values, [0, 1]);
        let switched = compare(Input { density_mg_ml: [2000, 1000], ..input }, [&a, &b]).unwrap();
        assert_eq!(switched.density_converted.parts.values, [1, 2]);
        close(switched.density_converted.film.reflectance[0], 2. / 3.);
        let zero = compare(Input { depth_milli: 0, backing_permille: 375, ..input }, [&a, &b]).unwrap();
        assert!(zero.mass_as_volume_proxy.film.reflectance.iter().all(|&x| x == 0.375));
        assert_eq!(zero.mass_as_volume_proxy.film, zero.density_converted.film);
    }
    #[test]
    fn gravimetric_volume_basis_exact_range_and_incompatible_controls() {
        let [a, b] = example().unwrap();
        let input = Input::default();
        let edge =
            compare(Input { mass_mg: [MAX_MASS_MG, 1], density_mg_ml: [1, MAX_DENSITY_MG_ML], ..input }, [&a, &b])
                .unwrap();
        assert_eq!(edge.density_converted.parts.values, [1_000_000_000, 1]);
        assert!(edge.density_converted.parts.fractions()[1] > 0.);
        assert_eq!(compare(Input { mass_mg: [0, 0], ..input }, [&a, &b]), Err(Error::Mass));
        assert_eq!(compare(Input { mass_mg: [MAX_MASS_MG + 1, 1], ..input }, [&a, &b]), Err(Error::Mass));
        assert_eq!(compare(Input { density_mg_ml: [1000, 0], ..input }, [&a, &b]), Err(Error::Density));
        assert_eq!(
            compare(Input { density_mg_ml: [1000, MAX_DENSITY_MG_ML + 1], ..input }, [&a, &b]),
            Err(Error::Density)
        );
        assert_eq!(compare(Input { depth_milli: MAX_DEPTH_MILLI + 1, ..input }, [&a, &b]), Err(Error::Conditions));
        assert_eq!(
            compare(Input { backing_permille: MAX_BACKING_PERMILLE + 1, ..input }, [&a, &b]),
            Err(Error::Conditions)
        );
        let p =
            Protocol::new(Units::VirtualInverseLength, Origin::Model, "Different medium", "Different method").unwrap();
        let other = Pigment::new("Different", p, b.coefficients().clone()).unwrap();
        assert_eq!(compare(input, [&a, &other]), Err(Error::Incompatible));
        // Even zero-mass source A/B does not waive the worksheet's paired
        // declaration compatibility (distinct from ordinary Mixture).
        assert_eq!(compare(Input { mass_mg: [0, 1], ..input }, [&a, &other]), Err(Error::Incompatible));
    }
}
