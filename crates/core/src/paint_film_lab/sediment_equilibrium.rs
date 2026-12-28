//! Ideal dilute sedimentation–diffusion equilibrium in a finite vertical
//! column. Independent same-mean-volume populations, no settling time,
//! interactions, particle deposition or canvas.
use std::fmt;

pub const Q: u32 = 1024;
pub const MIN_RADIUS: u32 = Q / 4;
pub const MAX_RADIUS: u32 = 2 * Q;
pub const MAX_BIAS: i32 = 4 * Q as i32;
pub const MAX_MEAN: u32 = 5000;
pub const MAX_PEAK_BOUND: u32 = 5000;
pub const BANDS: usize = 8;
pub const POINTS: usize = 65;
// Fixed accessible center coordinate height in reference particle radii.
pub const HEIGHT_OVER_REFERENCE_RADIUS: u32 = 512;
const DEN: i128 = Q as i128 * Q as i128 * Q as i128 * Q as i128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
}
impl fmt::Display for Ratio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.n, self.d)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    /// Signed buoyant potential difference across the column / k_B T,
    /// for one reference-radius sphere, in Q10.
    pub reference_bias: i32,
    /// Two independent monodisperse sphere populations with the same
    /// buoyant density contrast, radius Q10 of the reference radius.
    pub radii: [u32; 2],
    /// Common mean ideal particle volume fraction in millionths.
    pub mean_ppm: u32,
}
impl Default for Input {
    fn default() -> Self {
        Self { reference_bias: 2 * Q as i32, radii: [Q / 2, 3 * Q / 2], mean_ppm: 100 }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Bias,
    Radius,
    Mean,
    Dilution,
    Ledger,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Bias => "Reference signed thermal buoyancy bias must be -4..4", // i18n: literal — localized by the view.
            Self::Radius => "Virtual particle radius must be 1/4..2 reference radii", // i18n: literal — localized by the view.
            Self::Mean => "Mean particle volume fraction must be 1..5000 millionths", // i18n: literal — localized by the view.
            Self::Dilution => "Conservative upper bound on local volume fraction exceeds 5000 millionths", // i18n: literal — localized by the view.
            Self::Ledger => "Virtual equilibrium normalization or numerical range check failed", // i18n: literal — localized by the view.
        })
    }
}
impl std::error::Error for Error {}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    /// Signed m_b g H/(k_B T); positive bias favours the bottom.
    pub bias: Ratio,
    /// Exact conservative upper bound on local particle volume ppm.
    pub peak_bound_ppm: Ratio,
    pub peak_ppm: f64,
    pub gravity_length_over_height: Option<f64>,
    /// Mean center height weighted by particle volume, divided by H.
    pub center_height: f64,
    /// Fraction of population particle volume in each equal-height slab,
    /// from bottom to top. Integral, not sampled point/mean estimate.
    pub fractions: [f64; BANDS],
    /// Local ideal volume fraction in ppm at equally spaced center heights
    /// (bottom through top), for the common concentration-scale plot.
    pub samples_ppm: [f64; POINTS],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Comparison {
    pub input: Input,
    pub rows: [Row; 2],
}
fn positive_center(p: f64) -> f64 {
    if p < 0.125 {
        // Bernoulli expansion of 1/p - 1/(exp(p)-1) near zero.
        let s = p * p;
        0.5 + p * (-1. / 12. + s * (1. / 720. + s * (-1. / 30240. + s / 1209600.)))
    } else {
        1. / p - 1. / p.exp_m1()
    }
}
fn row(input: Input, radius: u32) -> Result<Row, Error> {
    let num = i128::from(input.reference_bias) * i128::from(radius).pow(3);
    let bias = Ratio::new(num, DEN);
    // For p=|bias|, p/(1-exp(-p)) <= 1+p, with exact p=0 limit.
    // The gate is stronger than the calculated maximum, deliberately.
    let bound = i128::from(input.mean_ppm) * (DEN + num.abs());
    if bound > i128::from(MAX_PEAK_BOUND) * DEN {
        return Err(Error::Dilution);
    }
    let peak_bound_ppm = Ratio::new(bound, DEN);
    let p = bias.value().abs();
    let mean = f64::from(input.mean_ppm);
    if num == 0 {
        return Ok(Row {
            bias,
            peak_bound_ppm,
            peak_ppm: mean,
            gravity_length_over_height: None,
            center_height: 0.5,
            fractions: [1. / BANDS as f64; BANDS],
            samples_ppm: [mean; POINTS],
        });
    }
    let den = -(-p).exp_m1();
    let peak = mean * p / den;
    let width = 1. / BANDS as f64;
    let fraction_factor = -(-p * width).exp_m1() / den;
    let mut fractions = std::array::from_fn(|j| (-p * j as f64 * width).exp() * fraction_factor);
    let mut samples_ppm = std::array::from_fn(|j| peak * (-p * j as f64 / (POINTS - 1) as f64).exp());
    let mut center = positive_center(p);
    if num < 0 {
        // Conserve the exact same analytic profile and slab integrals, reflected
        // in the accessible center coordinate. No separate overflowing exp(+p).
        fractions.reverse();
        samples_ppm.reverse();
        center = 1. - center;
    }
    let len = 1. / p;
    // Checks are numerical roundoff allowances, not renormalization,
    // adjustment of endpoint values, or physical calibration.
    if !(peak.is_finite()
        && peak > 0.
        && peak <= peak_bound_ppm.value() * (1. + 1e-14)
        && len.is_finite()
        && len > 0.
        && 0. < center
        && center < 1.)
        || !fractions.iter().all(|v| v.is_finite() && *v > 0. && *v <= 1.)
        || !samples_ppm.iter().all(|v| v.is_finite() && *v > 0. && *v <= peak)
        || (fractions.iter().sum::<f64>() - 1.).abs() > 1e-13
    {
        return Err(Error::Ledger);
    }
    Ok(Row {
        bias,
        peak_bound_ppm,
        peak_ppm: peak,
        gravity_length_over_height: Some(len),
        center_height: center,
        fractions,
        samples_ppm,
    })
}
pub fn compare(input: Input) -> Result<Comparison, Error> {
    if !(-MAX_BIAS..=MAX_BIAS).contains(&input.reference_bias) {
        return Err(Error::Bias);
    }
    if input.radii.into_iter().any(|r| !(MIN_RADIUS..=MAX_RADIUS).contains(&r)) {
        return Err(Error::Radius);
    }
    if !(1..=MAX_MEAN).contains(&input.mean_ppm) {
        return Err(Error::Mean);
    }
    let rows = [row(input, input.radii[0])?, row(input, input.radii[1])?];
    Ok(Comparison { input, rows })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() <= 1e-12 * b.abs().max(1e-30), "{a} != {b}");
    }
    #[test]
    fn finite_column_normalized_sphere_size_and_signed_reflection() {
        let c = compare(Input::default()).unwrap();
        let [a, b] = c.rows;
        assert_eq!(a.bias, Ratio::new(1, 4));
        assert_eq!(b.bias, Ratio::new(27, 4));
        assert_eq!(a.peak_bound_ppm, Ratio::new(125, 1));
        assert_eq!(b.peak_bound_ppm, Ratio::new(775, 1));
        close(a.peak_ppm, 113.02029160469496);
        close(b.peak_ppm, 675.7912702262165);
        close(a.samples_ppm[POINTS - 1], 88.02029160469496);
        close(b.samples_ppm[POINTS - 1], 0.7912702262164584);
        close(a.center_height, 0.47918833581220154);
        close(b.center_height, 0.1469758959611608);
        close(a.fractions[0], 0.13909075244867469);
        close(a.fractions[BANDS - 1], 0.11176255938390712);
        close(b.fractions[0], 0.57057343216382324);
        close(b.fractions[BANDS - 1], 0.0015533158071704344);
        close(b.fractions[..4].iter().sum::<f64>(), 0.9669140216112959);
        for r in [a, b] {
            close(r.fractions.iter().sum(), 1.);
            assert_eq!(r.samples_ppm[0], r.peak_ppm);
            assert!(r.samples_ppm.windows(2).all(|w| w[0] > w[1]));
        }
        let r = compare(Input { reference_bias: -c.input.reference_bias, ..c.input }).unwrap();
        for j in 0..2 {
            let source = c.rows[j];
            let mirrored = r.rows[j];
            let mut bands = source.fractions;
            bands.reverse();
            let mut points = source.samples_ppm;
            points.reverse();
            assert_eq!(mirrored.fractions, bands);
            assert_eq!(mirrored.samples_ppm, points);
            assert_eq!(mirrored.peak_ppm, source.peak_ppm);
            assert_eq!(mirrored.center_height, 1. - source.center_height);
            assert_eq!(mirrored.gravity_length_over_height, source.gravity_length_over_height);
        }
    }
    #[test]
    fn exact_dilute_admission_zero_and_small_nonzero_limits() {
        let base = Input { reference_bias: MAX_BIAS, radii: [Q, Q], mean_ppm: 1000 };
        let boundary = compare(base).unwrap();
        for r in boundary.rows {
            assert_eq!(r.peak_bound_ppm, Ratio::new(5000, 1));
            assert!(r.peak_ppm < 5000.);
        }
        assert_eq!(compare(Input { mean_ppm: 1001, ..base }), Err(Error::Dilution));
        let neutral = compare(Input { reference_bias: 0, mean_ppm: MAX_MEAN, ..base }).unwrap();
        for r in neutral.rows {
            assert_eq!(r.bias, Ratio::new(0, 1));
            assert_eq!(r.fractions, [0.125; BANDS]);
            assert_eq!(r.samples_ppm, [5000.; POINTS]);
            assert_eq!(r.center_height, 0.5);
            assert_eq!(r.gravity_length_over_height, None);
        }
        let near = compare(Input { reference_bias: 1, radii: [MIN_RADIUS, MIN_RADIUS], mean_ppm: 1 }).unwrap().rows[0];
        assert_eq!(near.bias, Ratio::new(1, 65_536));
        assert_eq!(near.gravity_length_over_height, Some(65_536.));
        assert!(near.center_height < 0.5 && near.center_height > 0.49999);
        close(near.center_height, 0.4999987284342448);
        assert!(near.fractions[0] > 0.125 && near.fractions[7] < 0.125);
        let tail = compare(Input { reference_bias: MAX_BIAS, radii: [MAX_RADIUS, MAX_RADIUS], mean_ppm: 151 })
            .unwrap()
            .rows[0];
        assert_eq!(tail.bias, Ratio::new(32, 1));
        assert_eq!(tail.peak_bound_ppm, Ratio::new(4983, 1));
        assert!(tail.samples_ppm[POINTS - 1] > 0. && tail.fractions[7] > 0.);
        assert_eq!(
            compare(Input { reference_bias: MAX_BIAS, radii: [MAX_RADIUS, MAX_RADIUS], mean_ppm: 152 }),
            Err(Error::Dilution)
        );
        assert_eq!(compare(Input { mean_ppm: 0, ..base }), Err(Error::Mean));
        assert_eq!(compare(Input { reference_bias: 0, radii: [0, Q], ..base }), Err(Error::Radius));
        assert_eq!(compare(Input { reference_bias: MAX_BIAS + 1, ..base }), Err(Error::Bias));
    }
}
