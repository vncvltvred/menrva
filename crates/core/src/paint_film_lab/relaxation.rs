//! Detached finite tensile ramp and held-strain relaxation comparison.
//! One initially relaxed, nonaging standard linear solid. No real time,
//! specimen fit, temperature/moisture response or canvas.
use std::fmt;

pub const Q: u32 = 1024;
pub const STRAIN_SCALE: u32 = 1_000_000;
pub const MAX_STRAIN: u32 = 10_000;
pub const MIN_MODULUS: u32 = Q / 16;
pub const MAX_MODULUS: u32 = 64 * Q;
pub const MIN_RAMP: u32 = Q / 16;
pub const MAX_DURATION: u32 = 16 * Q;
pub const SEGMENTS: usize = 32;
pub const SAMPLES: usize = 2 * SEGMENTS + 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    /// Final tensile strain in millionths of length.
    pub strain: u32,
    /// Equilibrium and transient branch moduli, both Q10 of the same virtual reference.
    pub equilibrium: u32,
    pub transient: u32,
    /// Two independent ramp durations and one common hold, Q10 of a declared reference time.
    pub ramp: [u32; 2],
    pub hold: u32,
}
impl Default for Input {
    fn default() -> Self {
        Self { strain: 5000, equilibrium: 4 * Q, transient: 12 * Q, ramp: [Q / 8, 4 * Q], hold: 2 * Q }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Strain,
    Modulus,
    Time,
    Ledger,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Strain => "Tensile strain must be at most 10000 millionths", // i18n: literal — localized by the view.
            Self::Modulus => "Equilibrium modulus must be 1/16..64 and transient modulus 0..64", // i18n: literal — localized by the view.
            Self::Time => "Both finite ramps must be 1/16..16 and common hold 0..16 reference times", // i18n: literal — localized by the view.
            Self::Ledger => "Virtual stress or mechanical-energy ledger outside numerical domain", // i18n: literal — localized by the view.
        })
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    /// Time from loading start, in units of the branch relaxation time (if active).
    pub time: f64,
    pub strain: f64,
    /// Normalized total tensile stress.
    pub stress: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct History {
    pub ramp_end: Sample,
    pub hold_end: Sample,
    pub work: f64,
    pub stored_ramp: f64,
    pub loss_ramp: f64,
    pub stored_hold: f64,
    pub loss_hold: f64,
    /// Both phases, with the ramp/hold joint exactly at SEGMENTS.
    pub samples: [Sample; SAMPLES],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Comparison {
    pub input: Input,
    pub instant_peak: f64,
    pub equilibrium_stress: f64,
    pub histories: [History; 2],
}
fn q(x: u32) -> f64 {
    f64::from(x) / f64::from(Q)
}

// Integrals of s'=E_m e' - s/τ with time normalized by τ.
// For a ramp to ε over R, s/(E_m ε)=(1-exp(-t))/R.
// Use the stable one-minus-exponential even at the first plotted sample.
fn rise(t: f64) -> f64 {
    -(-t).exp_m1()
}

fn history(e: f64, eq: f64, em: f64, r: f64, h: f64) -> Result<History, Error> {
    let relaxed = eq * e;
    let instant = (eq + em) * e;
    let a = rise(r);
    let fraction = a / r;
    let branch = em * e * fraction;
    let end_fraction = fraction * (-h).exp();
    let end_branch = em * e * end_fraction;
    let ramp_end = Sample { time: r, strain: e, stress: relaxed + branch };
    let hold_end = Sample { time: r + h, strain: e, stress: relaxed + end_branch };
    // Normalize all mechanical energy densities by the same stress unit.
    // No division by a zero transient modulus in the pure elastic control.
    let eq_energy = eq * e * e / 2.;
    let scale = em * e * e;
    let stored_ramp = eq_energy + 0.5 * scale * fraction * fraction;
    let stored_hold = eq_energy + 0.5 * scale * end_fraction * end_fraction;
    // Ramp external work: integrate σ ε-dot.
    // Ramp loss: integrate branch-stress squared / viscosity, independently.
    // r >= 1/16 keeps subtraction in these analytic integrals well resolved.
    let work = eq_energy + scale * (r - a) / (r * r);
    let loss_ramp = scale * (r - a - 0.5 * a * a) / (r * r);
    // The held strain does no additional work. Use -expm1 for the dissipated
    // fraction rather than losing it to subtraction of close stored energies.
    let loss_hold = 0.5 * scale * fraction * fraction * rise(2. * h);
    let samples = std::array::from_fn(|i| {
        if i == SEGMENTS {
            ramp_end
        } else if i == 2 * SEGMENTS {
            hold_end
        } else if i < SEGMENTS {
            let t = r * i as f64 / SEGMENTS as f64;
            let strain = e * i as f64 / SEGMENTS as f64;
            Sample { time: t, strain, stress: eq * strain + em * e * rise(t) / r }
        } else {
            let t = h * (i - SEGMENTS) as f64 / SEGMENTS as f64;
            Sample { time: r + t, strain: e, stress: relaxed + branch * (-t).exp() }
        }
    });
    let amounts = [work, stored_ramp, loss_ramp, stored_hold, loss_hold];
    // Roundoff allowance, not a physical threshold or a clipped output.
    let tolerance = 2e-13 * work;
    if !amounts.into_iter().all(|x| x.is_finite() && x >= 0.)
        || (work - stored_ramp - loss_ramp).abs() > tolerance
        || (stored_ramp - stored_hold - loss_hold).abs() > tolerance
        || (work - stored_hold - loss_ramp - loss_hold).abs() > tolerance
        || ramp_end.stress > instant + instant * 1e-15
        || hold_end.stress < relaxed
        || hold_end.stress > ramp_end.stress
        || !samples.iter().all(|p| p.time.is_finite() && p.strain >= 0. && p.stress.is_finite() && p.stress >= 0.)
    {
        return Err(Error::Ledger);
    }
    Ok(History { ramp_end, hold_end, work, stored_ramp, loss_ramp, stored_hold, loss_hold, samples })
}
pub fn compare(input: Input) -> Result<Comparison, Error> {
    if input.strain > MAX_STRAIN {
        return Err(Error::Strain);
    }
    if !(MIN_MODULUS..=MAX_MODULUS).contains(&input.equilibrium) || input.transient > MAX_MODULUS {
        return Err(Error::Modulus);
    }
    if input.ramp.into_iter().any(|r| !(MIN_RAMP..=MAX_DURATION).contains(&r)) || input.hold > MAX_DURATION {
        return Err(Error::Time);
    }
    let e = f64::from(input.strain) / f64::from(STRAIN_SCALE);
    let eq = q(input.equilibrium);
    let em = q(input.transient);
    let histories =
        [history(e, eq, em, q(input.ramp[0]), q(input.hold))?, history(e, eq, em, q(input.ramp[1]), q(input.hold))?];
    Ok(Comparison { input, instant_peak: (eq + em) * e, equilibrium_stress: eq * e, histories })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() <= 3e-13 * b.abs().max(1e-20), "{a} != {b}");
    }
    #[test]
    fn finite_ramp_same_hold_and_independent_energy_reference() {
        let c = compare(Input::default()).unwrap();
        close(c.instant_peak, 0.08);
        close(c.equilibrium_stress, 0.02);
        let [a, b] = c.histories;
        // High precision hereditary-integral / independent dissipation reference.
        close(a.ramp_end.stress, 0.076401486759394205);
        close(a.hold_end.stress, 0.027633111185548676);
        close(b.ramp_end.stress, 0.034725265416668985);
        close(b.hold_end.stress, 0.021992847965899197);
        close(a.work, 0.00019394052962423174);
        close(a.loss_ramp, 0.000011393541762976735);
        close(a.loss_hold, 0.0001301193050957988);
        close(b.work, 0.00010659341822916377);
        close(b.loss_ramp, 0.000047558691496190946);
        close(b.loss_hold, 0.000008869249940673294);
        for row in [a, b] {
            assert_eq!(row.samples[0], Sample::default());
            assert_eq!(row.samples[SEGMENTS], row.ramp_end);
            assert_eq!(row.samples[2 * SEGMENTS], row.hold_end);
            assert!(
                row.samples[..=SEGMENTS].windows(2).all(|w| w[1].strain > w[0].strain && w[1].stress > w[0].stress)
            );
            assert!(
                row.samples[SEGMENTS..].windows(2).all(|w| w[1].strain == w[0].strain && w[1].stress < w[0].stress)
            );
            close(row.work, row.stored_hold + row.loss_ramp + row.loss_hold);
        }
        assert!(a.ramp_end.stress > b.ramp_end.stress);
        assert!(a.hold_end.stress > b.hold_end.stress);
        assert!(a.loss_ramp < b.loss_ramp);
        assert!(a.loss_hold > b.loss_hold);
        let reverse = compare(Input { ramp: [4 * Q, Q / 8], ..c.input }).unwrap();
        assert_eq!(reverse.histories, [b, a]);
        let same = compare(Input { ramp: [Q, Q], ..c.input }).unwrap();
        assert_eq!(same.histories[0], same.histories[1]);
    }
    #[test]
    fn exact_elastic_zero_and_duration_boundaries() {
        let base = Input::default();
        let elastic = compare(Input { transient: 0, ..base }).unwrap();
        for row in elastic.histories {
            assert_eq!(row.ramp_end.stress, elastic.instant_peak);
            assert_eq!(row.hold_end.stress, elastic.equilibrium_stress);
            assert_eq!(row.work, row.stored_hold);
            assert_eq!([row.loss_ramp, row.loss_hold], [0., 0.]);
        }
        let zero = compare(Input { strain: 0, ..base }).unwrap();
        for row in zero.histories {
            assert_eq!([row.work, row.loss_ramp, row.loss_hold, row.stored_hold], [0.; 4]);
            assert!(row.samples.iter().all(|p| p.stress == 0. && p.strain == 0.));
        }
        let edge = Input {
            strain: MAX_STRAIN,
            equilibrium: MIN_MODULUS,
            transient: MAX_MODULUS,
            ramp: [MIN_RAMP, MAX_DURATION],
            hold: 0,
        };
        let no_hold = compare(edge).unwrap();
        for row in no_hold.histories {
            assert_eq!(row.hold_end, row.ramp_end);
            assert_eq!(row.loss_hold, 0.);
            assert_eq!(row.stored_hold, row.stored_ramp);
            assert!(row.loss_ramp > 0.);
        }
        assert!(compare(Input { hold: MAX_DURATION, ..edge }).is_ok());
        assert_eq!(compare(Input { strain: MAX_STRAIN + 1, ..edge }), Err(Error::Strain));
        assert_eq!(compare(Input { equilibrium: MIN_MODULUS - 1, ..edge }), Err(Error::Modulus));
        assert_eq!(compare(Input { ramp: [MIN_RAMP - 1, MAX_DURATION], ..edge }), Err(Error::Time));
        assert_eq!(compare(Input { ramp: [MIN_RAMP, MAX_DURATION + 1], ..edge }), Err(Error::Time));
        assert_eq!(compare(Input { hold: MAX_DURATION + 1, ..edge }), Err(Error::Time));
        assert_eq!(compare(Input { strain: 0, ramp: [0, MAX_DURATION], ..edge }), Err(Error::Time));
    }
}
