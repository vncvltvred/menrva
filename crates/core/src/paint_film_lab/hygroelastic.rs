//! Detached normal-plane-stress hygroelastic trial of a flat aligned
//! orthotropic patch. No moisture transport, rate, buckling or canvas.
use std::fmt;

pub const Q: u32 = 1024;
pub const MOISTURE_SCALE: u32 = 10_000;
pub const MIN_MODULUS: u32 = Q / 16;
pub const MAX_MODULUS: u32 = 64 * Q;
pub const MAX_MOISTURE: u32 = 2500;
pub const MAX_LOCAL_CHANGE: u32 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Modulus,
    Coefficient,
    Moisture,
    Interval,
    ReciprocityMargin,
    SmallStrain,
    Numerical,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Modulus => "Both virtual Young moduli must be within 1/16–64", // i18n: literal — localized by the view.
            Self::Coefficient => "Authored swelling and Poisson coefficients must be in 0..1", // i18n: literal — localized by the view.
            Self::Moisture => "Wet-mass moisture fractions outside 0–25 percent", // i18n: literal — localized by the view.
            Self::Interval => "Declared local moisture change exceeds five percentage points", // i18n: literal — localized by the view.
            Self::ReciprocityMargin => "Reciprocal normal compliance is outside the positive determinant margin", // i18n: literal — localized by the view.
            Self::SmallStrain => "At least one restraint trial exceeds the five percent small-strain limit", // i18n: literal — localized by the view.
            Self::Numerical => "Virtual hygroelastic constitutive check failed", // i18n: literal — localized by the view.
        })
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    /// In-plane Young moduli in Q10 of an unassigned reference modulus.
    pub modulus: [u32; 2],
    /// Positive virtual preferred strain per unit change of wet-mass
    /// moisture fraction in X/Y (Q10). Not per RH or dry-mass fraction.
    pub swelling: [u32; 2],
    /// nu_xy, transverse free elastic contraction in y during x-only
    /// tension divided by x elastic extension, Q10.
    pub poisson_xy: u32,
    /// Before/after water mass / total wet mass, basis points. No mass
    /// uptake rate or humidity-to-moisture mapping is inferred.
    pub moisture: [u32; 2],
}
impl Default for Input {
    fn default() -> Self {
        Self { modulus: [8 * Q, 4 * Q], swelling: [Q / 4, Q / 2], poisson_xy: Q / 4, moisture: [500, 700] }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    /// Uniform normal-strain constraints at original length, in X/Y.
    pub fixed: [bool; 2],
    pub total_strain: [f64; 2],
    pub elastic_strain: [f64; 2],
    /// Normalized trial stresses, positive tension, negative compression.
    pub stress: [f64; 2],
    /// Normal elastic energy density normalized by reference modulus.
    pub energy_density: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Comparison {
    pub input: Input,
    pub delta_moisture_bp: i32,
    pub preferred: [f64; 2],
    pub poisson_yx: f64,
    pub normal_determinant_margin: f64,
    /// Free / X fixed / Y fixed / both fixed.
    pub rows: [Row; 4],
}
fn clean(v: f64) -> f64 {
    if v == 0. { 0. } else { v }
}
fn row(fixed: [bool; 2], total: [f64; 2], elastic: [f64; 2], stress: [f64; 2]) -> Row {
    Row {
        fixed,
        total_strain: total.map(clean),
        elastic_strain: elastic.map(clean),
        stress: stress.map(clean),
        energy_density: clean(0.5 * (elastic[0] * stress[0] + elastic[1] * stress[1])),
    }
}
/// Validate exact admitted integer domain, including every prospective
/// row's maximum actual normal strain. The determinant margin and local
/// interval are conservative illustrative/numerical restrictions, NOT
/// physical certification of linear elasticity or flat stability.
fn validate(i: Input) -> Result<(), Error> {
    if i.modulus.iter().any(|m| !(MIN_MODULUS..=MAX_MODULUS).contains(m)) {
        return Err(Error::Modulus);
    }
    if i.poisson_xy > Q || i.swelling.iter().any(|&b| b > Q) {
        return Err(Error::Coefficient);
    }
    if i.moisture.iter().any(|&m| m > MAX_MOISTURE) {
        return Err(Error::Moisture);
    }
    let d = u128::from(i.moisture[1].abs_diff(i.moisture[0]));
    if d > u128::from(MAX_LOCAL_CHANGE) {
        return Err(Error::Interval);
    }
    let q = u128::from(Q);
    let [ex, ey] = i.modulus.map(u128::from);
    let [bx, by] = i.swelling.map(u128::from);
    let n = u128::from(i.poisson_xy);
    // 1-nu_xy*nu_yx >= 1/16; exact reciprocity nu_yx=nu_xy Ey/Ex.
    // Check before any subtraction; even zero moisture change cannot
    // admit a singular/non-positive/near-singular normal compliance.
    if 16 * n * n * ey > 15 * q * q * ex {
        return Err(Error::ReciprocityMargin);
    }
    // All selected coefficients are nonnegative and the signed moisture
    // change is common. Thus the largest magnitudes in the four rows
    // lie in the free axes of the singly fixed rows:
    // |a_y + nu_xy a_x|, |a_x + nu_yx a_y| <= 1/20.
    // This also bounds the preferred and individual elastic strains.
    let den = q * u128::from(MOISTURE_SCALE);
    if 20 * d * (by * q + n * bx) > den * q || 20 * d * (bx * q * ex + n * ey * by) > den * q * ex {
        return Err(Error::SmallStrain);
    }
    Ok(())
}
/// Homogenized *assumed* macroscopic normal compliance in axes aligned
/// with sheet directions, plane stress, shear absent. Constitutive form:
/// delta_x = sigma_x/E_x - nu_yx sigma_y/E_y
/// delta_y = sigma_y/E_y - nu_xy sigma_x/E_x
/// total = preferred + delta, preferred = beta * moisture change.
/// Distinct from the fibre-network micromechanical models: no
/// homogenization or physical parameter inference occurs here.
pub fn compare(input: Input) -> Result<Comparison, Error> {
    validate(input)?;
    let [ex, ey] = input.modulus.map(|v| f64::from(v) / f64::from(Q));
    let nxy = f64::from(input.poisson_xy) / f64::from(Q);
    // Exact determinant numerator and reciprocal numerator before
    // conversion, to avoid false near-singular decisions from floating
    // point cancellation. Integer products bounded by validation.
    let q = u128::from(Q);
    let [exq, eyq] = input.modulus.map(u128::from);
    let nq = u128::from(input.poisson_xy);
    let nyx = (nq * eyq) as f64 / (q * exq) as f64;
    let normal_determinant_margin = (q * q * exq - nq * nq * eyq) as f64 / (q * q * exq) as f64;
    let d = input.moisture[1] as i32 - input.moisture[0] as i32;
    let preferred =
        input.swelling.map(|b| (i64::from(b) * i64::from(d)) as f64 / (f64::from(Q) * f64::from(MOISTURE_SCALE)));
    let [ax, ay] = preferred;
    // Construct elastic offsets directly instead of subtracting nearly
    // equal total/preferred lengths. Fully free axes have exact zero
    // stress, and prescribed fixed axes exact zero total strain.
    let rows = [
        row([false, false], [ax, ay], [0., 0.], [0., 0.]),
        row([true, false], [0., ay + nxy * ax], [-ax, nxy * ax], [-ex * ax, 0.]),
        row([false, true], [ax + nyx * ay, 0.], [nyx * ay, -ay], [0., -ey * ay]),
        row(
            [true, true],
            [0., 0.],
            [-ax, -ay],
            [-ex * (ax + nyx * ay) / normal_determinant_margin, -ey * (ay + nxy * ax) / normal_determinant_margin],
        ),
    ];
    for r in rows {
        if !r.total_strain.iter().chain(&r.elastic_strain).chain(&r.stress).copied().all(f64::is_finite)
            || !r.energy_density.is_finite()
            || r.energy_density < 0.
        {
            return Err(Error::Numerical);
        }
        // Independent substitution into the symmetric normal compliance.
        // Relative roundoff guard with terms, not an arbitrary physical
        // tolerance. This never changes an output or the exact domain.
        let sx = r.stress[0] / ex;
        let sy = r.stress[1] / ey;
        for (actual, primary, coupled) in [(r.elastic_strain[0], sx, nyx * sy), (r.elastic_strain[1], sy, nxy * sx)] {
            if (actual - (primary - coupled)).abs()
                > 128. * f64::EPSILON * (actual.abs() + primary.abs() + coupled.abs())
            {
                return Err(Error::Numerical);
            }
        }
    }
    Ok(Comparison { input, delta_moisture_bp: d, preferred, poisson_yx: nyx, normal_determinant_margin, rows })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() <= 2e-12 * b.abs().max(1.), "{a} != {b}");
    }
    #[test]
    fn hygroelastic_aligned_four_restraints_exact_sign_and_coupled_free_axis() {
        let c = compare(Input::default()).unwrap();
        near(c.poisson_yx, 0.125);
        near(c.normal_determinant_margin, 31. / 32.);
        assert_eq!(c.preferred, [0.005, 0.01]);
        assert_eq!(c.rows[0].total_strain, c.preferred);
        assert_eq!(c.rows[0].stress, [0.; 2]);
        assert_eq!(c.rows[0].energy_density, 0.);
        assert_eq!(c.rows[1].total_strain[0], 0.);
        near(c.rows[1].total_strain[1], 0.01125);
        near(c.rows[1].stress[0], -0.04);
        assert_eq!(c.rows[1].stress[1], 0.);
        near(c.rows[2].total_strain[0], 0.00625);
        assert_eq!(c.rows[2].total_strain[1], 0.);
        assert_eq!(c.rows[2].stress[0], 0.);
        near(c.rows[2].stress[1], -0.04);
        assert_eq!(c.rows[3].total_strain, [0.; 2]);
        near(c.rows[3].stress[0], -8. / 155.);
        near(c.rows[3].stress[1], -36. / 775.);
        assert!(c.rows[3].energy_density > c.rows[1].energy_density);
        assert!(c.rows[3].energy_density > c.rows[2].energy_density);
        let reversed = compare(Input { moisture: [700, 500], ..c.input }).unwrap();
        for j in 0..4 {
            for k in 0..2 {
                near(reversed.rows[j].total_strain[k], -c.rows[j].total_strain[k]);
                near(reversed.rows[j].elastic_strain[k], -c.rows[j].elastic_strain[k]);
                near(reversed.rows[j].stress[k], -c.rows[j].stress[k]);
            }
            near(reversed.rows[j].energy_density, c.rows[j].energy_density);
        }
        let no_coupling = compare(Input { poisson_xy: 0, ..c.input }).unwrap();
        near(no_coupling.rows[1].total_strain[1], c.preferred[1]);
        near(no_coupling.rows[2].total_strain[0], c.preferred[0]);
        near(no_coupling.rows[3].stress[0], c.rows[1].stress[0]);
        near(no_coupling.rows[3].stress[1], c.rows[2].stress[1]);
        let zero = compare(Input { moisture: [500, 500], ..c.input }).unwrap();
        assert!(zero.rows.iter().all(|r| r.total_strain == [0.; 2] && r.stress == [0.; 2] && r.energy_density == 0.));
    }
    #[test]
    fn hygroelastic_reciprocity_and_coupled_strain_boundaries_are_exact() {
        let i = Input::default();
        assert_eq!(compare(Input { modulus: [0, Q], ..i }), Err(Error::Modulus));
        assert_eq!(compare(Input { moisture: [0, 501], ..i }), Err(Error::Interval));
        assert_eq!(compare(Input { moisture: [2501, 2501], ..i }), Err(Error::Moisture));
        assert_eq!(compare(Input { poisson_xy: Q + 1, ..i }), Err(Error::Coefficient));
        let margin = Input { modulus: [16 * Q, 15 * Q], poisson_xy: Q, moisture: [500, 500], ..i };
        assert_eq!(compare(margin).unwrap().normal_determinant_margin, 1. / 16.);
        assert_eq!(compare(Input { modulus: [16 * Q, 15 * Q + 1], ..margin }), Err(Error::ReciprocityMargin));
        let strain = Input { modulus: [Q, Q], poisson_xy: Q / 2, swelling: [Q / 2, 3 * Q / 4], moisture: [0, 500] };
        let at = compare(strain).unwrap();
        near(at.rows[1].total_strain[1], 0.05);
        // Each free preferred strain still <5%, but the unclamped
        // coupled direction exceeds the declared small-strain domain.
        assert_eq!(compare(Input { swelling: [Q / 2, 3 * Q / 4 + 1], ..strain }), Err(Error::SmallStrain));
        assert_eq!(compare(Input { swelling: [3 * Q / 4 + 1, Q / 2], ..strain }), Err(Error::SmallStrain));
    }
}
