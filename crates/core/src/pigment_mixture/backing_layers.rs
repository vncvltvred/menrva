//! Detached finite spectral underlayer, exact upper/lower effective K/S
//! sources. Reuses the existing pigment slab and Wet Strata two-port trace;
//! no reconstruction of the artwork, pigment identity, or interface optics.
use super::*;
use crate::wet_optics;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudyError {
    IncompatibleSources,
    Film(Error),
    Trace(wet_optics::Error),
}
impl fmt::Display for StudyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IncompatibleSources=>f.write_str("Separate optical layers need common length units and declared origin (both model or both declared measured)"),
            Self::Film(e)=>write!(f,"{e}"),
            Self::Trace(e)=>write!(f,"{e}"),
        }
    }
}
impl std::error::Error for StudyError {}

/// Per-band shares of unit incident diffuse energy. For the opaque lower
/// limit lower_loss includes all absorbed energy in that semi-infinite
/// layer, while the original physical support no longer receives flux.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shares {
    pub reflected: f64,
    pub upper_loss: f64,
    pub lower_loss: f64,
    pub support_loss: f64,
    pub balance_error: f64,
}
impl Shares {
    fn from_trace(f: wet_optics::Flux) -> Self {
        let [upper_loss, lower_loss] = f.loss;
        Self { reflected: f.reflected, upper_loss, lower_loss, support_loss: f.ground, balance_error: f.residual }
    }
    fn opaque_lower(f: wet_optics::Flux) -> Self {
        let [upper_loss, _] = f.loss;
        Self { reflected: f.reflected, upper_loss, lower_loss: f.ground, support_loss: 0., balance_error: f.residual }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandStudy {
    pub nm: u16,
    pub upper: Band,
    pub lower: Band,
    pub support: f64,
    /// Effective lower-layer return on the independently declared support
    /// or on ideal white, before the upper layer is placed over it.
    pub lower_return: f64,
    pub lower_on_white: f64,
    /// Undefined if the lower source is optically empty in this band.
    pub lower_infinite: Option<f64>,
    /// Actual modeled two finite layers on the selected support.
    pub finite: Shares,
    pub white: Shares,
    /// Upper alone, same selected opaque support, no lower layer.
    pub upper_only: Shares,
    /// Same finite upper but truly semi-infinite lower, not thickness=64.
    pub infinite: Option<Shares>,
}
impl BandStudy {
    pub fn white_minus_support(self) -> f64 {
        self.white.reflected - self.finite.reflected
    }
    pub fn finite_minus_infinite(self) -> Option<f64> {
        self.infinite.map(|x| self.finite.reflected - x.reflected)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Study {
    pub upper_thickness: f64,
    pub lower_thickness: f64,
    pub bands: Vec<BandStudy>,
    pub max_balance_error: f64,
}
impl Study {
    pub fn max_support_difference(&self) -> f64 {
        self.bands.iter().map(|b| b.white_minus_support().abs()).fold(0., f64::max)
    }
    pub fn max_limit_difference(&self) -> Option<f64> {
        self.bands.iter().filter_map(|b| b.finite_minus_infinite().map(f64::abs)).reduce(f64::max)
    }
    pub fn missing_limit_bands(&self) -> usize {
        self.bands.iter().filter(|b| b.infinite.is_none()).count()
    }
}

/// Exact admitted original CSV identity for study receipts. A virtual
/// snapshot has its existing profile/version and stored coefficients instead.
pub fn csv_source_sha256(slot: &crate::spectral_palette::Slot) -> Option<String> {
    use sha2::{Digest, Sha256};
    match slot.source() {
        crate::spectral_palette::SlotSource::Csv(bytes) => Some(format!("{:x}", Sha256::digest(bytes.as_ref()))),
        crate::spectral_palette::SlotSource::VirtualSnapshotV1 { .. } => None,
    }
}

/// Two specified, independent homogeneous diffuse film sources. Separate
/// formulation/method labels are allowed: these are stacked, never mixed.
/// Same units and origin status prevent silently treating virtual length as
/// physical mm or an authored coefficient as measured. No fitted or RGB
/// backing is inferred. Both supplied sources are borrowed, unchanged.
pub fn compare(
    upper: &Pigment,
    upper_d: f64,
    lower: &Pigment,
    lower_d: f64,
    support: &Spectrum,
) -> Result<Study, StudyError> {
    if upper.protocol().units() != lower.protocol().units() || upper.protocol().origin() != lower.protocol().origin() {
        return Err(StudyError::IncompatibleSources);
    }
    let top = film(upper.coefficients(), upper_d, &[0.; N]).map_err(StudyError::Film)?;
    let bottom = film(lower.coefficients(), lower_d, support).map_err(StudyError::Film)?;
    let bottom_white = film(lower.coefficients(), lower_d, &[1.; N]).map_err(StudyError::Film)?;
    let c = lower.coefficients();
    let infinite = c.absorption().iter().zip(c.scattering()).map(|(&k, &s)| infinite_band(k, s));
    let mut bands = Vec::with_capacity(N);
    let mut max_balance_error = 0.0_f64;
    for ((((((nm, u), l), g), r), w), limit) in wavelengths()
        .into_iter()
        .zip(top.bands)
        .zip(bottom.bands)
        .zip(support.iter().copied())
        .zip(bottom.reflectance)
        .zip(bottom_white.reflectance)
        .zip(infinite)
    {
        let trace = |under, rho| wet_optics::trace_symmetric(u, under, rho).map_err(StudyError::Trace);
        let finite = Shares::from_trace(trace(Some(l), g)?);
        let white = Shares::from_trace(trace(Some(l), 1.)?);
        let upper_only = Shares::from_trace(trace(None, g)?);
        let infinite = limit
            .map(|b| wet_optics::trace_symmetric_opaque_limit(u, b).map(Shares::opaque_lower))
            .transpose()
            .map_err(StudyError::Trace)?;
        for f in [Some(finite), Some(white), Some(upper_only), infinite].into_iter().flatten() {
            max_balance_error = max_balance_error.max(f.balance_error);
        }
        bands.push(BandStudy {
            nm,
            upper: u,
            lower: l,
            support: g,
            lower_return: r,
            lower_on_white: w,
            lower_infinite: limit.map(|b| b.reflectance),
            finite,
            white,
            upper_only,
            infinite,
        });
    }
    Ok(Study { upper_thickness: upper_d, lower_thickness: lower_d, bands, max_balance_error })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn model(name: &str, k: Spectrum, s: Spectrum) -> Pigment {
        Pigment::new(
            name,
            Protocol::new(Units::VirtualInverseLength, Origin::Model, "Virtual layer medium", name).unwrap(),
            Coefficients::new(k, s).unwrap(),
        )
        .unwrap()
    }
    fn plain(name: &str, k: f64, s: f64) -> Pigment {
        model(name, [k; N], [s; N])
    }
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 2e-10, "{a:.17} != {b:.17}");
    }
    fn closure(f: Shares) {
        let v = [f.reflected, f.upper_loss, f.lower_loss, f.support_loss];
        assert!(v.into_iter().all(|x| x.is_finite() && (0.0..=1.0).contains(&x)));
        near(v.iter().sum(), 1.);
        assert!(f.balance_error <= 2e-12);
    }
    #[test]
    fn spectral_layers_exact_nested_forward_and_passive_energy_on_nonwhite_and_white() {
        let top = model("Upper", std::array::from_fn(|i| 0.1 + i as f64 / 100.), [1.5; N]);
        let bottom = model("Lower", [0.4; N], std::array::from_fn(|i| 0.3 + i as f64 / 50.));
        let old = (top.clone(), bottom.clone());
        let g = std::array::from_fn(|i| 0.05 + 0.85 * i as f64 / (N - 1) as f64);
        let study = compare(&top, 0.25, &bottom, 0.7, &g).unwrap();
        assert_eq!((top.clone(), bottom.clone()), old);
        let lower = film(bottom.coefficients(), 0.7, &g).unwrap();
        let lower_white = film(bottom.coefficients(), 0.7, &[1.; N]).unwrap();
        let direct = film(top.coefficients(), 0.25, &lower.reflectance).unwrap();
        let direct_white = film(top.coefficients(), 0.25, &lower_white.reflectance).unwrap();
        let upper_alone = film(top.coefficients(), 0.25, &g).unwrap();
        let lim = bottom.coefficients().infinite_reflectance().map(Option::unwrap);
        let direct_limit = film(top.coefficients(), 0.25, &lim).unwrap();
        for (i, b) in study.bands.iter().enumerate() {
            near(b.lower_return, lower.reflectance[i]);
            near(b.lower_on_white, lower_white.reflectance[i]);
            near(b.finite.reflected, direct.reflectance[i]);
            near(b.white.reflected, direct_white.reflectance[i]);
            near(b.finite.upper_loss, direct.film_absorption[i]);
            near(b.finite.lower_loss + b.finite.support_loss, direct.backing_absorption[i]);
            near(b.upper_only.reflected, upper_alone.reflectance[i]);
            let limit = b.infinite.unwrap();
            near(limit.reflected, direct_limit.reflectance[i]);
            near(limit.lower_loss, direct_limit.backing_absorption[i]);
            assert_eq!(limit.support_loss, 0.);
            assert_eq!(b.white.support_loss, 0.);
            assert!(b.white_minus_support() >= -1e-12);
            for f in [b.finite, b.white, b.upper_only, limit] {
                closure(f);
            }
        }
        assert!(study.max_support_difference() > 0.);
        assert!(study.max_balance_error <= 2e-12);
    }
    #[test]
    fn spectral_layers_empty_lower_zero_thickness_and_identical_split_keep_semantics() {
        let a = plain("Layer", 0.8, 1.7);
        let empty = model(
            "Empty wavelength set",
            std::array::from_fn(|i| if i == 2 { 0.6 } else { 0. }),
            std::array::from_fn(|i| if i == 2 { 0.7 } else { 0. }),
        );
        let g = [0.28; N];
        let missing = compare(&a, 0.4, &empty, 64., &g).unwrap();
        assert_eq!(missing.missing_limit_bands(), N - 1);
        for (i, b) in missing.bands.iter().enumerate() {
            if i == 2 {
                assert!(b.infinite.is_some());
                continue;
            }
            assert!(b.infinite.is_none() && b.lower_infinite.is_none());
            near(b.lower_return, g[i]);
            near(b.finite.reflected, b.upper_only.reflected);
            assert_eq!(b.finite.lower_loss, 0.);
        }
        let zero = compare(&a, 0.4, &a, 0., &g).unwrap();
        for b in zero.bands {
            near(b.finite.reflected, b.upper_only.reflected);
            assert_eq!(b.finite.lower_loss, 0.);
        }
        let no_top = compare(&a, 0., &a, 0.7, &g).unwrap();
        let direct = film(a.coefficients(), 0.7, &g).unwrap();
        for (i, b) in no_top.bands.iter().enumerate() {
            near(b.finite.reflected, direct.reflectance[i]);
            near(b.finite.lower_loss, direct.film_absorption[i]);
            assert_eq!(b.finite.upper_loss, 0.);
        }
        let split = compare(&a, 0.4, &a, 0.7, &g).unwrap();
        let joined = film(a.coefficients(), 1.1, &g).unwrap();
        for (i, b) in split.bands.iter().enumerate() {
            near(b.finite.reflected, joined.reflectance[i]);
            near(b.finite.upper_loss + b.finite.lower_loss, joined.film_absorption[i]);
            near(b.finite.support_loss, joined.backing_absorption[i]);
        }
    }
    #[test]
    fn spectral_layers_semi_infinite_direct_loss_survives_rounded_white_and_ordinary_controls() {
        // Original synthetic uniform bands. Kubelka's Rinf = S/(K+S+q)
        // gives Ainf = (K+q)/(K+S+q), q=sqrt(K*(K+2S)).
        let clear = plain("Transparent upper", 0., 0.);
        let g = [0.37; N];
        let tiny = plain("Weak absorption", 1e-40, 1.);
        let b = compare(&clear, 0.4, &tiny, 0.6, &g).unwrap();
        let inf = b.bands[0].infinite.unwrap();
        assert_eq!(b.bands[0].lower_infinite, Some(1.));
        assert_eq!(inf.reflected, 1.);
        assert_eq!(1. - inf.reflected, 0.);
        let expected = 1.414213562373095e-20_f64;
        assert!((inf.lower_loss - expected).abs() <= 4e-36);
        assert_eq!(inf.upper_loss, 0.);
        assert_eq!(inf.support_loss, 0.);
        closure(inf);

        // A nontransparent upper delivers its actual transmitted
        // fraction into the semi-infinite lower; no unreturned support.
        let absorber = plain("Absorbing upper", std::f64::consts::LN_2, 0.);
        let b = compare(&absorber, 1., &tiny, 0.6, &g).unwrap();
        let inf = b.bands[0].infinite.unwrap();
        near(inf.reflected, 0.25);
        near(inf.upper_loss, 0.75);
        assert!((inf.lower_loss - expected * 0.5).abs() <= 3e-36);
        assert_eq!(inf.support_loss, 0.);
        closure(inf);

        // Exact transparent-upper limits; true conservative and empty
        // bands must never acquire a numerical absorption from rounding.
        for (k, s, rho, loss) in [(0., 1., 1., 0_f64), (-0., 1., 1., 0.), (1., 0., 0., 1.), (0.25, 1., 0.5, 0.5)] {
            let lower = plain("Ordinary lower", k, s);
            let b = compare(&clear, 0., &lower, 0.6, &g).unwrap();
            assert_eq!(b.bands[0].lower_infinite, Some(rho));
            let inf = b.bands[0].infinite.unwrap();
            assert_eq!((inf.reflected, inf.lower_loss, inf.upper_loss, inf.support_loss), (rho, loss, 0., 0.));
            assert_eq!(inf.lower_loss.to_bits(), loss.to_bits());
            closure(inf);
            let finite = film(lower.coefficients(), 0.6, &g).unwrap();
            near(b.bands[0].finite.reflected, finite.reflectance[0]);
            near(b.bands[0].finite.lower_loss, finite.film_absorption[0]);
            near(b.bands[0].finite.support_loss, finite.backing_absorption[0]);
        }
        let empty = compare(&clear, 0., &clear, 0.6, &g).unwrap();
        assert!(empty.bands.iter().all(|b| b.lower_infinite.is_none() && b.infinite.is_none()));

        for (k, s, expected) in
            [(f64::from_bits(1), 1e6, 3.1434555694052573e-165_f64), (1e6, 1e6, 0.7320508075688773_f64)]
        {
            let lower = plain("Extreme lower", k, s);
            let result = compare(&clear, 0., &lower, 0.6, &g).unwrap();
            let band = result.bands[0];
            assert_eq!(band.lower_infinite, lower.coefficients().infinite_reflectance()[0]);
            let inf = band.infinite.unwrap();
            assert!((inf.lower_loss / expected - 1.).abs() < 5e-15);
            closure(inf);
        }
        eprintln!(
            "PIGMENT SEMI-INFINITE DIRECT LOWER LOSS EXECUTED rounded white, exact zero, empty, ordinary and extreme"
        );
    }
    #[test]
    fn spectral_layers_finite_support_visibility_opaque_limits_and_layer_order() {
        let top = plain("Upper", 0.1, 0.9);
        let lower = plain("Lower", 0.8, 1.7);
        let g = [0.1; N];
        let thin = compare(&top, 0.2, &lower, 0.1, &g).unwrap();
        let thick = compare(&top, 0.2, &lower, 64., &g).unwrap();
        assert!(thin.max_support_difference() > 0.1);
        assert!(thin.max_limit_difference().unwrap() > 0.01);
        assert!(thick.max_support_difference() < 1e-12);
        assert!(thick.max_limit_difference().unwrap() < 1e-12);
        let rev = compare(&lower, 0.1, &top, 0.2, &g).unwrap();
        assert!((thin.bands[0].finite.reflected - rev.bands[0].finite.reflected).abs() > 1e-4);
        let scatter = plain("Pure scattering", 0., 1.);
        let slow = compare(&top, 0.2, &scatter, 64., &g).unwrap();
        assert_eq!(slow.bands[0].lower_infinite, Some(1.));
        assert!(slow.max_limit_difference().unwrap() > 1e-4, "thickness bound is not the infinite limit");
        let absorb = plain("Pure absorption", 2., 0.);
        let clear = plain("Optically empty upper", 0., 0.);
        let a = compare(&clear, 0.2, &absorb, 0.5, &g).unwrap();
        near(a.bands[0].finite.reflected, g[0] * (-2.0_f64).exp());
        assert_eq!(a.bands[0].lower_infinite, Some(0.));
        assert_eq!(a.bands[0].infinite.unwrap().lower_loss, 1.);
    }
    #[test]
    fn spectral_layers_require_compatible_units_and_passive_ground() {
        let a = plain("Model", 0.8, 1.7);
        let b = Pigment::new(
            "Separate declared",
            Protocol::new(Units::PerMillimeter, Origin::DeclaredMeasured, "Different medium", "Measured setup")
                .unwrap(),
            Coefficients::new([0.8; N], [1.7; N]).unwrap(),
        )
        .unwrap();
        let g = [0.7; N];
        assert_eq!(compare(&a, 0.5, &b, 0.5, &g), Err(StudyError::IncompatibleSources));
        assert!(compare(&b, 0.5, &b, 0.5, &g).is_ok());
        assert_eq!(compare(&a, -0.1, &a, 0.5, &g), Err(StudyError::Film(Error::Thickness)));
        assert_eq!(compare(&a, 0.5, &a, MAX_THICKNESS + 1., &g), Err(StudyError::Film(Error::Thickness)));
        assert_eq!(compare(&a, 0.5, &a, 0.5, &[f64::NAN; N]), Err(StudyError::Film(Error::Backing)));
    }
}
