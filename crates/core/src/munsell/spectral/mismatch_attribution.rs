//! Signed wavelength attribution of one admitted reflectance pair's
//! mismatch under two explicitly admitted SPD records, same observer.
//! No correction to force a metameric match, RGB inference, physical
//! adaptation, cross-white Lab subtraction or standard metamerism index.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttributionError {
    Pair(Error),
    Balance,
}
impl AttributionError {
    pub fn message(self) -> &'static str {
        match self {
            Self::Pair(e) => e.message(),
            Self::Balance => "Signed spectral attribution did not close within the sampled arithmetic bound.",
        }
    }
}
#[derive(Clone, Copy, Debug, Default)]
struct Account {
    signed: CompensatedSum,
    positive: CompensatedSum,
    negative: CompensatedSum,
}
impl Account {
    fn push(&mut self, x: f64) {
        self.signed.push(x);
        if x > 0. {
            self.positive.push(x);
        } else if x < 0. {
            self.negative.push(-x);
        }
    }
    fn finish(self) -> Balance {
        let positive = self.positive.total();
        let negative_magnitude = self.negative.total();
        let activity = positive + negative_magnitude;
        let cancellation =
            if activity > 0. { Some((2. * positive.min(negative_magnitude) / activity).min(1.)) } else { None };
        Balance { positive, negative_magnitude, net: self.signed.total(), activity, cancellation }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Balance {
    pub positive: f64,
    /// Magnitude of all negative contributions, not a positive signal.
    pub negative_magnitude: f64,
    /// Compensated sum of signed contributions.
    pub net: f64,
    pub activity: f64,
    /// 2 min(P,N)/(P+N), undefined for no activity. This is algebraic
    /// cancellation in one linear component, never perceptual similarity.
    pub cancellation: Option<f64>,
}
impl Balance {
    fn partition_error(self) -> f64 {
        (self.net - (self.positive - self.negative_magnitude)).abs()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandAttribution {
    pub nm: u16,
    pub reflectance_delta: f64,
    pub reference_weight: Triple,
    pub alternate_weight: Triple,
    /// Signed B−A contribution under each independently normalized SPD.
    pub reference: Triple,
    pub alternate: Triple,
    /// ΔR × (alternate weight − reference weight), computed directly.
    pub reweight: Triple,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Attribution {
    pub reference: PairResult,
    pub alternate: PairResult,
    pub bands: Vec<BandAttribution>,
    pub reference_balance: [Balance; 3],
    pub alternate_balance: [Balance; 3],
    pub reweight_balance: [Balance; 3],
    /// Alternate within-condition B−A minus reference B−A, in the same
    /// observer basis but independently normalized to each diffuser white.
    /// Direct compensated reweighting, not subtraction of rounded deltas.
    pub delta_change: Triple,
    /// Difference of relative-SPD shapes after scaling each peak to one.
    pub spd_shape_max: f64,
    /// Sum of absolute normalized weight changes per component.
    pub weight_change_l1: Triple,
    pub max_closure_error: f64,
    /// Per-component roundoff envelope for the two-condition accounting.
    pub closure_bound: Triple,
}

/// Existing pair comparison supplies the two actual whites and residuals,
/// including CIE identity gates and same-origin/method admission. Its exact
/// underlying sampled weight producer supplies the attribution. Both
/// illuminants are explicit records; there is no inferred lamp or spectrum.
pub fn analyze(
    a: &Reflectance,
    b: &Reflectance,
    reference: &Illuminant,
    alternate: &Illuminant,
    observer: &Observer,
) -> Result<Attribution, AttributionError> {
    let p = compare_pair(a, b, reference, observer).map_err(AttributionError::Pair)?;
    let q = compare_pair(a, b, alternate, observer).map_err(AttributionError::Pair)?;
    let wr = weighting(reference, observer).map_err(AttributionError::Pair)?;
    let wa = weighting(alternate, observer).map_err(AttributionError::Pair)?;
    let mut bands = Vec::with_capacity(N);
    let mut ref_acc = [Account::default(); 3];
    let mut alt_acc = [Account::default(); 3];
    let mut shift_acc = [Account::default(); 3];
    let mut weights_l1 = [CompensatedSum::default(); 3];
    for ((((nm, &a), &b), r), s) in wavelengths().into_iter().zip(a.values()).zip(b.values()).zip(&wr.raw).zip(&wa.raw)
    {
        let d = b - a;
        let reference_weight = wr.normalized_row(r);
        let alternate_weight = wa.normalized_row(s);
        let [r0, r1, r2] = reference_weight;
        let [a0, a1, a2] = alternate_weight;
        let dw = [a0 - r0, a1 - r1, a2 - r2];
        let reference = reference_weight.map(|x| d * x);
        let alternate = alternate_weight.map(|x| d * x);
        let reweight = dw.map(|x| d * x);
        for (((r, a), c), ((&v, &w), &z)) in ref_acc
            .iter_mut()
            .zip(&mut alt_acc)
            .zip(&mut shift_acc)
            .zip(reference.iter().zip(&alternate).zip(&reweight))
        {
            r.push(v);
            a.push(w);
            c.push(z);
        }
        for (sum, x) in weights_l1.iter_mut().zip(dw) {
            sum.push(x.abs());
        }
        bands.push(BandAttribution {
            nm,
            reflectance_delta: d,
            reference_weight,
            alternate_weight,
            reference,
            alternate,
            reweight,
        });
    }
    let spd_shape_max = reference
        .values()
        .iter()
        .zip(alternate.values())
        .map(|(&r, &a)| (a / wa.lmax - r / wr.lmax).abs())
        .fold(0.0_f64, f64::max);
    let weight_change_l1 = weights_l1.map(CompensatedSum::total);
    let reference_balance = ref_acc.map(Account::finish);
    let alternate_balance = alt_acc.map(Account::finish);
    let reweight_balance = shift_acc.map(Account::finish);
    // Directly integrate the linear reweighting. Subtracting two
    // independently rounded, even compensated residuals would again
    // erase a small real change in their sampled weights.
    let delta_change = reweight_balance.map(|b| b.net);
    let mut max_closure_error = 0.0_f64;
    let mut closure_bound = [0.; 3];

    // Nonnegative normalized weights sum to the sampled diffuser white.
    // With at most 81 terms, the tolerance is deliberately wider than
    // the ordinary f64 summation bound (including the independent check
    // against rounded pair subtraction and normalization roundoff).
    // It scales with arithmetic domain, NOT
    // perception, instrument error or a metameric classification threshold.
    for (((((r, a), c), ((&rd, &ad), &shift)), (&rw, &aw)), bound) in reference_balance
        .iter()
        .zip(&alternate_balance)
        .zip(&reweight_balance)
        .zip(p.delta.iter().zip(&q.delta).zip(&delta_change))
        .zip(p.white.iter().zip(&q.white))
        .zip(&mut closure_bound)
    {
        let rt = 512. * f64::EPSILON * rw.max(1.);
        let at = 512. * f64::EPSILON * aw.max(1.);
        *bound = rt + at;
        let re = (r.net - rd).abs().max(r.partition_error());
        let ae = (a.net - ad).abs().max(a.partition_error());
        let ce = (shift - (ad - rd)).abs().max((c.net - (a.net - r.net)).abs()).max(c.partition_error());
        if ![re, ae, ce].into_iter().all(f64::is_finite) || re > rt || ae > at || ce > *bound {
            return Err(AttributionError::Balance);
        }
        max_closure_error = max_closure_error.max(re).max(ae).max(ce);
    }
    Ok(Attribution {
        reference: p,
        alternate: q,
        bands,
        reference_balance,
        alternate_balance,
        reweight_balance,
        delta_change,
        spd_shape_max,
        weight_change_l1,
        max_closure_error,
        closure_bound,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::munsell::measurement::{Backing, Geometry, Uv};
    fn method() -> Method {
        Method::new(Geometry::FortyFive0, Backing::Opaque, Uv::Controlled, "Original synthetic attribution fixture")
            .unwrap()
    }
    fn scalar(h: &str, v: [f64; N]) -> Vec<u8> {
        let mut s = format!("{h}\n");
        for (nm, x) in wavelengths().into_iter().zip(v) {
            s.push_str(&format!("{nm},{x}\n"));
        }
        s.into_bytes()
    }
    fn rho(v: [f64; N]) -> Reflectance {
        Reflectance::from_csv(
            "Synthetic surface",
            &scalar("wavelength_nm,reflectance_fraction", v),
            method(),
            Origin::Synthetic,
            true,
        )
        .unwrap()
    }
    fn lamp(v: [f64; N]) -> Illuminant {
        Illuminant::from_csv("Explicit authored SPD", &scalar("wavelength_nm,relative_spd", v)).unwrap()
    }
    fn toy() -> Observer {
        let mut v = [[0.; 3]; N];
        v[0] = [1., 0., 0.];
        v[1] = [0., 1., 0.];
        v[2] = [0., 0., 1.];
        v[3] = [1.; 3];
        let mut s = String::from("wavelength_nm,x_bar,y_bar,z_bar\n");
        for (nm, [x, y, z]) in wavelengths().into_iter().zip(v) {
            s.push_str(&format!("{nm},{x},{y},{z}\n"));
        }
        Observer::from_csv(Official::Cie1931.label(), s.as_bytes()).unwrap()
    }
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-10, "{a} != {b}");
    }
    fn each(a: Triple, b: Triple) {
        for (x, y) in a.into_iter().zip(b) {
            near(x, y);
        }
    }
    #[test]
    fn spectral_mismatch_attribution_pair_and_reweight_keep_direct_small_signed_differences() {
        let o = Observer::from_csv("Original authored uniform functions", &{
            let mut s = String::from("wavelength_nm,x_bar,y_bar,z_bar\n");
            for nm in wavelengths() {
                s.push_str(&format!("{nm},1,1,1\n"));
            }
            s.into_bytes()
        })
        .unwrap();
        let a = rho([0.5; N]);
        let b = rho(std::array::from_fn(|i| if i >= 41 { 0.5 + 2_f64.powi(-50) } else { 0.5 }));
        let ref_l = lamp([1.; N]);
        let alt_l = lamp([7.; N]);
        let p = analyze(&a, &b, &ref_l, &alt_l, &o).unwrap();
        assert_eq!(p.reference.a, p.reference.b);
        assert!(p.reference.delta[0] > 0.);
        assert_eq!(p.reference.delta, p.reference_balance.map(|b| b.net));
        assert_eq!(p.alternate.delta, p.alternate_balance.map(|b| b.net));
        assert_eq!(p.reference.delta, p.alternate.delta);
        assert_eq!(p.delta_change.map(f64::to_bits), [0; 3]);
        assert_eq!(p.max_closure_error, 0.);
        let epsilon = 2_f64.powi(-60);
        let a = rho([0.; N]);
        let mut b = [0.; N];
        b[..3].copy_from_slice(&[0.25, 0.125, 0.25]);
        let b = rho(b);
        let mut reference = [0.; N];
        reference[..3].copy_from_slice(&[1., epsilon, 2. * epsilon]);
        let mut alternate = reference;
        alternate.swap(1, 2);
        let r = lamp(reference);
        let t = lamp(alternate);
        let p = analyze(&a, &b, &r, &t, &o).unwrap();
        assert_eq!(p.reference.delta, [25.; 3]);
        assert_eq!(p.alternate.delta, p.reference.delta);
        assert_eq!(p.delta_change, [-12.5 * epsilon; 3]);
        assert_eq!(p.delta_change, p.reweight_balance.map(|b| b.net));
        assert_eq!(p.reference.delta, p.reference_balance.map(|b| b.net));
        assert_eq!(p.alternate.delta, p.alternate_balance.map(|b| b.net));
        assert!(p.max_closure_error <= p.closure_bound.into_iter().fold(0., f64::max));
        let swapped = analyze(&a, &b, &t, &r, &o).unwrap();
        assert_eq!(swapped.delta_change, p.delta_change.map(|x| -x));
        let reverse = analyze(&b, &a, &r, &t, &o).unwrap();
        assert_eq!(reverse.delta_change, p.delta_change.map(|x| -x));
        let equal = analyze(&a, &a, &r, &t, &o).unwrap();
        assert_eq!(equal.delta_change.map(f64::to_bits), [0; 3]);
        eprintln!("SPECTRAL DIRECT PAIR AND REWEIGHT COMPENSATION EXECUTED same rounded residual and exact tiny shift");
    }
    #[test]
    fn spectral_mismatch_attribution_reference_cancellation_and_signed_reweight() {
        let a = rho([0.5; N]);
        let mut b = [0.5; N];
        b[..4].copy_from_slice(&[0.75, 0.75, 0.75, 0.25]);
        let b = rho(b);
        let ref_l = lamp([1.; N]);
        let mut alt_l = [1.; N];
        alt_l[3] = 2.;
        let alt_l = lamp(alt_l);
        let observer = toy();
        let before = (a.clone(), b.clone(), ref_l.clone(), alt_l.clone(), observer.clone());
        let p = analyze(&a, &b, &ref_l, &alt_l, &observer).unwrap();
        assert_eq!((a.clone(), b.clone(), ref_l.clone(), alt_l.clone(), observer.clone()), before);
        assert_eq!(p.reference, compare_pair(&a, &b, &ref_l, &observer).unwrap());
        assert_eq!(p.alternate, compare_pair(&a, &b, &alt_l, &observer).unwrap());
        assert_eq!(p.reference.delta, [0.; 3]);
        each(p.alternate.delta, [-25. / 3.; 3]);
        each(p.delta_change, [-25. / 3.; 3]);
        assert_eq!(p.bands.len(), N);
        each(p.bands[0].reference, [12.5, 0., 0.]);
        each(p.bands[3].reference, [-12.5; 3]);
        each(p.bands[0].reweight, [-25. / 6., 0., 0.]);
        each(p.bands[3].reweight, [-25. / 6.; 3]);
        for ((r, a), s) in p.reference_balance.into_iter().zip(p.alternate_balance).zip(p.reweight_balance) {
            near(r.positive, 12.5);
            near(r.negative_magnitude, 12.5);
            assert_eq!(r.cancellation, Some(1.));
            near(a.positive, 25. / 3.);
            near(a.negative_magnitude, 50. / 3.);
            near(a.cancellation.unwrap(), 2. / 3.);
            near(s.net, -25. / 3.);
            near(s.positive, 0.);
            assert_eq!(s.cancellation, Some(0.));
        }
        near(p.spd_shape_max, 0.5);
        assert!(p.reference.cie.is_none() && p.alternate.cie.is_none());
        let reverse = analyze(&b, &a, &ref_l, &alt_l, &observer).unwrap();
        each(reverse.delta_change, [25. / 3.; 3]);
        for (u, v) in p.bands.iter().zip(&reverse.bands) {
            each(u.reweight, v.reweight.map(|x| -x));
        }
        let swap = analyze(&a, &b, &alt_l, &ref_l, &observer).unwrap();
        each(swap.delta_change, [25. / 3.; 3]);
        assert_eq!(swap.reference, p.alternate);
    }
    #[test]
    fn spectral_mismatch_attribution_same_shape_zero_activity_and_unseen_spd_control() {
        let a = rho([0.2; N]);
        let b = rho([0.8; N]);
        let light = lamp([1.; N]);
        let scaled = lamp([7.; N]);
        let o = toy();
        assert_ne!(light.receipt().sha256(), scaled.receipt().sha256());
        let p = analyze(&a, &b, &light, &scaled, &o).unwrap();
        each(p.reference.delta, [60.; 3]);
        each(p.alternate.delta, [60.; 3]);
        assert_eq!(p.delta_change, [0.; 3]);
        assert_eq!(p.spd_shape_max, 0.);
        assert_eq!(p.weight_change_l1, [0.; 3]);
        assert!(p.reweight_balance.iter().all(|v| v.activity == 0. && v.cancellation.is_none()));
        let equal = analyze(&a, &a, &light, &scaled, &o).unwrap();
        assert!(
            equal.reference_balance.iter().chain(&equal.alternate_balance).chain(&equal.reweight_balance).all(|v| v
                .net
                == 0.
                && v.activity == 0.
                && v.cancellation.is_none())
        );
        let mut unseen = [1.; N];
        unseen[80] = 2.;
        let unseen = lamp(unseen);
        let p = analyze(&a, &b, &light, &unseen, &o).unwrap();
        assert_eq!(p.spd_shape_max, 0.5);
        assert_eq!(p.weight_change_l1, [0.; 3]);
        assert_eq!(p.delta_change, [0.; 3], "shape difference in an unweighted band is not a mismatch");
    }
    #[test]
    fn spectral_mismatch_attribution_keeps_initial_residual_and_refuses_bad_pair() {
        let a = rho([0.5; N]);
        let mut b = [0.5; N];
        b[0] = 0.8;
        b[3] = 0.4;
        let b = rho(b);
        let o = toy();
        let l = lamp([1.; N]);
        let mut spd = [1.; N];
        spd[3] = 2.;
        let alt = lamp(spd);
        let p = analyze(&a, &b, &l, &alt, &o).unwrap();
        each(p.reference.delta, [10., -5., -5.]);
        each(p.alternate.delta, [10. / 3., -20. / 3., -20. / 3.]);
        each(p.delta_change, [-20. / 3., -5. / 3., -5. / 3.]);
        assert!(p.max_closure_error <= p.closure_bound.into_iter().fold(0., f64::max));
        let wrong = Reflectance::from_csv(
            "Other origin",
            &scalar("wavelength_nm,reflectance_fraction", [0.5; N]),
            method(),
            Origin::Declared,
            true,
        )
        .unwrap();
        assert_eq!(analyze(&a, &wrong, &l, &alt, &o), Err(AttributionError::Pair(Error::Origin)));
        let mut empty = [0.; N];
        empty[80] = 1.;
        let empty = lamp(empty);
        assert_eq!(analyze(&a, &b, &l, &empty, &o), Err(AttributionError::Pair(Error::Normalization)));
    }
    #[test]
    #[ignore = "Requires exact original local CIE D65 and 1931 inputs"]
    fn spectral_mismatch_attribution_verified_cie_d65_authored_nullspace_control() {
        let local = |var: &str| {
            let p = std::env::var_os(var).unwrap_or_else(|| panic!("Set {var} to exact original CIE CSV"));
            read_file(std::path::Path::new(&p)).unwrap()
        };
        let l = Illuminant::from_csv("Original D65", &local("MENRVA_TEST_D65_CSV")).unwrap();
        let o = Observer::from_csv("Original CIE 1931", &local("MENRVA_TEST_CIE1931_CSV")).unwrap();
        assert_eq!(l.receipt().official(), Some(Official::D65));
        assert_eq!(o.verified_cie(), Some(Official::Cie1931));
        let a = rho([0.5; N]);
        let mut b = [0.5; N];
        // Authored four-bin numerical nullspace witness, solved independently
        // in 80-digit arithmetic on the actual sampled CIE D65 weights.
        b[16] = 0.4979630783729242;
        b[30] = 0.5939390425121143;
        b[40] = 0.3293209158650963;
        b[50] = 0.75;
        let b = rho(b);
        let mut alt = [1.; N];
        alt[50] = 3.;
        let alt = lamp(alt);
        let p = analyze(&a, &b, &l, &alt, &o).unwrap();
        each(p.reference.white, [95.04296694021505, 100., 108.88005470297516]);
        each(p.alternate.white, [103.44726779065297, 100., 97.5814818804189]);
        each(p.reference.delta, [0.; 3]);
        each(p.alternate.delta, [1.5540671013069616, 0.5986506270652541, 0.0014442950145632633]);
        each(p.delta_change, [1.5540671013069614, 0.5986506270652541, 0.0014442950145630328]);
        each(p.bands[50].reweight, [1.5669622511233512, 0.6463963209023786, 0.00012196154558926689]);
        near(p.reference_balance[0].positive, 0.7121221145276765);
        near(p.reference_balance[0].negative_magnitude, 0.7121221145276764);
        near(p.reference.cie.unwrap().de00, 0.);
        assert!((p.alternate.cie.unwrap().de00 - 3.3340899560210686).abs() < 1e-8);
    }
}
