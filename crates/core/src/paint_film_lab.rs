//! Read-only Paint Film Lab: hypothetical independent linear-sRGB bands,
//! idealized diffuse two-flux slabs, a normal-incidence clear interface and
//! explicit virtual rewet states. No measured pigment, physical recipe,
//! calibrated surface, canvas mutation, profile inference or file I/O.
use std::fmt;

/// Detached quasistatic cylindrical pore entry and displacement history.
pub mod capillary_hysteresis;
/// Detached matched-elastic existing channel crack energy comparison.
pub mod channel_energy;
/// Detached equal-volume spherical-cap contact-line geometry.
pub mod contact_line;
/// Detached exact prescribed evaporation and counterflow ledger.
pub mod counterflow;
/// Detached closed-grid curvature-energy relaxation experiment.
pub mod curvature;
/// Detached local characteristic curve from declared relative exposure/density pairs.
pub mod cyanotype_curve;
/// Detached directional brushstroke highlight and virtual energy envelope.
pub mod directional_gloss;
/// Detached evaporation-induced concentration and local mobility study.
pub mod drying_skin;
/// Detached exact reversible pigment cluster population study.
pub mod flocculation;
/// Detached angular smooth dielectric reflection and ideal analyzer study.
pub mod fresnel_polarization;
/// Detached analytical capillary and normal-gravity harmonic leveling.
pub mod harmonic_leveling;
/// Detached flat aligned orthotropic moisture-strain restraint trial.
pub mod hygroelastic;
/// Detached dimensional thin flexible-strip energy balance.
pub mod kendall_peel;
/// Detached finite surface admission and anisotropic lateral paper-pore transport.
pub mod lateral_paper;
/// Detached area-weighted surface-tension-gradient and tracer study.
pub mod marangoni;
/// Detached matched-half-average one-axis preferred-strain curl study.
pub mod moisture_curl;
/// Detached two-state paper dimension/coordinate strain arithmetic.
pub mod paper_strain;
/// Detached independent Rayleigh sphere spectral scattering.
pub mod rayleigh_particles;
/// Detached finite tensile ramp and held-strain relaxation.
pub mod relaxation;
/// Detached evaporative radial pigment redistribution and deposition.
pub mod rim_deposit;
/// Independent explicit virtual gravity/yield material-flow study.
pub mod sag;
/// Detached dilute sedimentation–diffusion equilibrium in a finite column.
pub mod sediment_equilibrium;
/// Detached pigment sedimentation and counter-displacement storage column.
pub mod settling;
/// Detached virtual elastic shrinkage and restraint comparison.
pub mod shrinkage;
/// Detached user-supplied specimen bending inference from published equations.
pub mod specimen_bending;
/// Independent reversible structure/viscosity history study.
pub mod thixotropy;
/// Detached finite-source capillary uptake comparison.
pub mod uptake;
/// Detached elastic half-space infinitesimal wrinkle stability.
pub mod wrinkling;

pub const MAX_COEFFICIENT: f64 = 64.0;
pub const MAX_THICKNESS: f64 = 16.0;
pub const MAX_VIRTUAL_AMOUNT: f64 = 64.0;
const EPS: f64 = 1.0e-12;

