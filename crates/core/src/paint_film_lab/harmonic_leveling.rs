//! Linear long-wave leveling of two distinct sinusoidal modes on a
//! horizontal supported Newtonian film. Analytical normalized comparison,
//! no nonlinear film transport, real time, rheology fitting or canvas.
use std::{f64::consts::TAU, fmt};

pub const Q: u32 = 1024;
pub const TIME_Q: u32 = 65_536;
pub const MAX_GRAVITY: u32 = 16 * Q;
pub const MAX_TIME: u32 = 4 * TIME_Q;
pub const MAX_MODE: u32 = 8;
pub const AMP_SCALE: i32 = 1_000_000;
pub const MAX_AMPLITUDE: i32 = 50_000;
pub const PERIOD_OVER_MEAN_THICKNESS: u32 = 512;
pub const MAX_EXPONENT: u32 = 48;
pub const POINTS: usize = 129;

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
pub struct Mode {
    /// Number of periods within the common spatial interval.
    pub wave: u32,
    /// Signed cosine amplitude relative to mean thickness in millionths.
    pub amplitude: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    pub modes: [Mode; 2],
    /// B = rho*g/(gamma*k0²) for stabilizing normal gravity (Q10).
    pub gravity: u32,
    /// theta = t*gamma*h0³*k0⁴/(3 eta) as Q16, not seconds.
    pub duration: u32,
}
impl Default for Input {
    fn default() -> Self {
        Self {
            modes: [Mode { wave: 1, amplitude: 20_000 }, Mode { wave: 4, amplitude: 25_000 }],
            gravity: Q,
            duration: TIME_Q / 64,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Mode,
    Amplitude,
    Controls,
    Exponent,
    Ledger,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Mode => "Two distinct integer spatial harmonics in 1..8 are required", // i18n: literal — localized by the view.
            Self::Amplitude => "Sum of absolute relative mode amplitudes must not exceed 50000 millionths", // i18n: literal — localized by the view.
            Self::Controls => "Normal gravity ratio or normalized duration outside declared ranges", // i18n: literal — localized by the view.
            Self::Exponent => "Selected duration and rate exceed the bounded decay exponent of 48", // i18n: literal — localized by the view.
            Self::Ledger => "Virtual periodic height or mechanical-energy check failed", // i18n: literal — localized by the view.
        })
    }
}
impl std::error::Error for Error {}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModeResult {
    pub rate: Ratio,
    pub exponent: Ratio,
    pub factor: f64,
    pub amplitude: f64,
    pub energy_initial: f64,
    pub energy_remaining: f64,
    pub loss: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct History {
    /// Normalized gravity of this condition: 0 for separate capillary control.
    pub gravity: u32,
    pub modes: [ModeResult; 2],
    pub energy_initial: f64,
    pub energy_remaining: f64,
    pub loss: f64,
    pub rms_remaining: f64,
    /// Signed perturbation h/h0 − 1, not absolute height. The final
    /// sample repeats the analytic periodic endpoint.
    pub points: [f64; POINTS],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Comparison {
    pub input: Input,
    pub initial_points: [f64; POINTS],
    pub rms_initial: f64,
    pub histories: [History; 2],
}
fn normalized_amplitude(x: i32) -> f64 {
    f64::from(x) / f64::from(AMP_SCALE)
}
/// The analytic cosine on the exact integer sampling lattice. Reduce
/// the phase before any floating conversion; a mathematical quarter-cycle
/// zero must not swamp another mode decayed by many orders of magnitude.
fn sample_cosine(wave: u32, j: usize) -> f64 {
    const PERIOD: usize = POINTS - 1;
    const HALF: usize = PERIOD / 2;
    const QUARTER: usize = PERIOD / 4;
    let phase = (wave as usize * j) % PERIOD;
    // Cosine is even, and cos(pi-x) = -cos(x). Fold into its
    // first quadrant so equivalent phases share exactly the same
    // numerical magnitude as well as the exact cardinal values.
    let folded = phase.min(PERIOD - phase);
    match folded {
        0 => 1.,
        QUARTER => 0.,
        HALF => -1.,
        p if p < QUARTER => (TAU * (p as f64 / PERIOD as f64)).cos(),
        p => -(TAU * ((HALF - p) as f64 / PERIOD as f64)).cos(),
    }
}
fn samples(modes: [Mode; 2], coeffs: [f64; 2]) -> [f64; POINTS] {
    std::array::from_fn(|j| coeffs[0] * sample_cosine(modes[0].wave, j) + coeffs[1] * sample_cosine(modes[1].wave, j))
}
fn rms(coeffs: [f64; 2]) -> f64 {
    coeffs[0].hypot(coeffs[1]) / std::f64::consts::SQRT_2
}
fn mode(m: Mode, b: u32, t: u32) -> Result<ModeResult, Error> {
    // Long-wave capillary plus normal hydrostatic leveling rate n^4+B*n².
    let n = i128::from(m.wave);
    let rate_n = n.pow(4) * i128::from(Q) + i128::from(b) * n * n;
    let exponent_n = rate_n * i128::from(t);
    let exponent_d = i128::from(Q) * i128::from(TIME_Q);
    if exponent_n > i128::from(MAX_EXPONENT) * exponent_d {
        return Err(Error::Exponent);
    }
    let rate = Ratio::new(rate_n, i128::from(Q));
    let exponent = Ratio::new(exponent_n, exponent_d);
    let e = exponent.value();
    let a = normalized_amplitude(m.amplitude);
    let factor = (-e).exp();
    let amplitude = a * factor;
    // Excess mechanical energy per area in common reference
    // gamma*h0²*k0². Orthogonal distinct integer cosine modes.
    let stiffness = f64::from(m.wave).powi(2) + f64::from(b) / f64::from(Q);
    let energy_initial = stiffness * a * a / 4.;
    let energy_remaining = stiffness * amplitude * amplitude / 4.;
    let loss = energy_initial * -(-2. * e).exp_m1();
    if !(factor.is_finite()
        && factor > 0.
        && factor <= 1.
        && amplitude.abs() <= a.abs()
        && energy_initial.is_finite()
        && energy_remaining.is_finite()
        && loss.is_finite()
        && (0.0..=energy_initial).contains(&energy_remaining)
        && (0.0..=energy_initial).contains(&loss))
        || a != 0. && amplitude == 0.
        || (energy_initial - energy_remaining - loss).abs() > 1e-13 * energy_initial
    {
        return Err(Error::Ledger);
    }
    Ok(ModeResult { rate, exponent, factor, amplitude, energy_initial, energy_remaining, loss })
}
fn history(input: Input, b: u32) -> Result<History, Error> {
    let modes = [mode(input.modes[0], b, input.duration)?, mode(input.modes[1], b, input.duration)?];
    let coeffs = modes.map(|m| m.amplitude);
    let points = samples(input.modes, coeffs);
    let energy_initial = modes.iter().map(|m| m.energy_initial).sum::<f64>();
    let energy_remaining = modes.iter().map(|m| m.energy_remaining).sum::<f64>();
    let loss = modes.iter().map(|m| m.loss).sum::<f64>();
    if (energy_initial - energy_remaining - loss).abs() > 1e-13 * energy_initial
        || points[..POINTS - 1].iter().sum::<f64>().abs() / (POINTS - 1) as f64 > 1e-14
        || points.iter().any(|p| !p.is_finite() || p.abs() > f64::from(MAX_AMPLITUDE) / f64::from(AMP_SCALE) + 1e-14)
    {
        return Err(Error::Ledger);
    }
    Ok(History { gravity: b, modes, energy_initial, energy_remaining, loss, rms_remaining: rms(coeffs), points })
}
pub fn compare(input: Input) -> Result<Comparison, Error> {
    if input.modes[0].wave == input.modes[1].wave || input.modes.iter().any(|m| !(1..=MAX_MODE).contains(&m.wave)) {
        return Err(Error::Mode);
    }
    if input.modes.iter().map(|m| u64::from(m.amplitude.unsigned_abs())).sum::<u64>() > MAX_AMPLITUDE as u64 {
        return Err(Error::Amplitude);
    }
    if input.gravity > MAX_GRAVITY || input.duration > MAX_TIME {
        return Err(Error::Controls);
    }
    let coeffs = input.modes.map(|m| normalized_amplitude(m.amplitude));
    let initial_points = samples(input.modes, coeffs);
    let histories = [history(input, 0)?, history(input, input.gravity)?];
    Ok(Comparison { input, initial_points, rms_initial: rms(coeffs), histories })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() <= 1e-12 * b.abs().max(1e-100), "{a} != {b}");
    }
    #[test]
    fn separate_capillary_and_hydrostatic_harmonics_and_energy() {
        let c = compare(Input::default()).unwrap();
        let [cap, combined] = c.histories;
        assert_eq!(cap.modes.map(|m| m.rate), [Ratio::new(1, 1), Ratio::new(256, 1)]);
        assert_eq!(combined.modes.map(|m| m.rate), [Ratio::new(2, 1), Ratio::new(272, 1)]);
        assert_eq!(combined.modes.map(|m| m.exponent), [Ratio::new(1, 32), Ratio::new(17, 4)]);
        close(cap.modes[0].amplitude, 0.019689928740108168);
        close(cap.modes[1].amplitude, 0.0004578909722183545);
        close(combined.modes[0].amplitude, 0.019384664689526882);
        close(combined.modes[1].amplitude, 0.00035660584772498138);
        close(cap.rms_remaining, 0.013926646364666849);
        close(combined.rms_remaining, 0.013709347046012475);
        close(cap.energy_initial, 0.0026);
        close(cap.energy_remaining, 0.00009776198001739069);
        close(combined.energy_initial, 0.00285625);
        close(combined.energy_remaining, 0.00018842307541787968);
        close(combined.loss, 0.0026678269245821203);
        for h in [cap, combined] {
            close(h.energy_remaining + h.loss, h.energy_initial);
            assert_eq!(h.points[0], h.points[POINTS - 1]);
            assert!(h.points[..POINTS - 1].iter().sum::<f64>().abs() < 1e-13);
            assert!(h.rms_remaining < c.rms_initial);
        }
        assert!(combined.rms_remaining < cap.rms_remaining);
        let swapped = compare(Input { modes: [c.input.modes[1], c.input.modes[0]], ..c.input }).unwrap();
        assert_eq!(swapped.initial_points, c.initial_points);
        assert_eq!(swapped.histories[1].modes, [combined.modes[1], combined.modes[0]]);
        let neg = c.input.modes.map(|m| Mode { amplitude: -m.amplitude, ..m });
        let opposite = compare(Input { modes: neg, ..c.input }).unwrap();
        assert_eq!(opposite.histories[1].points, combined.points.map(|p| -p));
        assert_eq!(opposite.histories[1].energy_remaining, combined.energy_remaining);
    }
    #[test]
    fn harmonic_exact_phase_lattice_cardinal_nodes_preserve_small_surviving_mode() {
        let period = POINTS - 1;
        for wave in 1..=MAX_MODE {
            for j in 0..POINTS {
                let phase = (wave as usize * j) % period;
                let value = sample_cosine(wave, j);
                let opposite = sample_cosine(wave, period - j);
                assert_eq!(value.to_bits(), opposite.to_bits());
                match phase {
                    0 => assert_eq!(value.to_bits(), 1_f64.to_bits()),
                    32 | 96 => assert_eq!(value.to_bits(), 0_f64.to_bits()),
                    64 => assert_eq!(value.to_bits(), (-1_f64).to_bits()),
                    _ => assert!(value.abs() < 1. && value != 0.),
                }
                let half_shift = sample_cosine(wave, (j + period / 2) % period);
                assert_eq!(half_shift, if wave % 2 == 1 { -value } else { value });
            }
        }
        let input = Input {
            modes: [Mode { wave: 1, amplitude: 25_000 }, Mode { wave: 8, amplitude: 25_000 }],
            gravity: 0,
            duration: 768,
        };
        let r = compare(input).unwrap();
        assert_eq!(r.histories[0], r.histories[1]);
        let h = r.histories[0];
        assert_eq!(h.modes[1].exponent, Ratio::new(48, 1));
        let remaining = h.modes[1].amplitude;
        close(remaining, 3.5629102068523375e-23);
        for j in [32, 96] {
            assert_eq!(r.initial_points[j].to_bits(), 0.025_f64.to_bits());
            assert_eq!(h.points[j].to_bits(), remaining.to_bits());
            assert!(h.points[j] > 0.);
        }
        assert_eq!(h.points[0].to_bits(), h.points[128].to_bits());
        close(h.energy_remaining + h.loss, h.energy_initial);
        assert!(h.points[..128].iter().sum::<f64>().abs() < 1e-13);

        // Full sign inversion changes only the signed profiles, never
        // the rate, remaining factor, RMS or excess energy accounting.
        let inverted =
            compare(Input { modes: input.modes.map(|m| Mode { amplitude: -m.amplitude, ..m }), ..input }).unwrap();
        assert_eq!(inverted.initial_points, r.initial_points.map(|p| -p));
        assert_eq!(inverted.histories[0].points, h.points.map(|p| -p));
        assert_eq!(inverted.histories[0].energy_initial, h.energy_initial);
        assert_eq!(inverted.histories[0].energy_remaining, h.energy_remaining);
        assert_eq!(inverted.histories[0].loss, h.loss);
        assert_eq!(inverted.histories[0].rms_remaining, h.rms_remaining);
        for j in [32, 96] {
            assert_eq!(inverted.histories[0].points[j].to_bits(), (-remaining).to_bits());
        }
        assert_eq!(compare(Input { duration: 769, ..input }), Err(Error::Exponent));
        eprintln!("HARMONIC INTEGER CARDINAL PHASE EXECUTED exact surviving mode, endpoint, sign and unchanged energy");
    }

