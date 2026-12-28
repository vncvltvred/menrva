//! Read-only measurement-resolution diagnostic for the existing homogeneous
//! diffuse two-flux inverse. Backings and common thickness are held exact.
//! No statistical coverage, calibrated uncertainty or pigment inference.
use super::*;

pub const CSV_HEADER: &str = "wavelength_nm,dark_ground,light_ground,film_over_dark,film_over_light";
pub const MIN_RESOLUTION: f64 = 1e-9;
pub const MAX_RESOLUTION: f64 = 0.1;
fn valid_step(step: f64) -> bool {
    step == 0. || step.is_finite() && (MIN_RESOLUTION..=MAX_RESOLUTION).contains(&step)
}

/// Exact byte identity and format of a successfully admitted local
/// numerical drawdown CSV. This is provenance, not device verification
/// or retention of the original file bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CsvSourceReceipt {
    byte_count: usize,
    sha256: String,
    header: &'static str,
    grid: [u16; 3],
    rows: usize,
}
impl CsvSourceReceipt {
    pub fn byte_count(&self) -> usize {
        self.byte_count
    }
    pub fn sha256(&self) -> &str {
        &self.sha256
    }
    pub fn header(&self) -> &'static str {
        self.header
    }
    pub fn grid(&self) -> [u16; 3] {
        self.grid
    }
    pub fn rows(&self) -> usize {
        self.rows
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Readings {
    pub dark: Spectrum,
    pub light: Spectrum,
    pub film_over_dark: Spectrum,
    pub film_over_light: Spectrum,
}
impl Readings {
    /// Parse exactly the original supported CSV, and only after complete
    /// admission identify the original bytes, not a reformatted table.
    pub fn from_csv_with_receipt(bytes: &[u8]) -> Result<(Self, CsvSourceReceipt), InputError> {
        use sha2::{Digest, Sha256};
        let readings = Self::from_csv(bytes)?;
        let receipt = CsvSourceReceipt {
            byte_count: bytes.len(),
            sha256: format!("{:x}", Sha256::digest(bytes)),
            header: CSV_HEADER,
            grid: [FIRST_NM, FIRST_NM + (N as u16 - 1) * STEP_NM, STEP_NM],
            rows: N,
        };
        Ok((readings, receipt))
    }

    pub fn from_csv(bytes: &[u8]) -> Result<Self, InputError> {
        if bytes.len() > MAX_CSV_BYTES {
            return Err(InputError::Oversize);
        }
        let s = std::str::from_utf8(bytes).map_err(|_| InputError::Numeric)?;
        let mut lines = s.lines();
        if lines.next() != Some(CSV_HEADER) {
            return Err(InputError::Header);
        }
        let mut result = Self { dark: [0.; N], light: [0.; N], film_over_dark: [0.; N], film_over_light: [0.; N] };
        for ((((nm, a), b), c), d) in wavelengths()
            .into_iter()
            .zip(&mut result.dark)
            .zip(&mut result.light)
            .zip(&mut result.film_over_dark)
            .zip(&mut result.film_over_light)
        {
            let line = lines.next().ok_or(InputError::Grid)?;
            if line.len() > 256 {
                return Err(InputError::Numeric);
            }
            let mut cells = line.split(',');
            if cells.next().and_then(|v| v.trim().parse::<u16>().ok()) != Some(nm) {
                return Err(InputError::Grid);
            }
            for value in [a, b, c, d] {
                *value = cells
                    .next()
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .filter(|v| bounded(*v, 1.))
                    .ok_or(InputError::Numeric)?;
            }
            if cells.next().is_some() {
                return Err(InputError::Grid);
            }
        }
        if lines.next().is_some() {
            return Err(InputError::Grid);
        }
        Ok(result)
    }

    /// Authored forward numerical examples only, never a measured reference.
    /// A nonzero resolution rounds the two film readings, not the exact
    /// independently chosen backing or thickness assumptions.
    pub fn virtual_uniform(k: f64, s: f64, d: f64, g0: f64, g1: f64, step: f64) -> Result<Self, InputError> {
        if !valid_step(step) {
            return Err(InputError::Resolution);
        }
        if !bounded(d, MAX_THICKNESS) || d == 0. {
            return Err(InputError::Thickness);
        }
        let c = Coefficients::new([k; N], [s; N]).map_err(|_| InputError::Numeric)?;
        let dark = [g0; N];
        let light = [g1; N];
        let round = |v: f64| if step == 0. { v } else { ((v / step).round() * step).clamp(0., 1.) };
        let film_over_dark = film(&c, d, &dark).map_err(|_| InputError::Numeric)?.reflectance.map(round);
        let film_over_light = film(&c, d, &light).map_err(|_| InputError::Numeric)?.reflectance.map(round);
        Ok(Self { dark, light, film_over_dark, film_over_light })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputError {
    Oversize,
    Header,
    Grid,
    Numeric,
    Thickness,
    Resolution,
}
impl fmt::Display for InputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Oversize => "Drawdown CSV exceeds 64 KiB",
            Self::Header => "Expected exact four-reading drawdown CSV header",
            Self::Grid => "Expected exact ascending 380–780 nm, 5 nm grid, four readings per row",
            Self::Numeric => {
                "Readings must be finite passive reflectance fractions; coefficients finite and nonnegative"
            }
            Self::Thickness => "Common positive finite thickness must be within the model domain",
            Self::Resolution => "Resolution step must be zero or finite in 0.000000001–0.1 reflectance fraction",
        })
    }
}
impl std::error::Error for InputError {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interval {
    pub lo: f64,
    pub hi: f64,
}
impl Interval {
    fn point(v: f64) -> Self {
        Self { lo: v, hi: v }
    }
    fn sub(self, b: Self) -> Self {
        Self { lo: (self.lo - b.hi).next_down(), hi: (self.hi - b.lo).next_up() }
    }
    fn mul(self, b: Self) -> Self {
        let p = [self.lo * b.lo, self.lo * b.hi, self.hi * b.lo, self.hi * b.hi];
        Self {
            lo: p.into_iter().fold(f64::INFINITY, f64::min).next_down(),
            hi: p.into_iter().fold(f64::NEG_INFINITY, f64::max).next_up(),
        }
    }
    // All divisor uses are known strictly positive.
    fn div(self, b: Self) -> Self {
        let p = [self.lo / b.lo, self.lo / b.hi, self.hi / b.lo, self.hi / b.hi];
        Self {
            lo: p.into_iter().fold(f64::INFINITY, f64::min).next_down(),
            hi: p.into_iter().fold(f64::NEG_INFINITY, f64::max).next_up(),
        }
    }
    fn clip(self, lo: f64, hi: f64) -> Option<Self> {
        let a = self.lo.max(lo);
        let b = self.hi.min(hi);
        (a.is_finite() && b.is_finite() && a <= b).then_some(Self { lo: a, hi: b })
    }
    fn square(self) -> Self {
        // Nonnegative callers only; avoid dependency expansion.
        Self { lo: (self.lo * self.lo).next_down().max(0.), hi: (self.hi * self.hi).next_up() }
    }
    fn sqrt(self) -> Self {
        Self { lo: self.lo.max(0.).sqrt().next_down().max(0.), hi: self.hi.max(0.).sqrt().next_up() }
    }
    fn finite(self) -> bool {
        self.lo.is_finite() && self.hi.is_finite() && self.lo <= self.hi
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bounds {
    /// No independent information even with exact reflected readings.
    SameBacking,
    ReversedBackings,
    /// No passive candidate can satisfy these necessary constraints.
    Inconsistent,
    /// The inverse denominator interval reaches the numerical guard.
    DenominatorUnresolved,
    /// Includes a weak/zero transmitted-signal limit; no reliable positive
    /// lower bound at the existing inverse's transmittance threshold.
    TransmissionUnresolved {
        r: Interval,
        t: Interval,
    },
    /// A rounded software arithmetic/range limit prevented finite output.
    NumericalLimit,
    /// Mathematically enclosing componentwise ranges, approximated in
    /// floating-point (not a certified interval-arithmetic implementation).
    /// They need not be tight or jointly attainable; existence not implied.
    Enclosure {
        r: Interval,
        t: Interval,
        k: Interval,
        s: Interval,
    },
}
impl Bounds {
    pub fn label(self) -> &'static str {
        match self {
            Self::SameBacking => "Identical backing: non-identifiable",
            Self::ReversedBackings => "Declared dark/light order reversed",
            Self::Inconsistent => "No passive candidate under these necessary constraints",
            Self::DenominatorUnresolved => "Inverse denominator numerically unresolved",
            Self::TransmissionUnresolved { .. } => "Transmission lower bound unresolved",
            Self::NumericalLimit => "Numerical range exceeded",
            Self::Enclosure { .. } => "Conditional componentwise enclosure",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandStudy {
    pub nm: u16,
    pub g0: f64,
    pub g1: f64,
    pub y0: f64,
    pub y1: f64,
    pub observed0: Interval,
    pub observed1: Interval,
    /// Existing strict point-fit policy kept independent of resolution.
    pub nominal: Result<(f64, f64), Error>,
    pub bounds: Bounds,
}
impl BandStudy {
    pub fn contrast(&self) -> f64 {
        self.g1 - self.g0
    }
    pub fn film_separation(&self) -> f64 {
        self.y1 - self.y0
    }
    pub fn weak_backing(&self) -> bool {
        self.contrast() < MIN_BACKING_CONTRAST
    }
    pub fn overlap(&self) -> bool {
        self.observed1.lo <= self.observed0.hi && self.observed0.lo <= self.observed1.hi
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Study {
    pub thickness: f64,
    pub step: f64,
    pub bands: Vec<BandStudy>,
}
pub fn analyze(input: &Readings, thickness: f64, step: f64) -> Result<Study, InputError> {
    if !bounded(thickness, MAX_THICKNESS) || thickness == 0. {
        return Err(InputError::Thickness);
    }
    if !valid_step(step) {
        return Err(InputError::Resolution);
    }
    if ![&input.dark, &input.light, &input.film_over_dark, &input.film_over_light].into_iter().all(passive) {
        return Err(InputError::Numeric);
    }
    let mut bands = Vec::with_capacity(N);
    for ((((nm, &g0), &g1), &y0), &y1) in wavelengths()
        .into_iter()
        .zip(&input.dark)
        .zip(&input.light)
        .zip(&input.film_over_dark)
        .zip(&input.film_over_light)
    {
        let interval = |y: f64| {
            if step == 0. {
                Interval::point(y)
            } else {
                let half = step * 0.5;
                Interval { lo: (y - half).next_down().max(0.), hi: (y + half).next_up().min(1.) }
            }
        };
        let observed0 = interval(y0);
        let observed1 = interval(y1);
        bands.push(BandStudy {
            nm,
            g0,
            g1,
            y0,
            y1,
            observed0,
            observed1,
            nominal: fit_band(nm, thickness, g0, g1, y0, y1),
            bounds: enclosure(g0, g1, observed0, observed1, thickness),
        });
    }
    Ok(Study { thickness, step, bands })
}

/// For true readings y0,y1, y_i = r + t² g_i/(1-r g_i).
/// r increases in y0 and decreases in y1 on the positive-denominator
/// rectangle: derivatives have signs g1 Δg (1-g0*y1) and
/// -g0 Δg (1-g1*y0), respectively. Thus opposing corners bound r.
/// t² = (y1-y0)(1-r*g0)(1-r*g1)/Δg. Independent ranges are a relaxation,
/// intersected only with necessary passive constraints, never a point fit.
fn enclosure(g0: f64, g1: f64, a: Interval, b: Interval, d: f64) -> Bounds {
    let one = Interval::point(1.);
    let two = Interval::point(2.);
    if g0 == g1 {
        return if a.hi < b.lo || b.hi < a.lo { Bounds::Inconsistent } else { Bounds::SameBacking };
    }
    if g1 < g0 {
        return Bounds::ReversedBackings;
    }
    let g0 = Interval::point(g0);
    let g1 = Interval::point(g1);
    let contrast = g1.sub(g0);
    let delta = b.sub(a);
    if delta.hi < 0. {
        return Bounds::Inconsistent;
    }
    if contrast.lo <= EPS {
        return Bounds::DenominatorUnresolved;
    }
    let denom = |diff: Interval| contrast.sub(g0.mul(g1).mul(diff));
    if denom(delta).lo <= EPS {
        return Bounds::DenominatorUnresolved;
    }
    let corner = |y0: f64, y1: f64| {
        let y0 = Interval::point(y0);
        let y1 = Interval::point(y1);
        let diff = y1.sub(y0);
        // Algebraically equivalent to the point fitter's numerator, with
        // less cancellation when the backings are close.
        contrast.mul(y0).sub(g0.mul(diff)).div(denom(diff))
    };
    let r = Interval { lo: corner(a.lo, b.hi).lo, hi: corner(a.hi, b.lo).hi };
    let Some(mut r) = r.clip(0., 1.) else {
        return Bounds::Inconsistent;
    };
    let Some(delta) = delta.clip(0., 1.) else {
        return Bounds::Inconsistent;
    };
    let t2 = delta.mul(one.sub(r.mul(g0))).mul(one.sub(r.mul(g1))).div(contrast);
    let Some(t2) = t2.clip(0., 1.) else {
        return Bounds::Inconsistent;
    };
    let Some(mut t) = t2.sqrt().clip(0., 1.) else {
        return Bounds::Inconsistent;
    };
    // Necessary passive triangle; keep valid exact boundary cases despite
    // last-bit operations. An enclosing rectangle is not a feasible set.
    let Some(tclip) = t.clip(0., (1. - r.lo).next_up().min(1.)) else {
        return Bounds::Inconsistent;
    };
    t = tclip;
    let Some(rclip) = r.clip(0., (1. - t.lo).next_up().min(1.)) else {
        return Bounds::Inconsistent;
    };
    r = rclip;
    if t.lo < MIN_FIT_TRANSMITTANCE {
        return Bounds::TransmissionUnresolved { r, t };
    }

    // x = q*d, cosh(x) = (1-r²+t²)/(2t).
    // u = sinh²(x/2) = ((1-t)²-r²)/(4t).
    // F=x/sinh(x)=asinh(sqrt(u))/sqrt(u*(1+u)), decreasing in u>=0.
    // K*d = (((1-r)²-t²)/(2t))*F; S*d = (r/t)*F.
    let nonnegative = |v: Interval| Interval { lo: v.lo.max(0.), hi: v.hi.max(0.) };
    let u = nonnegative(nonnegative(one.sub(t)).square().sub(r.square())).div(Interval::point(4.).mul(t));
    let factor = |x: f64| if x <= 0. { 1. } else { x.sqrt().asinh() / (x * (1. + x)).sqrt() };
    // Basic operations widened to adjacent floats; libm transcendental
    // accuracy is platform-dependent. Modest extra factor slack, not a
    // formal outward-rounded metrology or certified numerical guarantee.
    let pad = 16. * f64::EPSILON;
    let f = Interval { lo: (factor(u.hi) - pad).max(0.), hi: (factor(u.lo.max(0.)) + pad).min(1.) };
    let scale = Interval::point(d);
    let k = nonnegative(nonnegative(one.sub(r)).square().sub(t.square())).div(two.mul(t)).mul(f).div(scale);
    let s = r.div(t).mul(f).div(scale);
    let k = nonnegative(k);
    let s = nonnegative(s);
    if !u.finite() || !f.finite() || !k.finite() || !s.finite() {
        return Bounds::NumericalLimit;
    }
    Bounds::Enclosure { r, t, k, s }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn first(study: &Study) -> &BandStudy {
        study.bands.first().unwrap()
    }
    fn contains(i: Interval, value: f64) {
        assert!(i.lo <= value + 1e-11 && value <= i.hi + 1e-11, "{value} not enclosed by {i:?}");
    }
    fn model(k: f64, s: f64, d: f64, g0: f64, g1: f64, step: f64) -> Study {
        analyze(&Readings::virtual_uniform(k, s, d, g0, g1, step).unwrap(), d, step).unwrap()
    }
    #[test]
    fn exact_model_inverse_roundtrips_and_preserves_strict_source() {
        for (k, s, d, g0, g1) in [
            (0.8, 1.7, 0.37, 0.04, 0.91),
            (0., 2., 0.5, 0., 1.),
            (2., 0., 0.5, 0., 1.),
            (0., 0., 1., 0.04, 0.91),
            (0.1, 0.02, 0.5, 0.2, 0.8),
        ] {
            let input = Readings::virtual_uniform(k, s, d, g0, g1, 0.).unwrap();
            let before = input.clone();
            let study = analyze(&input, d, 0.).unwrap();
            assert_eq!(input, before);
            let c = Coefficients::new([k; N], [s; N]).unwrap();
            let slab = film(&c, d, &[0.; N]).unwrap().bands[0];
            let band = first(&study);
            let (pk, ps) = band.nominal.unwrap();
            assert!((pk - k).abs() < 1e-8 && (ps - s).abs() < 1e-8);
            let Bounds::Enclosure { r, t, k: ki, s: si } = band.bounds else {
                panic!("{:?}", band.bounds);
            };
            contains(r, slab.reflectance);
            contains(t, slab.transmittance);
            contains(ki, k);
            contains(si, s);
            assert!(ki.hi - ki.lo < 1e-6 && si.hi - si.lo < 1e-6);
            assert_eq!(study.bands.len(), N);
        }
    }
    #[test]
    fn finite_resolution_and_backing_contrast_distinguish_weak_and_opaque() {
        let strong = model(0.8, 1.7, 0.37, 0.04, 0.91, 0.001);
        let near = model(0.8, 1.7, 0.37, 0.48, 0.52, 0.001);
        let a = first(&strong);
        let b = first(&near);
        assert!(!a.weak_backing() && b.weak_backing());
        assert_eq!(b.nominal, Err(Error::DrawdownContrast(380)));
        let Bounds::Enclosure { k: ak, s: as_, .. } = a.bounds else {
            panic!("{:?}", a.bounds);
        };
        let Bounds::Enclosure { k: bk, s: bs, .. } = b.bounds else {
            panic!("{:?}", b.bounds);
        };
        for (range, expected) in [(ak, 0.8), (as_, 1.7), (bk, 0.8), (bs, 1.7)] {
            contains(range, expected);
        }
        assert!(bk.hi - bk.lo > 5. * (ak.hi - ak.lo));
        assert!(bs.hi - bs.lo > 5. * (as_.hi - as_.lo));
        let tiny = model(0.8, 1.7, 0.37, 0.4999, 0.5001, 0.001);
        let tiny = first(&tiny);
        assert!(tiny.overlap());
        assert!(matches!(tiny.bounds, Bounds::TransmissionUnresolved { .. } | Bounds::DenominatorUnresolved));
        let opaque = model(200., 100., 2., 0., 1., 0.001);
        assert!(matches!(first(&opaque).bounds, Bounds::TransmissionUnresolved { .. }));
        assert_eq!(first(&opaque).nominal, Err(Error::DrawdownIndeterminate(380)));
    }
    #[test]
    fn identical_reversed_nonphysical_and_bad_input_do_not_invent_coefficients() {
        let equal = model(0.8, 1.7, 0.37, 0.5, 0.5, 0.);
        assert_eq!(first(&equal).bounds, Bounds::SameBacking);
        let reversed = model(0.8, 1.7, 0.37, 0.9, 0.1, 0.001);
        assert_eq!(first(&reversed).bounds, Bounds::ReversedBackings);
        let mut bad = Readings { dark: [0.; N], light: [1.; N], film_over_dark: [0.6; N], film_over_light: [0.3; N] };
        assert_eq!(first(&analyze(&bad, 1., 0.01).unwrap()).bounds, Bounds::Inconsistent);
        bad.light = [0.; N];
        assert_eq!(first(&analyze(&bad, 1., 0.01).unwrap()).bounds, Bounds::Inconsistent);
        assert_eq!(analyze(&bad, 0., 0.), Err(InputError::Thickness));
        assert_eq!(analyze(&bad, 1., f64::NAN), Err(InputError::Resolution));
        assert_eq!(analyze(&bad, 1., 1e-300), Err(InputError::Resolution));
        bad.dark = [f64::NAN; N];
        assert_eq!(analyze(&bad, 1., 0.), Err(InputError::Numeric));
    }
    #[test]
    fn exact_drawdown_csv_source_receipt_distinguishes_equal_readings_and_refuses_bad_source() {
        let mut a = format!("{CSV_HEADER}\n");
        let mut b = format!("{CSV_HEADER}\r\n");
        for nm in wavelengths() {
            a.push_str(&format!("{nm},0,1,0.1,0.3\n"));
            b.push_str(&format!("{nm},0.0,1.0,.1,.3\r\n"));
        }
        let (first, original) = Readings::from_csv_with_receipt(a.as_bytes()).unwrap();
        let (second, replacement) = Readings::from_csv_with_receipt(b.as_bytes()).unwrap();
        assert_eq!(first, second);
        assert_eq!(first, Readings::from_csv(a.as_bytes()).unwrap());
        assert_ne!(original, replacement);
        // Independent exact fixture hashes include original line endings
        // and decimal spelling (not reserialized parsed values).
        assert_eq!(original.byte_count(), 1366);
        assert_eq!(original.sha256(), "f951ff8667d7889ba3e2f73f4ef3dbab3a0a29c5e816f6ed997d57f4a3962298");
        assert_eq!(replacement.byte_count(), 1610);
        assert_eq!(replacement.sha256(), "6013757a4b8feca87af2acfc36242afe28f2c7e68e05235f05ce6a635ce8ccf4");
        for receipt in [original, replacement] {
            assert_eq!(receipt.header(), CSV_HEADER);
            assert_eq!(receipt.grid(), [380, 780, 5]);
            assert_eq!(receipt.rows(), 81);
        }
        let study = analyze(&first, 0.37, 0.001).unwrap();
        assert_eq!(study, analyze(&second, 0.37, 0.001).unwrap());
        let (k, s) = study.bands[0].nominal.unwrap();
        // Independent r=.1, t=sqrt(.18), d=.37 two-flux inversion.
        assert!((k - 1.786305425150982).abs() < 1e-9);
        assert!((s - 0.5670810873495182).abs() < 1e-9);
        assert!(Readings::from_csv_with_receipt(b"invalid CSV").is_err());
        let truncated = a.lines().take(81).collect::<Vec<_>>().join("\n");
        assert_eq!(Readings::from_csv_with_receipt(truncated.as_bytes()), Err(InputError::Grid));
    }

    #[test]
    fn literal_drawdown_csv_exact_grid_bounds_and_local_band_facts() {
        let mut csv = format!("{CSV_HEADER}\n");
        for nm in wavelengths() {
            csv.push_str(&format!("{nm},0,1,0.1,0.3\n"));
        }
        let input = Readings::from_csv(csv.as_bytes()).unwrap();
        assert_eq!(input.dark, [0.; N]);
        assert_eq!(input.film_over_light, [0.3; N]);
        for wrong in [
            csv.replace("385,0,1,0.1,0.3", "380,0,1,0.1,0.3"),
            csv.replace("385,0,1,0.1,0.3", "385,0,1,NaN,0.3"),
            csv.replace("385,0,1,0.1,0.3", "385,0,1,0.1,1.1"),
            csv.replace("385,0,1,0.1,0.3", "385,0,1,0.1,0.3,0"),
            csv.replace(CSV_HEADER, "wavelength_nm,r,g,b"),
            csv.replace("385,0,1,0.1,0.3\n", ""),
        ] {
            assert!(Readings::from_csv(wrong.as_bytes()).is_err());
        }
        assert_eq!(Readings::from_csv(&vec![b'a'; MAX_CSV_BYTES + 1]), Err(InputError::Oversize));
        let mut different = input;
        different.light[22] = 0.;
        different.film_over_light[22] = 0.1;
        let report = analyze(&different, 1., 0.001).unwrap();
        assert!(matches!(report.bands[0].bounds, Bounds::Enclosure { .. }));
        assert_eq!(report.bands[22].nm, 490);
        assert_eq!(report.bands[22].bounds, Bounds::SameBacking);
        assert_eq!(report.bands[22].nominal, Err(Error::DrawdownContrast(490)));
    }
}
