//! Optional Type A estimate for the mean of independent paired scalar
//! readings under an already-admitted shared measurement condition.
//! The original recorded samples remain references, not inferred means.
//! NIST TN 1297 §3 and Appendix A (A-5); paired differences as in NIST
//! Engineering Statistics Handbook §7.3.1.1.
use super::{Error as ComparisonError, Input, Measurement, Origin, compare, displayed_rounded};
use crate::{tr, trf};

pub const MIN_PAIRS: usize = 2;
pub const MAX_PAIRS: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Coordinate {
    X,
    Y,
    Z,
    #[default]
    Lightness,
    A,
    B,
}
impl Coordinate {
    pub fn available(a: &Measurement, b: &Measurement) -> Option<[Self; 3]> {
        match (a.input(), b.input()) {
            (Input::Xyz(_), Input::Xyz(_)) => Some([Self::X, Self::Y, Self::Z]),
            (Input::Lab(_), Input::Lab(_)) => Some([Self::Lightness, Self::A, Self::B]),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
            Self::Lightness => "L*",
            Self::A => "a*",
            Self::B => "b*",
        }
    }
    fn select(self, [x, y, z]: [f64; 3]) -> f64 {
        match self {
            Self::X | Self::Lightness => x,
            Self::Y | Self::A => y,
            Self::Z | Self::B => z,
        }
    }
    fn value(self, sample: &Measurement) -> f64 {
        match sample.input() {
            Input::Xyz(v) | Input::Lab(v) => self.select(v),
        }
    }
    pub fn admits_reading(self, value: f64, sample: &Measurement) -> bool {
        value.is_finite()
            && match self {
                Self::X | Self::Y | Self::Z => (0.0..=self.select(sample.condition().white())).contains(&value),
                Self::Lightness => (0.0..=100.0).contains(&value),
                Self::A | Self::B => (-500.0..=500.0).contains(&value),
            }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Comparison(ComparisonError),
    Source,
    ConfirmPairs,
    PairCount,
    Reading(usize, usize),
    Unrepresentable,
}
impl Error {
    pub fn message(self) -> String {
        match self {
            Self::Comparison(e) => e.message().into(),
            Self::Source => tr("Choose one shared original coordinate of two XYZ or two Lab input samples. Mixed input representations are not admitted.").into(),
            Self::ConfirmPairs => tr("Declare that each row is a matched A/B repeat and that rows are independent repeated observations of the stated samples under the shared condition and protocol.").into(),
            Self::PairCount => tr("Supply between 2 and 32 complete paired scalar observations.").into(),
            Self::Reading(row, side) => trf(
                "Paired reading {0}, sample {1}: value is outside the admitted scalar coordinate domain or not finite.",
                &[("0", &(row + 1)), ("1", &if side == 0 { "A" } else { "B" })],
            ),
            Self::Unrepresentable => tr("The paired mean or nonzero repeat scatter cannot be represented at numerical precision; no Type A estimate admitted.").into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub coordinate: Coordinate,
    pub origin: Origin,
    pub recorded_a: f64,
    pub recorded_b: f64,
    pairs: Vec<[f64; 2]>,
    pub mean_difference: f64,
    pub sample_sd: f64,
    pub standard_of_mean: f64,
}
fn original(value: f64) -> String {
    if value == 0. {
        value.to_string()
    } else if value.abs() < 1e-6 || value.abs() >= 1e6 {
        format!("{value:e}")
    } else {
        value.to_string()
    }
}
impl Report {
    pub fn summary(&self) -> String {
        let n = self.pairs.len();
        trf(
            "Detached Type A paired repeatability ({coordinate}, differences B-A)\n{origin}\nOriginal recorded scalar A {a}; B {b} (reference only, not assumed to be repeat means)\nUser-declared independent matched pairs: {n}; degrees of freedom {df}\nMean of entered paired differences {mean}\nSample standard deviation of paired differences {sd}\nType A standard uncertainty of their mean {standard}\nNIST TN 1297 §3 and Appendix A, A-5. This is observed scalar repeatability of the entered pairs and a conditional standard uncertainty estimate for their mean. Zero observed scatter does not establish zero instrument uncertainty. Independence and matched protocol are declarations, not verified. Does not infer the uncertainty of the original A/B records, calculate all uncertainty components, verify accuracy, supply coverage/confidence intervals or significance tests, calibrate an instrument, propagate XYZ/Lab covariance or evaluate ΔE uncertainty.",
            &[
                ("coordinate", &self.coordinate.label()),
                ("origin", &self.origin.label()),
                ("a", &original(self.recorded_a)),
                ("b", &original(self.recorded_b)),
                ("n", &n),
                ("df", &(n - 1)),
                ("mean", &displayed_rounded(self.mean_difference, 9, true)),
                ("sd", &displayed_rounded(self.sample_sd, 9, false)),
                ("standard", &displayed_rounded(self.standard_of_mean, 9, false)),
            ],
        )
    }

    /// Copy the whole reproducible reading set without duplicating the
    /// paginated editable rows in the visible study summary.
    pub fn receipt(&self) -> String {
        use std::fmt::Write as _;
        let mut rows = String::new();
        for (i, pair) in self.pairs.iter().enumerate() {
            let _ = writeln!(rows, "{}\t{}\t{}", i + 1, original(pair[0]), original(pair[1]));
        }
        trf("{0}\n\nPair\tA reading\tB reading\n{1}", &[("0", &self.summary()), ("1", &rows.trim_end())])
    }
}

// Error-free two-sum of b and -a for finite bounded readings. Keep the
// residual, because large nearly equal B-A differences can round to the
// same binary64 even when the observations contain resolvable scatter.
fn difference(a: f64, b: f64) -> [f64; 2] {
    let hi = b - a;
    let v = hi - b;
    let lo = (b - (hi - v)) + (-a - v);
    [hi, lo]
}

// Fixed-size partial expansion, ordered from small to large magnitude.
// No cancellation to zero merely because larger contributions arrived
// first. All callers offer at most 2*MAX_PAIRS finite bounded terms.
fn compensated_sum(values: impl IntoIterator<Item = f64>) -> Result<f64, Error> {
    let mut partials = [0.; MAX_PAIRS * 2];
    let mut len = 0;
    for mut x in values {
        let mut next = 0;
        for i in 0..len {
            let mut y: f64 = *partials.get(i).ok_or(Error::Unrepresentable)?;
            if x.abs() < y.abs() {
                std::mem::swap(&mut x, &mut y);
            }
            let hi = x + y;
            let lo = y - (hi - x);
            if lo != 0. {
                *partials.get_mut(next).ok_or(Error::Unrepresentable)? = lo;
                next += 1;
            }
            x = hi;
        }
        if x != 0. {
            *partials.get_mut(next).ok_or(Error::Unrepresentable)? = x;
            next += 1;
        }
        len = next;
    }
    Ok(partials.get(..len).ok_or(Error::Unrepresentable)?.iter().sum())
}

/// Estimate the sample SD and Type A standard uncertainty of the mean
/// of repeat differences. The explicit matched-independent declaration
/// is not evidence that the original instrument conditions were valid.
pub fn estimate(
    a: &Measurement,
    b: &Measurement,
    coordinate: Coordinate,
    assumed_independent_pairs: bool,
    pairs: &[[f64; 2]],
) -> Result<Report, Error> {
    compare(a, b).map_err(Error::Comparison)?;
    if !Coordinate::available(a, b).is_some_and(|all| all.contains(&coordinate)) {
        return Err(Error::Source);
    }
    if !assumed_independent_pairs {
        return Err(Error::ConfirmPairs);
    }
    if !(MIN_PAIRS..=MAX_PAIRS).contains(&pairs.len()) {
        return Err(Error::PairCount);
    }
    for (i, pair) in pairs.iter().enumerate() {
        for (side, (v, sample)) in pair.iter().zip([a, b]).enumerate() {
            if !coordinate.admits_reading(*v, sample) {
                return Err(Error::Reading(i, side));
            }
        }
    }
    let mut d = [[0.; 2]; MAX_PAIRS];
    let count = pairs.len();
    let d = d.get_mut(..count).ok_or(Error::Unrepresentable)?;
    for (slot, &[a, b]) in d.iter_mut().zip(pairs) {
        *slot = difference(a, b);
    }
    let sum = compensated_sum(d.iter().flat_map(|x| x.iter().copied()))?;
    let n = count as f64;
    let mean_difference = sum / n;
    // Pairwise variance identity:
    // sum_{i<j}(d_i-d_j)^2 = n * sum_i(d_i-mean)^2.
    // Keep a scaled sum of squares (no square-underflow/overflow, no
    // prematurely rounded large mean, fixed at most 496 pair comparisons).
    let mut scale = 0.;
    let mut ssq = 1.;
    for (i, &[hi, lo]) in d.iter().enumerate() {
        for &[other_hi, other_lo] in d.iter().skip(i + 1) {
            let v = compensated_sum([hi, lo, -other_hi, -other_lo])?.abs();
            if v != 0. {
                if scale < v {
                    ssq = 1. + ssq * (scale / v).powi(2);
                    scale = v;
                } else {
                    ssq += (v / scale).powi(2);
                }
            }
        }
    }
    let norm = f64::sqrt(ssq);
    let sample_sd = scale * (norm / (n * (n - 1.)).sqrt());
    let standard_of_mean = scale * (norm / (n * (n - 1.).sqrt()));
    if ![mean_difference, sample_sd, standard_of_mean].into_iter().all(f64::is_finite)
        || (sum != 0. && mean_difference == 0.)
        || (scale != 0. && (sample_sd == 0. || standard_of_mean == 0.))
    {
        return Err(Error::Unrepresentable);
    }
    Ok(Report {
        coordinate,
        origin: a.origin(),
        recorded_a: coordinate.value(a),
        recorded_b: coordinate.value(b),
        pairs: pairs.to_vec(),
        mean_difference,
        sample_sd,
        standard_of_mean,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::munsell::measurement::{Backing, Condition, Geometry, Illuminant, Method, Observer, Uv};

    fn sample(input: Input, condition: Condition, origin: Origin) -> Measurement {
        Measurement::new(
            "Paired numerical fixture",
            condition,
            Method::new(Geometry::FortyFive0, Backing::Opaque, Uv::Controlled, "same declared protocol").unwrap(),
            input,
            origin,
            true,
        )
        .unwrap()
    }
    fn lab_pair() -> (Measurement, Measurement) {
        (
            sample(Input::Lab([51., 18., -24.]), Condition::atlas_c2(), Origin::Declared),
            sample(Input::Lab([54., 20., -23.]), Condition::atlas_c2(), Origin::Declared),
        )
    }

    #[test]
    fn measurement_repeatability_paired_covariance_and_mean_uncertainty() {
        let (a, b) = lab_pair();
        let before = (a.clone(), b.clone());
        let matched = [[40., 41.], [44., 45.]];
        let swapped = [[40., 45.], [44., 41.]];
        let same = estimate(&a, &b, Coordinate::Lightness, true, &matched).unwrap();
        let changed = estimate(&a, &b, Coordinate::Lightness, true, &swapped).unwrap();
        assert_eq!((same.recorded_a, same.recorded_b), (51., 54.));
        assert_eq!(same.mean_difference, 1.);
        assert_eq!(same.sample_sd, 0.);
        assert_eq!(same.standard_of_mean, 0.);
        assert_eq!(changed.mean_difference, same.mean_difference);
        assert!((changed.sample_sd - 32_f64.sqrt()).abs() < 1e-12);
        assert!((changed.standard_of_mean - 4.).abs() < 1e-12);
        assert_eq!(changed.pairs.as_slice(), &swapped);
        assert!(changed.receipt().contains("Type A standard uncertainty of their mean 4.000000000"));
        assert!(changed.receipt().contains("1\t40\t45\n2\t44\t41"));
        // Reversing the roles changes the sign of the mean only.
        let reversed = estimate(&b, &a, Coordinate::Lightness, true, &[[45., 40.], [41., 44.]]).unwrap();
        assert_eq!(reversed.mean_difference, -changed.mean_difference);
        assert_eq!(reversed.sample_sd, changed.sample_sd);
        assert_eq!(reversed.standard_of_mean, changed.standard_of_mean);
        // Four differences 1,2,3,4 give sample variance 5/3.
        let four = estimate(&a, &b, Coordinate::A, true, &[[0., 1.], [0., 2.], [0., 3.], [0., 4.]]).unwrap();
        assert_eq!(four.mean_difference, 2.5);
        assert!((four.sample_sd - (5_f64 / 3.).sqrt()).abs() < 1e-12);
        assert!((four.standard_of_mean - (5_f64 / 12.).sqrt()).abs() < 1e-12);
        assert_eq!((a, b), before);
    }

    #[test]
    fn measurement_repeatability_preserves_subprecision_scatter_and_refuses_ambiguity() {
        let (a, b) = lab_pair();
        let pairs = [[1e-15, 100.], [2e-15, 100.]];
        assert_eq!(100. - 1e-15, 100. - 2e-15);
        let report = estimate(&a, &b, Coordinate::A, true, &pairs).unwrap();
        assert!((report.sample_sd - 1e-15 / 2_f64.sqrt()).abs() < 1e-30);
        assert!((report.standard_of_mean - 5e-16).abs() < 1e-30);
        assert!(report.receipt().contains("Type A standard uncertainty of their mean 5.000000000e-16"));
        let cancellation = [[0., 400.], [0., -400.], [0., 1e-300]];
        let report = estimate(&a, &b, Coordinate::A, true, &cancellation).unwrap();
        assert!((report.mean_difference - 1e-300 / 3.).abs() < 1e-314);
        let tiny = f64::from_bits(1);
        assert_eq!(estimate(&a, &b, Coordinate::A, true, &[[0., 0.], [0., tiny]]), Err(Error::Unrepresentable));
        assert_eq!(
            estimate(&a, &b, Coordinate::A, true, &[[0., 0.], [0., 8. * tiny]]).unwrap().standard_of_mean,
            4. * tiny
        );
        assert_eq!(estimate(&a, &b, Coordinate::A, false, &pairs), Err(Error::ConfirmPairs));
        assert_eq!(estimate(&a, &b, Coordinate::A, true, &[]), Err(Error::PairCount));
        assert_eq!(estimate(&a, &b, Coordinate::A, true, &[[1., 2.]; MAX_PAIRS + 1]), Err(Error::PairCount));
        assert_eq!(estimate(&a, &b, Coordinate::A, true, &[[1., 2.]; MAX_PAIRS]).unwrap().standard_of_mean, 0.);
        assert_eq!(estimate(&a, &b, Coordinate::Lightness, true, &[[0., 1.], [2., 101.]]), Err(Error::Reading(1, 1)));
        assert_eq!(estimate(&a, &b, Coordinate::A, true, &[[f64::NAN, 1.], [2., 3.]]), Err(Error::Reading(0, 0)));
        assert_eq!(estimate(&a, &b, Coordinate::Y, true, &pairs), Err(Error::Source));
        let xyz_a = sample(Input::Xyz([20., 30., 40.]), Condition::atlas_c2(), Origin::Declared);
        let xyz_b = sample(Input::Xyz([25., 35., 45.]), Condition::atlas_c2(), Origin::Declared);
        assert_eq!(Coordinate::available(&xyz_a, &xyz_b), Some([Coordinate::X, Coordinate::Y, Coordinate::Z]));
        assert_eq!(
            estimate(&xyz_a, &xyz_b, Coordinate::Y, true, &[[25., 30.], [30., 36.]]).unwrap().mean_difference,
            5.5
        );
        assert_eq!(estimate(&a, &xyz_b, Coordinate::A, true, &pairs), Err(Error::Source));
        let incompatible = sample(
            b.input(),
            Condition::declared(Illuminant::D50, Observer::Cie1931, 96.42, 82.52, "").unwrap(),
            Origin::Declared,
        );
        assert_eq!(
            estimate(&a, &incompatible, Coordinate::A, true, &pairs),
            Err(Error::Comparison(ComparisonError::IncompatibleCondition))
        );
    }
}