    #[test]
    fn exact_amplitude_exponent_refusal_and_flat_controls() {
        let base = Input {
            modes: [Mode { wave: 1, amplitude: -25_000 }, Mode { wave: 4, amplitude: 25_000 }],
            gravity: 0,
            duration: 12_288,
        };
        let boundary = compare(base).unwrap();
        assert_eq!(boundary.histories[0], boundary.histories[1]);
        assert_eq!(boundary.histories[0].modes[1].exponent, Ratio::new(48, 1));
        assert!(boundary.histories[0].modes[1].amplitude > 0.);
        assert!(boundary.histories[0].modes[1].energy_remaining > 0.);
        assert_eq!(compare(Input { duration: 12_289, ..base }), Err(Error::Exponent));
        assert_eq!(
            compare(Input { modes: [Mode { amplitude: -25_001, ..base.modes[0] }, base.modes[1]], ..base }),
            Err(Error::Amplitude)
        );
        assert_eq!(compare(Input { modes: [base.modes[0], base.modes[0]], ..base }), Err(Error::Mode));
        let zero = compare(Input { duration: 0, gravity: Q, ..base }).unwrap();
        for h in zero.histories {
            assert_eq!(h.points, zero.initial_points);
            assert_eq!(h.loss, 0.);
            assert_eq!(h.energy_initial, h.energy_remaining);
        }
        let flat = compare(Input { modes: base.modes.map(|m| Mode { amplitude: 0, ..m }), ..base }).unwrap();
        for h in flat.histories {
            assert_eq!(h.points, [0.; POINTS]);
            assert_eq!(h.energy_initial, 0.);
            assert_eq!(h.loss, 0.);
        }
        assert_eq!(
            compare(Input { modes: base.modes.map(|m| Mode { amplitude: 0, ..m }), duration: 12_289, ..base }),
            Err(Error::Exponent)
        );
    }
}
