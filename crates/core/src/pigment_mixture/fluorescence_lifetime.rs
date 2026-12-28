//! Detached authored fluorescence gate arithmetic, not measured FLIM,
//! a spectral light budget or pigment/binder identification. Three
//! consecutive equal-duration gates after ideal impulse excitation;
//! equal exposure, sensitivity and a declared identical background in
//! each gate. The single-exponential assumption is tested algebraically,
//! not fitted to noisy observations. Silva et al. (2018), Eq. 1,
//! doi:10.1155/2018/1371386; see the instrument-response limits in §4.

pub const MAX_GATE_PS: u32 = 1_000_000;
pub const MAX_COUNT: u32 = 1_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    /// Common gate duration and separation between consecutive gate starts.
    pub gate_ps: u32,
    /// Authored integer integrated counts, not instantaneous intensities.
    pub observed: [u32; 3],
    pub background: u32,
}

impl Default for Input {
    fn default() -> Self {
        Self { gate_ps: 2000, observed: [105, 55, 30], background: 5 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    GateWidth,
    CountBound,
    NonpositiveSignal,
    NondecayingPair,
    NonfiniteResult,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Report {
    pub input: Input,
    pub corrected: [u32; 3],
    /// Adjacent ratios b/a and c/b of background-corrected integrated counts.
    pub ratios: [f64; 2],
    /// Apparent single-exponential lifetimes for pairs 1–2 and 2–3 (ns).
    pub apparent_ns: [f64; 2],
    /// Expected third corrected gate from gates 1–2: b²/a. Retain the
    /// exact integer numerator, even if b²/a rounds to the observed c.
    pub expected_third_numerator: u64,
    /// Exact signed residual numerator a*c-b², denominator corrected[0].
    pub residual_numerator: i64,
    pub expected_third: f64,
    pub residual: f64,
    /// Only the exact geometric progression of authored positive counts
    /// permits a shared ideal lifetime. Not a statistical goodness-of-fit.
    pub common_ns: Option<f64>,
}

/// Model: gate j integrates A*exp(-t/tau) over j*d..(j+1)*d. Its ratio
/// to the previous gate is exp(-d/tau), since all widths and offsets are
/// equal to d. The first two corrected integrals predict b²/a for gate 3.
/// With counts <= 1e9, all count products fit exactly in i64. Compute
/// the signed cross product before dividing to avoid cancelling away
/// a real residual. Near-equal pair lifetimes use log1p((a-b)/b), not
/// log(a/b) of a rounded near-unity ratio.
pub fn evaluate(input: Input) -> Result<Report, Error> {
    if !(1..=MAX_GATE_PS).contains(&input.gate_ps) {
        return Err(Error::GateWidth);
    }
    if input.background > MAX_COUNT || input.observed.iter().any(|&v| v > MAX_COUNT) {
        return Err(Error::CountBound);
    }
    if input.observed.iter().any(|&v| v <= input.background) {
        return Err(Error::NonpositiveSignal);
    }
    let corrected = input.observed.map(|v| v - input.background);
    let [a, b, c] = corrected;
    if !(a > b && b > c) {
        return Err(Error::NondecayingPair);
    }
    let d_ns = f64::from(input.gate_ps) / 1000.;
    let pair = |hi: u32, lo: u32| d_ns / (f64::from(hi - lo) / f64::from(lo)).ln_1p();
    let apparent_ns = [pair(a, b), pair(b, c)];
    if apparent_ns.iter().any(|&v| !v.is_finite() || v <= 0.) {
        return Err(Error::NonfiniteResult);
    }
    let expected_third_numerator = u64::from(b) * u64::from(b);
    let residual_numerator = i64::from(a) * i64::from(c) - i64::from(b) * i64::from(b);
    let expected_third = expected_third_numerator as f64 / f64::from(a);
    let residual = residual_numerator as f64 / f64::from(a);
    Ok(Report {
        input,
        corrected,
        ratios: [f64::from(b) / f64::from(a), f64::from(c) / f64::from(b)],
        apparent_ns,
        expected_third_numerator,
        residual_numerator,
        expected_third,
        residual,
        common_ns: (residual_numerator == 0).then_some(apparent_ns[0]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() <= b.abs() * 2e-14, "{a} != {b}");
    }

    #[test]
    fn fluorescence_gate_integral_and_exact_single_decay_consistency() {
        let input = Input::default();
        let ideal = evaluate(input).unwrap();
        assert_eq!(ideal.corrected, [100, 50, 25]);
        assert_eq!(ideal.ratios, [0.5, 0.5]);
        for tau in ideal.apparent_ns {
            close(tau, 2. / 2_f64.ln());
        }
        assert_eq!(ideal.common_ns, Some(ideal.apparent_ns[0]));
        assert_eq!(ideal.expected_third_numerator, 2500);
        assert_eq!(ideal.expected_third, 25.);
        assert_eq!(ideal.residual_numerator, 0);
        assert_eq!(ideal.residual, 0.);
        let mixed = evaluate(Input { observed: [105, 55, 40], ..input }).unwrap();
        assert_eq!(mixed.corrected, [100, 50, 35]);
        assert_eq!(mixed.apparent_ns[0], ideal.apparent_ns[0]);
        close(mixed.apparent_ns[1], 2. / (50_f64 / 35.).ln());
        assert_eq!(mixed.common_ns, None);
        assert_eq!(mixed.residual_numerator, 1000);
        assert_eq!(mixed.residual, 10.);
        let quicker = evaluate(Input { observed: [105, 55, 20], ..input }).unwrap();
        assert!(quicker.apparent_ns[1] < ideal.apparent_ns[1]);
        assert_eq!(quicker.residual, -10.);
        assert_eq!(quicker.common_ns, None);
        // Equal correction ratios survive changes in declared background
        // and absolute intensity, not a change in gate duration.
        let scaled = evaluate(Input { gate_ps: 4000, observed: [311, 161, 86], background: 11 }).unwrap();
        assert_eq!(scaled.corrected, [300, 150, 75]);
        assert_eq!(scaled.ratios, ideal.ratios);
        assert_eq!(scaled.apparent_ns, ideal.apparent_ns.map(|t| 2. * t));
        assert_eq!(scaled.common_ns, Some(2. * ideal.apparent_ns[0]));
    }

    #[test]
    fn fluorescence_gate_near_unity_exact_residual_and_refusals() {
        let input = Input { gate_ps: MAX_GATE_PS, observed: [MAX_COUNT, MAX_COUNT - 1, MAX_COUNT - 2], background: 0 };
        let result = evaluate(input).unwrap();
        // Direct floating subtraction would round b²/a to c, hiding the
        // exact one-count-product discrepancy. No common lifetime here.
        assert_eq!(result.expected_third, f64::from(result.corrected[2]));
        assert_eq!(result.residual_numerator, -1);
        assert_eq!(result.residual, -1e-9);
        assert_eq!(result.common_ns, None);
        close(result.apparent_ns[0], 999_999_999_500.);
        let exact = evaluate(Input { observed: [999_950_884, 999_919_262, 999_887_641], ..input }).unwrap();
        assert_eq!(exact.residual_numerator, 0);
        assert!(exact.common_ns.is_some());
        assert_eq!(evaluate(Input { gate_ps: 0, ..input }), Err(Error::GateWidth));
        assert_eq!(evaluate(Input { gate_ps: MAX_GATE_PS + 1, ..input }), Err(Error::GateWidth));
        assert_eq!(evaluate(Input { observed: [MAX_COUNT + 1, 50, 25], ..input }), Err(Error::CountBound));
        assert_eq!(evaluate(Input { background: MAX_COUNT + 1, ..input }), Err(Error::CountBound));
        assert_eq!(evaluate(Input { observed: [105, 55, 5], background: 5, ..input }), Err(Error::NonpositiveSignal));
        assert_eq!(evaluate(Input { observed: [105, 55, 4], background: 5, ..input }), Err(Error::NonpositiveSignal));
        for observed in [[100, 100, 25], [100, 70, 70], [100, 50, 51]] {
            assert_eq!(evaluate(Input { observed, ..input }), Err(Error::NondecayingPair));
        }
    }
}