/// Three independent illustrative absorption and scattering coefficients in
/// virtual inverse-thickness units. These are not spectral measurements or
/// K/S constants of named real pigments. Coverage is geometric area, separate
/// from optical transmission and film thickness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Film {
    pub absorption: [f64; 3],
    pub scattering: [f64; 3],
    pub thickness: f64,
    pub coverage: f64,
}
impl Default for Film {
    fn default() -> Self {
        Self { absorption: [0.25, 1.0, 2.0], scattering: [1., 1., 1.], thickness: 1., coverage: 1. }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabError {
    InvalidCoefficient,
    InvalidThickness,
    InvalidCoverage,
    InvalidBacking,
    InvalidIndex,
    InvalidTransmission,
    InvalidFraction,
    FullCoverageRequired,
    InvalidAmount,
    NonPhysicalResult,
}
impl fmt::Display for LabError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidCoefficient => "Illustrative coefficients must be finite in 0..64",
            Self::InvalidThickness => "Virtual thickness must be finite in 0..16",
            Self::InvalidCoverage => "Geometric coverage must be finite in 0..1",
            Self::InvalidBacking => "Linear reference channels must be finite in 0..1",
            Self::InvalidIndex => "Illustrative dielectric indices must be finite in 1..4",
            Self::InvalidTransmission => "One-way transmission must be finite in 0..1",
            Self::InvalidFraction => "Area or lift fraction must be finite in 0..1",
            Self::FullCoverageRequired => "Ordered homogeneous films require full coverage",
            Self::InvalidAmount => "Virtual amounts must be finite in 0..64; initial water must be positive",
            Self::NonPhysicalResult => "Numerical optical result outside its bounded model",
        })
    }
}
impl std::error::Error for LabError {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpticalBand {
    /// Diffuse reflection from one isolated symmetric slab.
    pub reflectance: f64,
    /// Diffuse transmission through that slab once.
    pub transmittance: f64,
    /// Direct absorbed incident energy, not a subtractive R/T residual.
    pub absorption: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackingStudy {
    pub bands: [OpticalBand; 3],
    /// Full-film idealized reflected values over pure black / pure white.
    pub dark_full: [f64; 3],
    pub light_full: [f64; 3],
    /// Geometric area mixture of uncovered backing and full-film result.
    pub dark_covered: [f64; 3],
    pub light_covered: [f64; 3],
    /// Ratio Y on dark and light backing, not universal physical opacity.
    /// None when white-backed Y is zero.
    pub hiding_ratio_full: Option<f64>,
    pub hiding_ratio_covered: Option<f64>,
    /// White-backed Y minus black-backed Y; zero = same Y over both.
    pub delta_y_full: f64,
    pub delta_y_covered: f64,
    pub coverage: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InterfaceStudy {
    /// Scalar normal-incidence boundary reflectance of lossless dielectric
    /// indices (not angular gloss, roughness or a full surface BRDF).
    pub f0: f64,
    /// Surface contribution in each illustrative band.
    pub surface: [f64; 3],
    /// Backing reflection that returns through the interface including
    /// idealized incoherent repeated passes and one-way transmission.
    pub body: [f64; 3],
    pub total: [f64; 3],
    pub loss: [f64; 3],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrderStudy {
    pub a_over_ground: [f64; 3],
    pub b_over_ground: [f64; 3],
    /// Full films over the same chosen opaque virtual backing.
    pub a_over_b: [f64; 3],
    pub b_over_a: [f64; 3],
    /// Separate A/B patches averaged in linear light by exact area fraction.
    /// Not an intimate mixture of pigments or an ordered film.
    pub spatial_mix: [f64; 3],
    pub mosaic_fraction: f64,
    /// Y(A over B) minus Y(B over A); not an aesthetic score.
    pub delta_y_order: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MediumState {
    pub water: f64,
    pub suspended: f64,
    pub deposited: f64,
    pub locked: f64,
}
impl MediumState {
    pub fn pigment(self) -> f64 {
        self.suspended + self.deposited + self.locked
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RewetStudy {
    pub initial: MediumState,
    pub rewettable_dry: MediumState,
    pub locked_dry: MediumState,
    pub rewettable_after: MediumState,
    pub locked_after: MediumState,
    pub evaporated_water: f64,
    pub supplied_water: f64,
    pub lift_fraction: f64,
}

fn inside(v: f64, min: f64, max: f64) -> bool {
    v.is_finite() && (min..=max).contains(&v)
}
fn unit(v: f64) -> bool {
    inside(v, 0., 1.)
}
fn triple_unit(v: [f64; 3]) -> bool {
    v.into_iter().all(unit)
}
fn pair_map<T: Copy, U: Copy, V>([a, b, c]: [T; 3], [x, y, z]: [U; 3], mut f: impl FnMut(T, U) -> V) -> [V; 3] {
    [f(a, x), f(b, y), f(c, z)]
}
fn y([r, g, b]: [f64; 3]) -> f64 {
    (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0., 1.)
}
fn ratio(dark: [f64; 3], light: [f64; 3]) -> Option<f64> {
    let light = y(light);
    if light == 0. { None } else { Some((y(dark) / light).clamp(0., 1.)) }
}
fn bounded(v: f64) -> Result<f64, LabError> {
    if inside(v, -EPS, 1. + EPS) { Ok(v.clamp(0., 1.)) } else { Err(LabError::NonPhysicalResult) }
}
impl Film {
    pub fn validate(self) -> Result<(), LabError> {
        if !self.absorption.into_iter().chain(self.scattering).all(|v| inside(v, 0., MAX_COEFFICIENT)) {
            return Err(LabError::InvalidCoefficient);
        }
        if !inside(self.thickness, 0., MAX_THICKNESS) {
            return Err(LabError::InvalidThickness);
        }
        if !unit(self.coverage) {
            return Err(LabError::InvalidCoverage);
        }
        Ok(())
    }
    /// Ideal symmetric diffuse two-flux slab, finite optical thickness with
    /// no boundary Fresnel, directional scattering or spectral identification.
    /// For positive K,S, q=sqrt(K*(K+2S)); u=tanh(q*d)/q. The q=0 limit
    /// u=d is continuous. R=S*u/(1+(K+S)*u), T=sech(q*d)/(1+(K+S)*u).
    pub fn bands(self) -> Result<[OpticalBand; 3], LabError> {
        self.validate()?;
        let [kr, kg, kb] = self.absorption;
        let [sr, sg, sb] = self.scattering;
        Ok([slab(kr, sr, self.thickness)?, slab(kg, sg, self.thickness)?, slab(kb, sb, self.thickness)?])
    }
}
fn slab(k: f64, s: f64, d: f64) -> Result<OpticalBand, LabError> {
    // Same bounded diffuse mathematics, not shared spectral source data.
    // Film::validate has already admitted this smaller virtual domain.
    let b = crate::pigment_mixture::slab(k, s, d).map_err(|_| LabError::NonPhysicalResult)?;
    if (b.reflectance + b.transmittance + b.absorption - 1.).abs() > EPS {
        return Err(LabError::NonPhysicalResult);
    }
    Ok(OpticalBand { reflectance: b.reflectance, transmittance: b.transmittance, absorption: b.absorption })
}
fn backed(b: OpticalBand, rho: f64) -> Result<f64, LabError> {
    // Symmetric diffuse layer on an opaque backing, including the internal
    // geometric series. At exact R=rho=1 and T=0 the substrate is hidden.
    let denom = 1. - b.reflectance * rho;
    if denom == 0. && b.transmittance == 0. {
        return Ok(1.);
    }
    if denom <= 0. {
        return Err(LabError::NonPhysicalResult);
    }
    bounded(b.reflectance + b.transmittance * b.transmittance * rho / denom)
}
fn full(bands: [OpticalBand; 3], rho: [f64; 3]) -> Result<[f64; 3], LabError> {
    if !triple_unit(rho) {
        return Err(LabError::InvalidBacking);
    }
    let [r, g, b] = pair_map(bands, rho, backed);
    Ok([r?, g?, b?])
}
fn area_mix(a: [f64; 3], b: [f64; 3], a_fraction: f64) -> [f64; 3] {
    pair_map(a, b, |x, y| x * a_fraction + y * (1. - a_fraction))
}
/// Two-backing virtual drawdown and separate geometric coverage. No actual
/// white/black paint sample or named pigment is inferred from these values.
pub fn hiding_study(film: Film) -> Result<BackingStudy, LabError> {
    let bands = film.bands()?;
    let dark_full = full(bands, [0.; 3])?;
    let light_full = full(bands, [1.; 3])?;
    let dark_covered = area_mix(dark_full, [0.; 3], film.coverage);
    let light_covered = area_mix(light_full, [1.; 3], film.coverage);
    Ok(BackingStudy {
        bands,
        dark_full,
        light_full,
        dark_covered,
        light_covered,
        hiding_ratio_full: ratio(dark_full, light_full),
        hiding_ratio_covered: ratio(dark_covered, light_covered),
        delta_y_full: (y(light_full) - y(dark_full)).max(0.),
        delta_y_covered: (y(light_covered) - y(dark_covered)).max(0.),
        coverage: film.coverage,
    })
}
/// Standalone toy dielectric boundary. Real surfaces require angle,
/// polarization, roughness/BRDF and optical material data; this is not gloss
/// prediction. `one_way` is illustrative internal channel attenuation.
pub fn interface_study(n1: f64, n2: f64, one_way: [f64; 3], backing: [f64; 3]) -> Result<InterfaceStudy, LabError> {
    if !inside(n1, 1., 4.) || !inside(n2, 1., 4.) {
        return Err(LabError::InvalidIndex);
    }
    if !triple_unit(one_way) {
        return Err(LabError::InvalidTransmission);
    }
    if !triple_unit(backing) {
        return Err(LabError::InvalidBacking);
    }
    let f = ((n2 - n1) / (n2 + n1)).powi(2);
    // Reversible normal boundary; T=1-F. Internal backing return q includes
    // two one-way attenuations. F is below 1 for our declared index range.
    let q = pair_map(one_way, backing, |t, r| t * t * r);
    let [r, g, b] = q.map(|v| bounded((1. - f) * (1. - f) * v / (1. - f * v)));
    let body = [r?, g?, b?];
    let [r, g, b] = body.map(|v| bounded(f + v));
    let total = [r?, g?, b?];
    Ok(InterfaceStudy { f0: f, surface: [f; 3], body, total, loss: total.map(|v| 1. - v) })
}
/// Ordered full-coverage symmetric layers, plus a physically distinct
/// electronic area average of separately rendered patches. We do not infer
/// the microgeometry/correlation of overlapping partial coverage.
pub fn order_study(a: Film, b: Film, backing: [f64; 3], mosaic_fraction: f64) -> Result<OrderStudy, LabError> {
    a.validate()?;
    b.validate()?;
    if a.coverage != 1. || b.coverage != 1. {
        return Err(LabError::FullCoverageRequired);
    }
    if !unit(mosaic_fraction) {
        return Err(LabError::InvalidFraction);
    }
    let aa = a.bands()?;
    let bb = b.bands()?;
    let a_over_ground = full(aa, backing)?;
    let b_over_ground = full(bb, backing)?;
    let a_over_b = full(aa, b_over_ground)?;
    let b_over_a = full(bb, a_over_ground)?;
    let spatial_mix = area_mix(a_over_ground, b_over_ground, mosaic_fraction);
    Ok(OrderStudy {
        a_over_ground,
        b_over_ground,
        a_over_b,
        b_over_a,
        spatial_mix,
        mosaic_fraction,
        delta_y_order: y(a_over_b) - y(b_over_a),
    })
}
/// Explicit virtual event sequence. Drying transfers all initial suspended
/// amount to either redispersible deposit or locked film; adding water later
/// can release a chosen fraction of the former only. Not film chemistry,
/// real dissolution, predicted drying time or actual brush simulation.
pub fn rewet_study(
    pigment: f64,
    initial_water: f64,
    added_water: f64,
    lift_fraction: f64,
) -> Result<RewetStudy, LabError> {
    if ![pigment, initial_water, added_water].into_iter().all(|v| inside(v, 0., MAX_VIRTUAL_AMOUNT))
        || initial_water == 0.
    {
        return Err(LabError::InvalidAmount);
    }
    if !unit(lift_fraction) {
        return Err(LabError::InvalidFraction);
    }
    let initial = MediumState { water: initial_water, suspended: pigment, deposited: 0., locked: 0. };
    let rewettable_dry = MediumState { water: 0., suspended: 0., deposited: pigment, locked: 0. };
    let locked_dry = MediumState { water: 0., suspended: 0., deposited: 0., locked: pigment };
    let lifted = if added_water > 0. { pigment * lift_fraction } else { 0. };
    let rewettable_after =
        MediumState { water: added_water, suspended: lifted, deposited: pigment - lifted, locked: 0. };
    let locked_after = MediumState { water: added_water, ..locked_dry };
    Ok(RewetStudy {
        initial,
        rewettable_dry,
        locked_dry,
        rewettable_after,
        locked_after,
        evaporated_water: initial_water,
        supplied_water: added_water,
        lift_fraction,
    })
}
/// Quantized display swatch of the synthetic linear-sRGB bands. This isn't
/// a reflectance spectrum transform or monitor/print proof.
pub fn srgb_hex(linear: [f64; 3]) -> Result<u32, LabError> {
    if !triple_unit(linear) {
        return Err(LabError::InvalidBacking);
    }
    let [r, g, b] = linear.map(|v| {
        let c = if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1. / 2.4) - 0.055 };
        (c * 255.).round().clamp(0., 255.) as u32
    });
    Ok((r << 16) | (g << 8) | b)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn film(k: f64, s: f64, d: f64, c: f64) -> Film {
        Film { absorption: [k; 3], scattering: [s; 3], thickness: d, coverage: c }
    }
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-10, "{a} != {b}")
    }
    fn each(v: [f64; 3], n: f64) {
        for a in v {
            near(a, n)
        }
    }
    #[test]
    fn zero_thickness_and_pure_absorption_reference() {
        for f in [film(0., 0., 1., 1.), film(64., 64., 0., 1.)] {
            let a = hiding_study(f).unwrap();
            each(a.dark_full, 0.);
            each(a.light_full, 1.);
            for b in a.bands {
                near(b.reflectance, 0.);
                near(b.transmittance, 1.);
                near(b.absorption, 0.);
            }
        }
        let a = hiding_study(film(1., 0., 0.5, 1.)).unwrap();
        for b in a.bands {
            near(b.reflectance, 0.);
            near(b.transmittance, (-0.5_f64).exp());
            near(b.absorption, 1. - (-0.5_f64).exp());
        }
        each(a.dark_full, 0.);
        each(a.light_full, (-1.0_f64).exp());
        near(a.hiding_ratio_full.unwrap(), 0.);
    }
    #[test]
    fn film_lab_direct_absorption_shares_exact_slab_without_spectral_inference() {
        let pure = hiding_study(film(0., 0.1, 7., 1.)).unwrap();
        for b in pure.bands {
            assert_eq!(1. - b.reflectance - b.transmittance, f64::EPSILON / 2.);
            assert_eq!(b.absorption, 0.);
        }
        let tiny = hiding_study(film(1e-20, 0.1, 7., 1.)).unwrap();
        for b in tiny.bands {
            assert!((b.absorption - 7e-20).abs() < 2e-34);
            let exact = crate::pigment_mixture::slab(1e-20, 0.1, 7.).unwrap();
            assert_eq!(b.reflectance.to_bits(), exact.reflectance.to_bits());
            assert_eq!(b.transmittance.to_bits(), exact.transmittance.to_bits());
            assert_eq!(b.absorption.to_bits(), exact.absorption.to_bits());
        }
    }

    #[test]
    fn scattering_hiding_and_coverage_are_distinct() {
        let a = hiding_study(film(0., 2., 0.5, 0.5)).unwrap();
        for b in a.bands {
            near(b.reflectance, 0.5);
            near(b.transmittance, 0.5);
            near(b.absorption, 0.);
        }
        each(a.dark_full, 0.5);
        each(a.light_full, 1.);
        each(a.dark_covered, 0.25);
        each(a.light_covered, 1.);
        near(a.hiding_ratio_full.unwrap(), 0.5);
        near(a.hiding_ratio_covered.unwrap(), 0.25);
        near(a.delta_y_full, 0.5);
        near(a.delta_y_covered, 0.75);
        let z = hiding_study(film(0., 2., 0.5, 0.)).unwrap();
        each(z.dark_covered, 0.);
        each(z.light_covered, 1.);
        // No false ratio when no light returns, even if it looks very dark.
        let black = hiding_study(film(64., 0., 16., 1.)).unwrap();
        assert_eq!(black.hiding_ratio_full, None);
    }
    #[test]
    fn two_flux_converges_and_conserves_energy() {
        for k in [0., 1e-300, 1e-12, 0.01, 1., 64.] {
            for s in [0., 1e-300, 1e-12, 0.01, 1., 64.] {
                for d in [0., 1e-300, 1e-6, 0.1, 1., 16.] {
                    let a = hiding_study(film(k, s, d, 1.)).unwrap();
                    for b in a.bands {
                        assert!(b.reflectance >= 0. && b.transmittance >= 0. && b.absorption >= 0.);
                        near(b.reflectance + b.transmittance + b.absorption, 1.);
                    }
                    for (dark, light) in a.dark_full.into_iter().zip(a.light_full) {
                        assert!(dark <= light + EPS && unit(dark) && unit(light));
                    }
                }
            }
        }
        let t = hiding_study(film(1., 3., 16., 1.)).unwrap();
        let q = 7_f64.sqrt();
        let r = 3. / (q + 4.);
        each(t.dark_full, r);
        each(t.light_full, r);
        let near_limit = hiding_study(film(1e-12, 2., 0.5, 1.)).unwrap();
        each(near_limit.dark_full, 0.5);
    }
    #[test]
    fn normal_interface_analytic_bounds_and_two_pass() {
        let a = interface_study(1., 1.5, [1.; 3], [0.; 3]).unwrap();
        near(a.f0, 0.04);
        each(a.total, 0.04);
        each(a.body, 0.);
        let b = interface_study(1.5, 1., [1.; 3], [0.; 3]).unwrap();
        assert_eq!(a, b);
        let white = interface_study(1., 1.5, [1.; 3], [1.; 3]).unwrap();
        each(white.total, 1.);
        let absorbing = interface_study(1., 1.5, [0.; 3], [1.; 3]).unwrap();
        each(absorbing.total, 0.04);
        let matched = interface_study(1.5, 1.5, [0.5; 3], [0.8; 3]).unwrap();
        each(matched.total, 0.2);
        near(matched.f0, 0.);
        for n1 in [1., 1.5, 4.] {
            for n2 in [1., 1.5, 4.] {
                for q in [0., 0.5, 1.] {
                    let r = interface_study(n1, n2, [q; 3], [q; 3]).unwrap();
                    for (a, b) in r.total.into_iter().zip(r.loss) {
                        near(a + b, 1.);
                    }
                }
            }
        }
    }
    #[test]
    fn order_not_mosaic_or_universal_commutation() {
        let a = film(0.1, 2., 1., 1.);
        let b = film(2., 0.1, 1., 1.);
        let r = order_study(a, b, [1.; 3], 0.25).unwrap();
        assert!(r.delta_y_order > 0.25);
        assert_eq!(r.a_over_b, order_study(b, a, [1.; 3], 0.75).unwrap().b_over_a);
        for ((x, y), z) in r.a_over_ground.into_iter().zip(r.b_over_ground).zip(r.spatial_mix) {
            near(z, x * 0.25 + y * 0.75);
        }
        let same = order_study(a, a, [0.3; 3], 0.5).unwrap();
        assert_eq!(same.a_over_b, same.b_over_a);
        let filters = order_study(film(0.2, 0., 1., 1.), film(0.8, 0., 1., 1.), [1.; 3], 0.5).unwrap();
        each(filters.a_over_b, (-2.0_f64).exp());
        each(filters.b_over_a, (-2.0_f64).exp());
        assert_ne!(filters.a_over_b, filters.spatial_mix);
        assert_eq!(order_study(film(0.1, 1., 1., 0.9), b, [1.; 3], 0.5), Err(LabError::FullCoverageRequired));
    }
    #[test]
    fn explicit_virtual_rewetting_conserves_material_and_never_unlocks() {
        let r = rewet_study(8., 12., 4., 0.25).unwrap();
        near(r.initial.suspended, 8.);
        near(r.evaporated_water, 12.);
        near(r.rewettable_dry.deposited, 8.);
        near(r.locked_dry.locked, 8.);
        near(r.rewettable_after.suspended, 2.);
        near(r.rewettable_after.deposited, 6.);
        near(r.locked_after.suspended, 0.);
        near(r.locked_after.locked, 8.);
        for v in [r.initial, r.rewettable_dry, r.locked_dry, r.rewettable_after, r.locked_after] {
            near(v.pigment(), 8.);
        }
        near(r.locked_after.water, 4.);
        near(r.rewettable_after.water, 4.);
        let z = rewet_study(8., 12., 0., 1.).unwrap();
        assert_eq!(z.rewettable_dry, z.rewettable_after);
        let f = rewet_study(8., 12., 4., 1.).unwrap();
        near(f.rewettable_after.suspended, 8.);
        near(f.locked_after.locked, 8.);
    }
    #[test]
    fn rejects_nonfinite_out_of_bounds_and_display_codes() {
        let f = Film::default();
        assert_eq!(hiding_study(Film { absorption: [f64::NAN, 0., 0.], ..f }), Err(LabError::InvalidCoefficient));
        assert_eq!(hiding_study(Film { scattering: [-1., 0., 0.], ..f }), Err(LabError::InvalidCoefficient));
        assert_eq!(hiding_study(Film { thickness: 17., ..f }), Err(LabError::InvalidThickness));
        assert_eq!(hiding_study(Film { coverage: 1.1, ..f }), Err(LabError::InvalidCoverage));
        assert_eq!(interface_study(0., 1.5, [1.; 3], [1.; 3]), Err(LabError::InvalidIndex));
        assert_eq!(interface_study(1., 1.5, [1., 1., f64::INFINITY], [1.; 3]), Err(LabError::InvalidTransmission));
        assert_eq!(order_study(f, f, [0., -1., 0.], 1.), Err(LabError::InvalidBacking));
        assert_eq!(order_study(f, f, [0.; 3], -1.), Err(LabError::InvalidFraction));
        assert_eq!(rewet_study(1., 0., 1., 0.5), Err(LabError::InvalidAmount));
        assert_eq!(rewet_study(1., 1., 1., 1.5), Err(LabError::InvalidFraction));
        assert_eq!(srgb_hex([0., 0.5, 1.]), Ok(0x00bcff));
        assert_eq!(srgb_hex([f64::NAN, 0., 0.]), Err(LabError::InvalidBacking));
    }
}
