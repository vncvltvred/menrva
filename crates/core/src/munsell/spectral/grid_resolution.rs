//! Explicit holdout experiment on one already admitted reflectance table.
//! Coarser retained wavelengths are a subset of that actual 5 nm table.
//! No source replacement, interpolation of standard functions, or recovery
//! of unknown reflectance between the original measured points.
use super::*;

pub const MAX_SPACING_NM: u16 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridError {
    Spacing,
    Phase,
    Reconstruction,
    Response(Error),
}
impl GridError {
    pub fn message(self) -> &'static str {
        match self {
            Self::Spacing => "Use a nominal interval from 5 to 100 nm, in exact 5 nm increments.",
            Self::Phase => "Use a 5 nm phase offset from 0 to less than the nominal interval.",
            Self::Reconstruction => "The bounded retained-node reconstruction could not be completed.",
            Self::Response(e) => e.message(),
        }
    }
}

/// Interior nodes at index mod stride == offset; both exact endpoints are
/// forced retained. Shifted grids and non-divisor intervals may have shorter
/// edge intervals. No wavelength outside 380–780 nm is constructed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SamplingGrid {
    stride: u16,
    offset: u16,
}
impl SamplingGrid {
    pub fn new(spacing_nm: u16, phase_nm: u16) -> Result<Self, GridError> {
        if !(STEP_NM..=MAX_SPACING_NM).contains(&spacing_nm) || !spacing_nm.is_multiple_of(STEP_NM) {
            return Err(GridError::Spacing);
        }
        if phase_nm >= spacing_nm || !phase_nm.is_multiple_of(STEP_NM) {
            return Err(GridError::Phase);
        }
        Ok(Self { stride: spacing_nm / STEP_NM, offset: phase_nm / STEP_NM })
    }
    pub fn spacing_nm(self) -> u16 {
        self.stride * STEP_NM
    }
    pub fn phase_nm(self) -> u16 {
        self.offset * STEP_NM
    }
    pub fn retained(self, i: usize) -> bool {
        i < N && (i == 0 || i == N - 1 || i % usize::from(self.stride) == usize::from(self.offset))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reconstruction {
    pub retained: [bool; N],
    pub values: [f64; N],
}
impl Reconstruction {
    pub fn retained_count(&self) -> usize {
        self.retained.iter().filter(|&&v| v).count()
    }
}
fn reconstruct(sample: &Reflectance, grid: SamplingGrid) -> Result<Reconstruction, GridError> {
    let retained = std::array::from_fn(|i| grid.retained(i));
    // All known wavelengths, including endpoints, preserve their exact
    // admitted numbers, not a rounded interpolation of themselves.
    let mut values = *sample.values();
    let mut left = 0;
    for (right, &keep) in retained.iter().enumerate().skip(1) {
        if !keep {
            continue;
        }
        let a = *sample.values().get(left).ok_or(GridError::Reconstruction)?;
        let b = *sample.values().get(right).ok_or(GridError::Reconstruction)?;
        let span = (right - left) as f64;
        for (i, v) in values.iter_mut().enumerate().take(right).skip(left + 1) {
            // Convex linear estimate. Exact constant preservation and
            // bounded endpoint hull; no learned/assumed spectral shape.
            let w = (i - left) as f64 / span;
            *v = if a == b { a } else { (a + (b - a) * w).clamp(a.min(b), a.max(b)) };
        }
        left = right;
    }
    if left != N - 1 {
        return Err(GridError::Reconstruction);
    }
    Ok(Reconstruction { retained, values })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhaseResult {
    pub grid: SamplingGrid,
    pub retained_count: usize,
    /// A is full source; B is the estimated curve on the existing 5 nm
    /// grid. Generic functions remain non-CIE relative responses.
    pub comparison: PairResult,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Study {
    pub grid: SamplingGrid,
    pub reconstruction: Reconstruction,
    pub comparison: PairResult,
    /// Every possible 5 nm interior offset for the chosen nominal
    /// spacing, in ascending order. At most twenty. These are finite
    /// holdout experiments on this record, not an uncertainty envelope
    /// over unmeasured spectra or instrument sampling offsets.
    pub phases: Vec<PhaseResult>,
}
impl Study {
    fn worst(&self, score: impl Fn(&PhaseResult) -> Option<f64>) -> Option<PhaseResult> {
        let mut best: Option<(f64, PhaseResult)> = None;
        for &p in &self.phases {
            let Some(value) = score(&p) else {
                continue;
            };
            if best.as_ref().is_none_or(|(current, _)| value > *current) {
                best = Some((value, p));
            }
        }
        best.map(|(_, p)| p)
    }
    /// Equal scores keep the first (smallest) phase.
    pub fn worst_response(&self) -> Option<PhaseResult> {
        self.worst(|p| Some(p.comparison.response_l2))
    }
    pub fn worst_rms(&self) -> Option<PhaseResult> {
        self.worst(|p| Some(p.comparison.rms_reflectance_delta))
    }
    pub fn worst_cie(&self) -> Option<PhaseResult> {
        self.worst(|p| p.comparison.cie.map(|c| c.de00))
    }
}

/// Both original and holdout reconstruction use the exact same admitted
/// reference SPD/observer on the existing 81-band integration grid. Only
/// reflectance values change numerically; no synthetic receipt is ever
/// passed as a measured source, and no 1 nm spectrum is inferred.
pub fn study(
    sample: &Reflectance,
    light: &Illuminant,
    observer: &Observer,
    grid: SamplingGrid,
) -> Result<Study, GridError> {
    if !sample.method().complete() {
        return Err(GridError::Response(Error::IncompleteMethod));
    }
    let reconstruction = reconstruct(sample, grid)?;
    let comparison =
        compare_values(sample.values(), &reconstruction.values, light, observer).map_err(GridError::Response)?;
    let mut phases = Vec::with_capacity(usize::from(grid.stride));
    for offset in 0..grid.stride {
        let g = SamplingGrid { stride: grid.stride, offset };
        let (retained_count, comparison) = if g == grid {
            (reconstruction.retained_count(), comparison)
        } else {
            let r = reconstruct(sample, g)?;
            let p = compare_values(sample.values(), &r.values, light, observer).map_err(GridError::Response)?;
            (r.retained_count(), p)
        };
        phases.push(PhaseResult { grid: g, retained_count, comparison });
    }
    Ok(Study { grid, reconstruction, comparison, phases })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::munsell::measurement::{Backing, Geometry, Uv};
    fn method() -> Method {
        Method::new(Geometry::FortyFive0, Backing::Opaque, Uv::Controlled, "Original synthetic resolution fixture")
            .unwrap()
    }
    fn csv(h: &str, values: [f64; N]) -> Vec<u8> {
        let mut s = format!("{h}\n");
        for (nm, v) in wavelengths().into_iter().zip(values) {
            s.push_str(&format!("{nm},{v}\n"));
        }
        s.into_bytes()
    }
    fn rho(values: [f64; N]) -> Reflectance {
        Reflectance::from_csv(
            "Original synthetic holdout fixture",
            &csv("wavelength_nm,reflectance_fraction", values),
            method(),
            Origin::Synthetic,
            true,
        )
        .unwrap()
    }
    fn lamp() -> Illuminant {
        Illuminant::from_csv("Synthetic uniform weighting", &csv("wavelength_nm,relative_spd", [1.; N])).unwrap()
    }
    fn toy() -> Observer {
        let mut s = String::from("wavelength_nm,x_bar,y_bar,z_bar\n");
        for (i, nm) in wavelengths().into_iter().enumerate() {
            let v = usize::from(i == 21);
            s.push_str(&format!("{nm},{v},{v},{v}\n"));
        }
        Observer::from_csv(Official::Cie1931.label(), s.as_bytes()).unwrap()
    }
    #[test]
    fn spectral_grid_exact_endpoints_retained_rows_convexity_constant_and_linear() {
        let l = lamp();
        let o = toy();
        let constant = rho([0.25; N]);
        let ramp = rho(std::array::from_fn(|i| i as f64 / (N - 1) as f64));
        let arbitrary = rho(std::array::from_fn(|i| ((i * 37) % 81) as f64 / 80.));
        for spacing in (5..=100).step_by(5) {
            for phase in (0..spacing).step_by(5) {
                let g = SamplingGrid::new(spacing, phase).unwrap();
                let s = study(&constant, &l, &o, g).unwrap();
                assert_eq!(s.reconstruction.values, *constant.values());
                assert_eq!(s.comparison.response_l2, 0.);
                assert_eq!(s.phases.len(), usize::from(spacing / 5));
                let r = reconstruct(&ramp, g).unwrap();
                let v = reconstruct(&arbitrary, g).unwrap();
                assert!(r.values.iter().zip(ramp.values()).all(|(a, b)| (a - b).abs() < 3e-16));
                let mut left = 0;
                for (i, (&ret, &x)) in v.retained.iter().zip(&v.values).enumerate() {
                    assert_eq!(ret, g.retained(i));
                    if ret {
                        assert_eq!(x.to_bits(), arbitrary.values()[i].to_bits());
                        for q in &v.values[left..=i] {
                            let a = arbitrary.values()[left];
                            let b = arbitrary.values()[i];
                            assert!((a.min(b)..=a.max(b)).contains(q));
                        }
                        left = i;
                    }
                }
                assert_eq!(left, N - 1);
            }
        }
        let identity = study(&arbitrary, &l, &o, SamplingGrid::new(5, 0).unwrap()).unwrap();
        assert_eq!(identity.reconstruction.retained_count(), N);
        assert_eq!(identity.reconstruction.values, *arbitrary.values());
        assert_eq!(identity.comparison.response_l2, 0.);
        assert!(identity.comparison.cie.is_none(), "generic claimed standard name is still not CIE");
    }

    #[test]
    fn spectral_grid_phase_aliasing_and_independent_exact_sampled_response() {
        let mut values = [0.25; N];
        values[21] = 1.;
        let input = rho(values);
        let original = input.clone();
        let l = lamp();
        let o = toy();
        let s = study(&input, &l, &o, SamplingGrid::new(20, 0).unwrap()).unwrap();
        assert_eq!(input, original);
        assert_eq!(s.reconstruction.retained_count(), 21);
        assert_eq!(s.reconstruction.values, [0.25; N]);
        assert_eq!(s.comparison.white, [100.; 3]);
        assert_eq!(s.comparison.a, [100.; 3]);
        assert_eq!(s.comparison.b, [25.; 3]);
        assert_eq!(s.comparison.delta, [-75.; 3]);
        assert_eq!(s.comparison.max_reflectance_delta, 0.75);
        assert!((s.comparison.rms_reflectance_delta - (0.75 / 9.)).abs() < 1e-15);
        assert_eq!(s.worst_response().unwrap().grid.phase_nm(), 0);
        assert!(s.worst_cie().is_none());
        let shifted = study(&input, &l, &o, SamplingGrid::new(20, 5).unwrap()).unwrap();
        assert_eq!(shifted.reconstruction.retained_count(), 22);
        assert_eq!(shifted.reconstruction.values[21], 1.);
        assert_eq!(shifted.reconstruction.values[20], 0.8125);
        assert_eq!(shifted.comparison.response_l2, 0.);
        assert!(
            shifted.comparison.rms_reflectance_delta > 0.,
            "exact match under this toy weighting does not imply spectral equality"
        );
        assert_eq!(s.phases, shifted.phases);
        let reconstructed = rho(shifted.reconstruction.values);
        assert_eq!(compare_pair(&input, &reconstructed, &l, &o).unwrap(), shifted.comparison);
    }

    #[test]
    fn spectral_grid_admission_keeps_incomplete_metadata_and_invalid_control_refusals() {
        for spacing in [0, 3, 101, 105, u16::MAX] {
            assert_eq!(SamplingGrid::new(spacing, 0), Err(GridError::Spacing));
        }
        for phase in [1, 7, 20, 25] {
            assert_eq!(SamplingGrid::new(20, phase), Err(GridError::Phase));
        }
        let bytes = csv("wavelength_nm,reflectance_fraction", [0.5; N]);
        let incomplete = Method::new(Geometry::Unknown, Backing::Opaque, Uv::Controlled, "Incomplete fixture").unwrap();
        let r = Reflectance::from_csv("Incomplete", &bytes, incomplete, Origin::Synthetic, true).unwrap();
        assert_eq!(
            study(&r, &lamp(), &toy(), SamplingGrid::new(20, 0).unwrap()),
            Err(GridError::Response(Error::IncompleteMethod))
        );
        let mut values = [0.; N];
        values[0] = 1.;
        let bad = Illuminant::from_csv("No overlap", &csv("wavelength_nm,relative_spd", values)).unwrap();
        assert_eq!(
            study(&rho([0.5; N]), &bad, &toy(), SamplingGrid::new(20, 0).unwrap()),
            Err(GridError::Response(Error::Normalization))
        );
    }

    #[test]
    #[ignore = "Requires exact local original CIE D65 and 1931 files; see spectral-pair documentation"]
    fn spectral_grid_verified_d65_cie1931_independent_holdout_xyz_lab_and_deltae() {
        let original = |var: &str| {
            let path = std::env::var_os(var).unwrap_or_else(|| panic!("Set {var} to the exact original CIE CSV"));
            read_file(std::path::Path::new(&path)).unwrap()
        };
        let light = Illuminant::from_csv("Original D65", &original("MENRVA_TEST_D65_CSV")).unwrap();
        let observer = Observer::from_csv("Original CIE 1931", &original("MENRVA_TEST_CIE1931_CSV")).unwrap();
        assert_eq!(light.receipt().official(), Some(Official::D65));
        assert_eq!(observer.verified_cie(), Some(Official::Cie1931));
        // Authored isolated retained/omitted-band control, not measured paint.
        let mut r = [0.25; N];
        r[37] = 1.;
        let source = rho(r);
        let before = source.clone();
        let p = study(&source, &light, &observer, SamplingGrid::new(20, 0).unwrap()).unwrap();
        let c = p.comparison.cie.unwrap();
        let close = |a: Triple, b: Triple| assert!(a.into_iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-8));
        close(p.comparison.white, [95.04296694021505, 100., 108.88005470297516]);
        close(p.comparison.a, [26.12404827396313, 28.409097551557643, 27.2295937031888]);
        close(p.comparison.b, [23.760741735053763, 25., 27.22001367574379]);
        close(c.a_lab, [60.25654687885246, -3.597103400169493, 5.46992082093256]);
        close(c.b_lab, [57.075420893902646, 0., 0.]);
        assert!((c.de00 - 7.143939903550651).abs() < 1e-8);
        assert!((c.de76 - 7.27865023138943).abs() < 1e-8);
        let shifted = study(&source, &light, &observer, SamplingGrid::new(20, 5).unwrap()).unwrap();
        let v = shifted.comparison.cie.unwrap();
        close(shifted.comparison.b, [33.202027915809076, 38.52642855455531, 27.268313853229873]);
        close(v.b_lab, [68.40682666843607, -11.680215551732912, 19.462428891940878]);
        assert!((v.de00 - 12.39727131341312).abs() < 1e-8);
        assert!((v.de76 - 18.098454210801542).abs() < 1e-8);
        assert_eq!(p.worst_cie().unwrap().grid.phase_nm(), 5);
        assert_eq!(source, before);
    }
}
