//! Detached elastic-film comparison. All inputs are independent, illustrative
//! model units. No artwork, optical transport, chemistry, time, or fracture.
//!
//! The uniform, perfectly bonded, uniaxial small-strain model minimizes the
//! sum of the layers' quadratic elastic energies. A finite frame is another
//! axial spring; a fixed frame prescribes displacement exactly. Neither is
//! a measured material model or a conservation recommendation.
use std::fmt;

pub const MIN_STIFFNESS: f64 = 1. / 16.;
pub const MAX_STIFFNESS: f64 = 64.;
pub const MIN_THICKNESS: f64 = 1. / 16.;
pub const MAX_THICKNESS: f64 = 16.;
pub const MAX_FREE_STRAIN: f64 = 0.05;
pub const MAX_FRAME_STIFFNESS: f64 = 4096.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub stiffness: f64,
    pub thickness: f64,
    /// Signed preferred strain if entirely unrestrained; contraction is negative.
    pub free_strain: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Restraint {
    Free,
    Elastic { stiffness: f64, reference_strain: f64 },
    Fixed { reference_strain: f64 },
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setup {
    pub film: Material,
    /// None is a genuine free-standing film, not an artificial zero-thickness material.
    pub support: Option<Material>,
    pub restraint: Restraint,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    FilmStiffness,
    FilmThickness,
    FilmStrain,
    SupportStiffness,
    SupportThickness,
    SupportStrain,
    FrameStiffness,
    FrameReference,
    Fraction,
    Numerical,
}
impl Error {
    pub fn label(self) -> &'static str {
        match self {
            Self::FilmStiffness => "Film virtual stiffness is outside its positive bounded range",
            Self::FilmThickness => "Film virtual thickness is outside its positive bounded range",
            Self::FilmStrain => "Film preferred strain is outside the bounded small-strain range",
            Self::SupportStiffness => "Backing virtual stiffness is outside its positive bounded range",
            Self::SupportThickness => "Backing virtual thickness is outside its positive bounded range",
            Self::SupportStrain => "Backing preferred strain is outside the bounded small-strain range",
            Self::FrameStiffness => "Frame spring stiffness is outside its nonnegative bounded range",
            Self::FrameReference => "Frame reference strain is outside the bounded small-strain range",
            Self::Fraction => "Chosen preferred-change fraction must be between zero and one",
            Self::Numerical => "Virtual elastic comparison failed its finite equilibrium check",
        }
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}
impl std::error::Error for Error {}
fn valid(x: f64, min: f64, max: f64) -> bool {
    x.is_finite() && (min..=max).contains(&x)
}
fn validate_material(m: Material, is_film: bool) -> Result<(), Error> {
    if !valid(m.stiffness, MIN_STIFFNESS, MAX_STIFFNESS) {
        return Err(if is_film { Error::FilmStiffness } else { Error::SupportStiffness });
    }
    if !valid(m.thickness, MIN_THICKNESS, MAX_THICKNESS) {
        return Err(if is_film { Error::FilmThickness } else { Error::SupportThickness });
    }
    if !valid(m.free_strain, -MAX_FREE_STRAIN, MAX_FREE_STRAIN) {
        return Err(if is_film { Error::FilmStrain } else { Error::SupportStrain });
    }
    Ok(())
}
impl Setup {
    fn validate(self) -> Result<(), Error> {
        validate_material(self.film, true)?;
        if let Some(support) = self.support {
            validate_material(support, false)?;
        }
        let reference = match self.restraint {
            Restraint::Free => None,
            Restraint::Elastic { stiffness, reference_strain } => {
                if !valid(stiffness, 0., MAX_FRAME_STIFFNESS) {
                    return Err(Error::FrameStiffness);
                }
                Some(reference_strain)
            }
            Restraint::Fixed { reference_strain } => Some(reference_strain),
        };
        if reference.is_some_and(|x| !valid(x, -MAX_FREE_STRAIN, MAX_FREE_STRAIN)) {
            return Err(Error::FrameReference);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerResponse {
    pub material: Material,
    pub axial_rigidity: f64,
    pub elastic_strain: f64,
    /// Per virtual reference area; tension is positive and compression negative.
    pub stress: f64,
    /// Signed axial resultant per virtual reference width.
    pub force: f64,
    pub stored_energy: f64,
}
impl LayerResponse {
    fn new(material: Material, elastic_strain: f64) -> Self {
        let axial_rigidity = material.stiffness * material.thickness;
        let stress = material.stiffness * elastic_strain;
        let force = axial_rigidity * elastic_strain;
        let stored_energy = 0.5 * axial_rigidity * elastic_strain * elastic_strain;
        Self { material, axial_rigidity, elastic_strain, stress, force, stored_energy }
    }
    fn admitted(self) -> bool {
        [self.axial_rigidity, self.elastic_strain, self.stress, self.force, self.stored_energy]
            .into_iter()
            .all(f64::is_finite)
            && self.axial_rigidity > 0.
            && self.stored_energy >= 0.
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FrameResponse {
    Free,
    Elastic {
        stiffness: f64,
        reference_strain: f64,
        elastic_strain: f64,
        force: f64,
        stored_energy: f64,
    },
    /// Signed balancing force, not a measured stress or elastic spring energy.
    Fixed {
        reference_strain: f64,
        reaction: f64,
    },
}
impl FrameResponse {
    /// Signed contribution to the axial force balance, in the same virtual units as layers.
    pub fn balance_force(self) -> f64 {
        match self {
            Self::Free => 0.,
            Self::Elastic { force, .. } => force,
            Self::Fixed { reaction, .. } => reaction,
        }
    }
    /// An elastic spring can store modeled energy; an ideal fixed constraint has no modeled stiffness.
    pub fn stored_energy(self) -> Option<f64> {
        match self {
            Self::Elastic { stored_energy, .. } => Some(stored_energy),
            Self::Free | Self::Fixed { .. } => None,
        }
    }
    fn admitted(self) -> bool {
        self.balance_force().is_finite()
            && self.stored_energy().is_none_or(|u| u.is_finite() && u >= 0.)
            && match self {
                Self::Elastic { elastic_strain, .. } => elastic_strain.is_finite(),
                _ => true,
            }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Receipt {
    /// Shared strain of bonded film/backing, or the free-standing film strain.
    pub strain: f64,
    pub film: LayerResponse,
    pub support: Option<LayerResponse>,
    pub frame: FrameResponse,
    /// Sum of the explicitly modeled layer and finite spring energies.
    pub stored_energy: f64,
    /// Independently accumulated signed force-balance residual (floating roundoff).
    pub force_residual: f64,
}
fn equilibrium_roundoff(a: f64, b: f64, c: f64) -> f64 {
    // Scale the arithmetic tolerance by the magnitude of actual resultants.
    // A tiny absolute floor is in virtual force units and never clamps a force to zero.
    64. * f64::EPSILON * (a.abs() + b.abs() + c.abs()).max(1.)
}
/// Solve U(e) = 1/2 sum k_i (e-a_i)^2, k=E*h, with optional finite
/// frame spring. Offset arithmetic preserves an exactly shared preferred
/// strain and a genuinely free film even when k*a would round.
pub fn solve(setup: Setup) -> Result<Receipt, Error> {
    setup.validate()?;
    let f = setup.film;
    let k_f = f.stiffness * f.thickness;
    let (k_s, a_s) = setup.support.map_or((0., f.free_strain), |s| (s.stiffness * s.thickness, s.free_strain));
    let d_fs = f.free_strain - a_s;
    // Compute elastic offsets from pairwise preferred-strain differences,
    // rather than subtracting nearly equal rounded common/reference strains.
    let (strain, delta_f, delta_s, delta_r) = match setup.restraint {
        Restraint::Free => {
            let total = k_f + k_s;
            let d_f = -k_s * d_fs / total;
            let d_s = k_f * d_fs / total;
            (f.free_strain + d_f, d_f, d_s, 0.)
        }
        Restraint::Elastic { stiffness, reference_strain } => {
            let total = k_f + k_s + stiffness;
            let d_fr = f.free_strain - reference_strain;
            let d_sr = a_s - reference_strain;
            let d_f = (-k_s * d_fs - stiffness * d_fr) / total;
            let d_s = (k_f * d_fs - stiffness * d_sr) / total;
            let d_r = (k_f * d_fr + k_s * d_sr) / total;
            (f.free_strain + d_f, d_f, d_s, d_r)
        }
        Restraint::Fixed { reference_strain } => {
            (reference_strain, reference_strain - f.free_strain, reference_strain - a_s, 0.)
        }
    };
    let film = LayerResponse::new(f, delta_f);
    let support = setup.support.map(|s| LayerResponse::new(s, delta_s));
    let support_force = support.map_or(0., |s| s.force);
    let frame = match setup.restraint {
        Restraint::Free => FrameResponse::Free,
        Restraint::Elastic { stiffness, reference_strain } => {
            let elastic_strain = delta_r;
            let force = stiffness * elastic_strain;
            let stored_energy = 0.5 * stiffness * elastic_strain * elastic_strain;
            FrameResponse::Elastic { stiffness, reference_strain, elastic_strain, force, stored_energy }
        }
        Restraint::Fixed { reference_strain } => {
            FrameResponse::Fixed { reference_strain, reaction: -(film.force + support_force) }
        }
    };
    let stored_energy =
        film.stored_energy + support.map_or(0., |s| s.stored_energy) + frame.stored_energy().unwrap_or(0.);
    let frame_force = frame.balance_force();
    let force_residual = film.force + support_force + frame_force;
    if !strain.is_finite()
        || strain.abs() > MAX_FREE_STRAIN + 8. * f64::EPSILON
        || !film.admitted()
        || support.is_some_and(|s| !s.admitted())
        || !frame.admitted()
        || !stored_energy.is_finite()
        || stored_energy < 0.
        || !force_residual.is_finite()
        || force_residual.abs() > equilibrium_roundoff(film.force, support_force, frame_force)
    {
        return Err(Error::Numerical);
    }
    Ok(Receipt { strain, film, support, frame, stored_energy, force_residual })
}

/// The following constants are synthetic default examples in virtual units.
/// No material or measured time can be inferred from these settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ComparisonInput {
    pub film: Material,
    pub support: Material,
    pub frame_stiffness: f64,
    pub frame_reference_strain: f64,
    /// Scale only the film/backing preferred changes, not the frame reference.
    pub fraction: f64,
}
impl Default for ComparisonInput {
    fn default() -> Self {
        Self {
            film: Material { stiffness: 4., thickness: 1., free_strain: -0.02 },
            support: Material { stiffness: 12., thickness: 1., free_strain: 0. },
            frame_stiffness: 8.,
            frame_reference_strain: 0.,
            fraction: 1.,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Comparison {
    pub free_film: Receipt,
    pub bonded: Receipt,
    pub compliant: Receipt,
    pub fixed: Receipt,
}
impl ComparisonInput {
    pub fn compare(self) -> Result<Comparison, Error> {
        // Validate independent unscaled input, including a currently hidden
        // frame reference and backing. Fraction zero must not mask invalid data.
        Setup {
            film: self.film,
            support: Some(self.support),
            restraint: Restraint::Elastic {
                stiffness: self.frame_stiffness,
                reference_strain: self.frame_reference_strain,
            },
        }
        .validate()?;
        if !valid(self.fraction, 0., 1.) {
            return Err(Error::Fraction);
        }
        let scaled = |m: Material| Material { free_strain: m.free_strain * self.fraction, ..m };
        let film = scaled(self.film);
        let support = Some(scaled(self.support));
        let free_film = solve(Setup { film, support: None, restraint: Restraint::Free })?;
        let bonded = solve(Setup { film, support, restraint: Restraint::Free })?;
        let compliant = solve(Setup {
            film,
            support,
            restraint: Restraint::Elastic {
                stiffness: self.frame_stiffness,
                reference_strain: self.frame_reference_strain,
            },
        })?;
        let fixed = solve(Setup {
            film,
            support,
            restraint: Restraint::Fixed { reference_strain: self.frame_reference_strain },
        })?;
        Ok(Comparison { free_film, bonded, compliant, fixed })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a:.16e} != {b:.16e} (tolerance {tol:.3e})");
    }
    fn balance(r: Receipt) {
        let f = r.film.force;
        let s = r.support.map_or(0., |s| s.force);
        let b = r.frame.balance_force();
        close(f + s + b, 0., equilibrium_roundoff(f, s, b));
        assert_eq!(r.force_residual, f + s + b);
        assert!(r.stored_energy >= 0.);
        close(
            r.stored_energy,
            r.film.stored_energy + r.support.map_or(0., |s| s.stored_energy) + r.frame.stored_energy().unwrap_or(0.),
            1e-14,
        );
    }
    #[test]
    fn same_synthetic_film_on_free_bonded_compliant_and_fixed_restraints() {
        let c = ComparisonInput::default().compare().unwrap();
        for r in [c.free_film, c.bonded, c.compliant, c.fixed] {
            assert_eq!(r.film.material, c.free_film.film.material);
            assert_eq!(r.film.axial_rigidity, 4.);
            balance(r);
        }
        assert_eq!(c.free_film.strain, -1. / 50.);
        assert_eq!(c.free_film.film.force, 0.);
        assert_eq!(c.free_film.stored_energy, 0.);
        assert_eq!(c.free_film.support, None);
        assert_eq!(c.free_film.frame, FrameResponse::Free);
        close(c.bonded.strain, -1. / 200., 1e-14);
        close(c.bonded.film.force, 3. / 50., 1e-14);
        close(c.bonded.support.unwrap().force, -3. / 50., 1e-14);
        close(c.bonded.stored_energy, 3. / 5000., 1e-14);
        close(c.compliant.strain, -1. / 300., 1e-14);
        close(c.compliant.film.force, 1. / 15., 1e-14);
        close(c.compliant.support.unwrap().force, -1. / 25., 1e-14);
        close(c.compliant.frame.balance_force(), -2. / 75., 1e-14);
        close(c.compliant.stored_energy, 1. / 1500., 1e-14);
        assert_eq!(c.fixed.strain, 0.);
        close(c.fixed.film.force, 2. / 25., 1e-14);
        assert_eq!(c.fixed.support.unwrap().force, 0.);
        close(c.fixed.frame.balance_force(), -2. / 25., 1e-14);
        assert_eq!(c.fixed.frame.stored_energy(), None);
        close(c.fixed.stored_energy, 1. / 1250., 1e-14);
    }
    #[test]
    fn independent_preferred_strains_support_thickness_and_frame_controls() {
        let base = ComparisonInput::default();
        let shared = ComparisonInput {
            support: Material { free_strain: base.film.free_strain, ..base.support },
            frame_reference_strain: base.film.free_strain,
            ..base
        }
        .compare()
        .unwrap();
        for r in [shared.free_film, shared.bonded, shared.compliant, shared.fixed] {
            assert_eq!(r.strain, base.film.free_strain);
            assert_eq!(r.film.force, 0.);
            assert_eq!(r.support.map_or(0., |s| s.force), 0.);
            assert_eq!(r.frame.balance_force(), 0.);
            assert_eq!(r.stored_energy, 0.);
            balance(r);
        }
        let compressed =
            ComparisonInput { support: Material { free_strain: -0.04, ..base.support }, ..base }.compare().unwrap();
        assert!(compressed.bonded.film.force < 0.);
        assert!(compressed.bonded.support.unwrap().force > 0.);
        balance(compressed.bonded);
        let normal = base.compare().unwrap();
        let thick = ComparisonInput { film: Material { thickness: 2., ..base.film }, ..base }.compare().unwrap();
        assert_eq!(thick.fixed.film.stress, normal.fixed.film.stress);
        assert_eq!(thick.fixed.film.force, 2. * normal.fixed.film.force);
        assert_eq!(thick.fixed.film.stored_energy, 2. * normal.fixed.film.stored_energy);
        let no_spring = ComparisonInput { frame_stiffness: 0., ..base }.compare().unwrap();
        assert_eq!(no_spring.compliant.strain, normal.bonded.strain);
        assert_eq!(no_spring.compliant.film, normal.bonded.film);
        assert_eq!(no_spring.compliant.support, normal.bonded.support);
        assert_eq!(no_spring.compliant.stored_energy, normal.bonded.stored_energy);
        assert_eq!(no_spring.compliant.frame.balance_force(), 0.);
        let mut last = normal.bonded.film.force;
        for k in [1., 2., 8., 32., MAX_FRAME_STIFFNESS] {
            let c = ComparisonInput { frame_stiffness: k, ..base }.compare().unwrap();
            assert!(c.compliant.film.force > last && c.compliant.film.force < c.fixed.film.force);
            last = c.compliant.film.force;
        }
        let mut last = 0.;
        for stiffness in [MIN_STIFFNESS, 0.5, 4., 12., MAX_STIFFNESS] {
            let c = ComparisonInput { support: Material { stiffness, ..base.support }, ..base }.compare().unwrap();
            assert!(c.bonded.film.force > last);
            last = c.bonded.film.force;
        }
        let half = ComparisonInput { fraction: 0.5, ..base }.compare().unwrap();
        close(half.compliant.film.force, 0.5 * normal.compliant.film.force, 1e-14);
        close(half.compliant.stored_energy, 0.25 * normal.compliant.stored_energy, 1e-14);
        let zero = ComparisonInput { fraction: 0., ..base }.compare().unwrap();
        for r in [zero.free_film, zero.bonded, zero.compliant, zero.fixed] {
            assert_eq!(r.strain, 0.);
            assert_eq!(r.film.force, 0.);
            assert_eq!(r.stored_energy, 0.);
        }
        let preloaded = ComparisonInput { fraction: 0., frame_reference_strain: 0.01, ..base }.compare().unwrap();
        assert_eq!(preloaded.free_film.film.force, 0.);
        assert_eq!(preloaded.bonded.film.force, 0.);
        assert!(preloaded.compliant.film.force > 0. && preloaded.fixed.film.force > 0.);
        balance(preloaded.compliant);
    }
    #[test]
    fn nearby_preferred_lengths_keep_small_real_elastic_offsets_without_fake_preload() {
        let a = 0.01f64;
        let b = f64::from_bits(a.to_bits() + 1);
        let film = Material { stiffness: MIN_STIFFNESS, thickness: MIN_THICKNESS, free_strain: a };
        let backing = Material { stiffness: MAX_STIFFNESS, thickness: MAX_THICKNESS, free_strain: b };
        let r = solve(Setup { film, support: Some(backing), restraint: Restraint::Free }).unwrap();
        assert_eq!(r.strain, b, "rounded common strain reaches backing's preferred length");
        assert!(r.film.elastic_strain > 0. && r.support.unwrap().elastic_strain < 0.);
        assert!(r.film.force > 0. && r.support.unwrap().force < 0.);
        assert!(r.stored_energy > 0.);
        balance(r);
        let same =
            solve(Setup { film, support: Some(Material { free_strain: a, ..backing }), restraint: Restraint::Free })
                .unwrap();
        assert_eq!(same.strain, a);
        assert_eq!(same.film.force, 0.);
        assert_eq!(same.support.unwrap().force, 0.);
        assert_eq!(same.stored_energy, 0.);
    }
    #[test]
    fn refuse_each_independent_invalid_input_even_at_zero_fraction() {
        let c = ComparisonInput { fraction: 0., ..ComparisonInput::default() };
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1., 0., MAX_STIFFNESS + 1.] {
            assert_eq!(
                ComparisonInput { film: Material { stiffness: bad, ..c.film }, ..c }.compare(),
                Err(Error::FilmStiffness)
            );
            assert_eq!(
                ComparisonInput { support: Material { stiffness: bad, ..c.support }, ..c }.compare(),
                Err(Error::SupportStiffness)
            );
        }
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1., 0., MAX_THICKNESS + 1.] {
            assert_eq!(
                ComparisonInput { film: Material { thickness: bad, ..c.film }, ..c }.compare(),
                Err(Error::FilmThickness)
            );
            assert_eq!(
                ComparisonInput { support: Material { thickness: bad, ..c.support }, ..c }.compare(),
                Err(Error::SupportThickness)
            );
        }
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -MAX_FREE_STRAIN - 0.01, MAX_FREE_STRAIN + 0.01] {
            assert_eq!(
                ComparisonInput { film: Material { free_strain: bad, ..c.film }, ..c }.compare(),
                Err(Error::FilmStrain)
            );
            assert_eq!(
                ComparisonInput { support: Material { free_strain: bad, ..c.support }, ..c }.compare(),
                Err(Error::SupportStrain)
            );
            assert_eq!(ComparisonInput { frame_reference_strain: bad, ..c }.compare(), Err(Error::FrameReference));
            assert_eq!(
                solve(Setup { film: c.film, support: None, restraint: Restraint::Fixed { reference_strain: bad } }),
                Err(Error::FrameReference)
            );
        }
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1., MAX_FRAME_STIFFNESS + 1.] {
            assert_eq!(ComparisonInput { frame_stiffness: bad, ..c }.compare(), Err(Error::FrameStiffness));
        }
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.01, 1.01] {
            assert_eq!(ComparisonInput { fraction: bad, ..c }.compare(), Err(Error::Fraction));
        }
        let m = Material { stiffness: MIN_STIFFNESS, thickness: MIN_THICKNESS, free_strain: -MAX_FREE_STRAIN };
        let edge = ComparisonInput {
            film: m,
            support: Material { stiffness: MAX_STIFFNESS, thickness: MAX_THICKNESS, free_strain: MAX_FREE_STRAIN },
            frame_stiffness: MAX_FRAME_STIFFNESS,
            frame_reference_strain: MAX_FREE_STRAIN,
            fraction: 1.,
        }
        .compare()
        .unwrap();
        for r in [edge.free_film, edge.bonded, edge.compliant, edge.fixed] {
            balance(r);
        }
    }
    #[test]
    fn finite_equilibrium_is_actual_quadratic_minimum_for_distinct_signed_setups() {
        let mut seed = 0x9a01_4f7c_1352_2026_u64;
        let mut unit = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (seed >> 32) as f64 / u32::MAX as f64
        };
        for _ in 0..3000 {
            let film = Material {
                stiffness: MIN_STIFFNESS + unit() * (MAX_STIFFNESS - MIN_STIFFNESS),
                thickness: MIN_THICKNESS + unit() * (MAX_THICKNESS - MIN_THICKNESS),
                free_strain: (2. * unit() - 1.) * MAX_FREE_STRAIN,
            };
            let support = Material {
                stiffness: MIN_STIFFNESS + unit() * (MAX_STIFFNESS - MIN_STIFFNESS),
                thickness: MIN_THICKNESS + unit() * (MAX_THICKNESS - MIN_THICKNESS),
                free_strain: (2. * unit() - 1.) * MAX_FREE_STRAIN,
            };
            let stiffness = unit() * MAX_FRAME_STIFFNESS;
            let reference_strain = (2. * unit() - 1.) * MAX_FREE_STRAIN;
            let r = solve(Setup {
                film,
                support: Some(support),
                restraint: Restraint::Elastic { stiffness, reference_strain },
            })
            .unwrap();
            balance(r);
            let kf = film.stiffness * film.thickness;
            let ks = support.stiffness * support.thickness;
            let total = kf + ks + stiffness;
            let expected = (kf * film.free_strain + ks * support.free_strain + stiffness * reference_strain) / total;
            close(r.strain, expected, 5e-16);
            let energy = |x: f64| {
                0.5 * (kf * (x - film.free_strain).powi(2)
                    + ks * (x - support.free_strain).powi(2)
                    + stiffness * (x - reference_strain).powi(2))
            };
            close(r.stored_energy, energy(r.strain), 2e-12);
            // Positive energy increase on either side of the independent stationary point.
            for delta in [-0.001, 0.001, 0.0025] {
                let rise = energy(r.strain + delta) - energy(r.strain);
                assert!(rise > 0.);
                close(rise, 0.5 * total * delta * delta, 3e-12);
            }
        }
    }
}
