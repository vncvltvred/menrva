//! Exact normalized small-strain bending study of two through-thickness
//! preferred-strain profiles with matching half averages. One-axis
//! homogeneous elastic beam, no wetting, kinetics, buckling or canvas.
use std::fmt;

pub const Q: u32 = 1024;
pub const STRAIN_SCALE: i32 = 1_000_000;
pub const MAX_PREFERRED: i32 = 50_000;
pub const MIN_MODULUS: u32 = Q / 16;
pub const MAX_MODULUS: u32 = 64 * Q;
pub const MIN_SPAN: u32 = 16;
pub const MAX_SPAN: u32 = 64;
const D4: i128 = 4 * STRAIN_SCALE as i128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Input,
    Strain,
    Slope,
    Equilibrium,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Input => "Virtual preferred strain, modulus or normalized span outside declared range", // i18n: literal — localized by the view.
            Self::Strain => "At least one profile exceeds the five percent normal-strain limit", // i18n: literal — localized by the view.
            Self::Slope => "Free linear profile exceeds the small-slope limit for the declared span", // i18n: literal — localized by the view.
            Self::Equilibrium => "Virtual curl equilibrium or energy check failed", // i18n: literal — localized by the view.
        })
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ratio {
    n: i128,
    d: i128,
}
impl Ratio {
    fn new(n: i128, d: i128) -> Self {
        debug_assert!(d > 0);
        let (mut a, mut b) = (n.abs(), d);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Self { n: n / a, d: d / a }
    }
    pub fn value(self) -> f64 {
        self.n as f64 / self.d as f64
    }
    fn zero(self) -> bool {
        self.n == 0
    }
    fn at_most(self, other: Self) -> bool {
        self.n * other.d <= other.n * self.d
    }
}
impl fmt::Display for Ratio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.n, self.d)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    /// Authored bottom/top *half averages* of preferred axial strain,
    /// in microstrain. Not measured moisture, RH or a material property.
    pub half_preferred: [i32; 2],
    /// Single constant normalized axial Young modulus, Q10.
    pub modulus: u32,
    /// Span displayed in units of the reference full thickness h=1.
    /// Numerical small-slope gate across this span; no physical length.
    pub span: u32,
}
impl Default for Input {
    fn default() -> Self {
        Self { half_preferred: [1000, 3000], modulus: 8 * Q, span: 32 }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// Total axial strain at the mid-plane, exact normalized fraction.
    pub mid_strain: Ratio,
    /// Slope of total strain through thickness, kappa*h (h=1).
    pub curvature: Ratio,
    /// Four one-sided samples at z = [-1/2,0-,0+,1/2].
    /// The two interface samples can differ in stress and preference,
    /// but the total strain of the bonded continuum is continuous.
    pub preferred: [Ratio; 4],
    pub total: [Ratio; 4],
    pub elastic: [Ratio; 4],
    pub stress: [Ratio; 4],
    /// Normal force and moment resultants, divided by reference axial
    /// modulus * h and reference axial modulus * h² respectively.
    pub resultant: Ratio,
    pub moment: Ratio,
    pub holding_moment: Ratio,
    /// Integrated elastic energy, divided by reference modulus * h.
    pub energy: Ratio,
    /// Small-slope line sketch end deflection w/h=-kappa*h*span²/8.
    pub end_deflection: Ratio,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    pub free: Row,
    pub flat: Row,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Comparison {
    pub input: Input,
    pub mean: Ratio,
    pub difference: Ratio,
    /// Uniform mean, linear matched halves, piecewise constant halves.
    pub profiles: [Pair; 3],
}

fn row(input: Input, pref: [i128; 4], total: [i128; 4], flat: bool) -> Result<Row, Error> {
    let [t0, t1, t2, t3] = total;
    let [p0, p1, p2, p3] = pref;
    let offset = [t0 - p0, t1 - p1, t2 - p2, t3 - p3];
    // Within each half all these fields are affine. Endpoint bounds
    // therefore enforce the whole thickness including either interface
    // side, exactly, before publication. Values scaled by 4*1e6.
    if pref.into_iter().chain(total).chain(offset).any(|n| 20 * n.abs() > D4) {
        return Err(Error::Strain);
    }
    let e = i128::from(input.modulus);
    let sigma = offset.map(|x| e * x);
    let sd = i128::from(Q) * D4;
    // Exact integrals on [-1/2,0] and [0,1/2], linears s(z):
    // N=(s0+s1+s2+s3)/4
    // M=(-2 s0-s1+s2+2 s3)/24
    let resultant = Ratio::new(sigma.into_iter().sum(), 4 * sd);
    let moment = Ratio::new(-2 * sigma[0] - sigma[1] + sigma[2] + 2 * sigma[3], 24 * sd);
    let holding_moment = if flat { Ratio::new(-moment.n, moment.d) } else { Ratio::new(0, 1) };
    // Integral of affine delta² over a half-length: (a²+ab+b²)/6;
    // energy = E/2 * integral(delta² dz).
    let energy_sum = offset.as_chunks::<2>().0.iter().map(|v| v[0] * v[0] + v[0] * v[1] + v[1] * v[1]).sum::<i128>();
    let energy = Ratio::new(e * energy_sum, 12 * i128::from(Q) * D4 * D4);
    let curvature_n = total[3] - total[0];
    let s = i128::from(input.span);
    let curvature = Ratio::new(curvature_n, D4);
    let end_deflection = Ratio::new(-curvature_n * s * s, 8 * D4);
    if !resultant.zero()
        || (!flat && !moment.zero())
        || (flat && !curvature.zero())
        || total[1] != total[2]
        || energy.n < 0
    {
        return Err(Error::Equilibrium);
    }
    Ok(Row {
        mid_strain: Ratio::new(total[1], D4),
        curvature,
        preferred: pref.map(|v| Ratio::new(v, D4)),
        total: total.map(|v| Ratio::new(v, D4)),
        elastic: offset.map(|v| Ratio::new(v, D4)),
        stress: sigma.map(|v| Ratio::new(v, sd)),
        resultant,
        moment,
        holding_moment,
        energy,
        end_deflection,
    })
}
/// Homogeneous Euler-Bernoulli normal strain e(z)=m+k z, z normalized
/// to [-1/2,1/2]. For an axially free trial m is the common overall
/// preferred strain mean. Free curling minimizes elastic energy and
/// balances moment. Linear profile exactly compatible, step only
/// partially compatible. Dave et al. DOI10.1016/j.euromechsol.2024.105339
/// §2.4.4 Eq9–12. No material parameter, kinetics or moisture inference.
pub fn compare(input: Input) -> Result<Comparison, Error> {
    if input.half_preferred.iter().any(|&v| !(-MAX_PREFERRED..=MAX_PREFERRED).contains(&v))
        || !(MIN_MODULUS..=MAX_MODULUS).contains(&input.modulus)
        || !(MIN_SPAN..=MAX_SPAN).contains(&input.span)
    {
        return Err(Error::Input);
    }
    let [bottom, top] = input.half_preferred.map(i128::from);
    let d = top - bottom;
    let m4 = 2 * (top + bottom);
    // The steepest profile has free curvature 2*d/1e6; its maximum
    // absolute linearized slope over the given centered span is
    // |d|*span/1e6. Bound to 1/8 exactly, not a physical stability test.
    if 8 * d.abs() * i128::from(input.span) > i128::from(STRAIN_SCALE) {
        return Err(Error::Slope);
    }
    let uniform = [m4; 4];
    let linear = [m4 - 4 * d, m4, m4, m4 + 4 * d];
    let step = [4 * bottom, 4 * bottom, 4 * top, 4 * top];
    let step_total = [m4 - 3 * d, m4, m4, m4 + 3 * d];
    let a = Pair { free: row(input, uniform, uniform, false)?, flat: row(input, uniform, uniform, true)? };
    let b = Pair { free: row(input, linear, linear, false)?, flat: row(input, linear, uniform, true)? };
    let c = Pair { free: row(input, step, step_total, false)?, flat: row(input, step, uniform, true)? };
    let profiles = [a, b, c];
    // Same source, wider admissible displacement set: allowing free
    // bending cannot increase minimum elastic energy. Integer fraction
    // products are within i128 by the small bounded strain/modulus inputs.
    if profiles.iter().any(|p| !p.free.energy.at_most(p.flat.energy)) {
        return Err(Error::Equilibrium);
    }
    Ok(Comparison { input, mean: Ratio::new(m4, D4), difference: Ratio::new(d, i128::from(STRAIN_SCALE)), profiles })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moisture_curl_matched_half_averages_free_curvature_residual_stress_and_flat_hold() {
        let c = compare(Input::default()).unwrap();
        let [u, l, s] = c.profiles;
        assert_eq!(c.mean, Ratio::new(1, 500));
        assert_eq!(c.difference, Ratio::new(1, 500));
        assert!(u.free.energy.zero() && u.flat.energy.zero() && u.free.curvature.zero());
        assert_eq!(l.free.curvature, Ratio::new(1, 250));
        assert_eq!(s.free.curvature, Ratio::new(3, 1000));
        assert!(l.free.energy.zero());
        assert!(l.free.stress.iter().all(|r| r.zero()));
        assert_eq!(s.free.energy, Ratio::new(1, 1_000_000));
        assert_eq!(s.free.stress, [Ratio::new(-1, 250), Ratio::new(1, 125), Ratio::new(-1, 125), Ratio::new(1, 250)]);
        assert_eq!(s.free.total[1], s.free.total[2]);
        assert_ne!(s.free.preferred[1], s.free.preferred[2]);
        assert_eq!(l.flat.moment, Ratio::new(-1, 375));
        assert_eq!(s.flat.moment, Ratio::new(-1, 500));
        assert_eq!(l.flat.holding_moment, Ratio::new(1, 375));
        assert_eq!(s.flat.holding_moment, Ratio::new(1, 500));
        assert_eq!(l.flat.energy, Ratio::new(1, 187_500));
        assert_eq!(s.flat.energy, Ratio::new(1, 250_000));
        assert!(l.free.moment.zero() && s.free.moment.zero());
        assert_eq!(l.free.end_deflection, Ratio::new(-64, 125));
        assert_eq!(s.free.end_deflection, Ratio::new(-48, 125));
        let reverse = compare(Input { half_preferred: [3000, 1000], ..c.input }).unwrap();
        for (original, rev) in c.profiles.iter().zip(reverse.profiles) {
            assert_eq!(original.free.energy, rev.free.energy);
            assert_eq!(original.flat.energy, rev.flat.energy);
            assert_eq!(Ratio::new(-original.free.curvature.n, original.free.curvature.d), rev.free.curvature);
            assert_eq!(
                Ratio::new(-original.flat.holding_moment.n, original.flat.holding_moment.d),
                rev.flat.holding_moment
            );
        }
        let same = compare(Input { half_preferred: [1000, 1000], ..c.input }).unwrap();
        assert!(same.profiles.iter().all(|p| p.free.energy.zero() && p.free.curvature.zero() && p.flat.energy.zero()));
    }
    #[test]
    fn moisture_curl_exact_slope_and_profile_endpoint_limits() {
        let i = Input::default();
        assert_eq!(compare(Input { modulus: 0, ..i }), Err(Error::Input));
        assert_eq!(compare(Input { span: 15, ..i }), Err(Error::Input));
        let at = Input { half_preferred: [0, 5000], span: 25, ..i };
        assert!(compare(at).is_ok());
        assert_eq!(compare(Input { half_preferred: [0, 5001], ..at }), Err(Error::Slope));
        let at = Input { half_preferred: [48500, 49500], ..i };
        let r = compare(at).unwrap();
        assert_eq!(r.profiles[1].free.preferred[3], Ratio::new(1, 20));
        // Both authored half averages are individually less than five
        // percent, but linear extrapolation exceeds the domain.
        assert_eq!(compare(Input { half_preferred: [48500, 49501], ..at }), Err(Error::Strain));
        assert_eq!(compare(Input { half_preferred: [i32::MIN, 0], ..i }), Err(Error::Input));
    }
}
