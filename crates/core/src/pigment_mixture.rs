//! Spectral pigment-mixture reference model, not a pigment identifier.
//! The input grid matches the existing Munsell spectral tools (380–780 nm,
//! 5 nm). Separate absorption K and scattering S are supplied or fitted from
//! TWO contrasting measured drawdowns with known thickness/backings. A single
//! opaque reflectance gives K/S only; RGB gives neither. Homogeneous diffuse
//! two-flux, independent elastic bands, no Fresnel/gloss/fluorescence, no
//! multiple-scattering interactions between unlike pigment particles,
//! flocculation, changes in packing, wet/dry conversion or drying kinetics.
//! Coefficient volume additivity is an explicit model assumption.
//! See Kubelka JOSA 38 (1948) 448 doi:10.1364/JOSA.38.000448;
//! Latour et al. Appl Spectrosc 63 (2009) 604–610
//! doi:10.1366/000370209788559719; Heritage Science 6 (2018)
//! doi:10.1186/s40494-018-0181-6. All test spectra are original synthetic
//! numerical exercises, not measured paint or named pigment recipes.

use std::fmt;

pub mod backing_layers;
pub mod coherent_film;
pub mod concentration_basis;
pub mod conditioning;
pub mod fluorescence;
pub mod fluorescence_lifetime;
pub mod hiding_contrast;

pub const N: usize = 81;
pub const FIRST_NM: u16 = 380;
pub const STEP_NM: u16 = 5;
pub const MAX_PORTIONS: usize = 8;
pub const MAX_COEFFICIENT: f64 = 1.0e6;
pub const MAX_THICKNESS: f64 = 64.0;
pub const MAX_VOLUME_PARTS: f64 = 1.0e9;
pub const MAX_CSV_BYTES: usize = 64 * 1024;
const EPS: f64 = 1.0e-11;
const FIT_EPS: f64 = 5.0e-9;
// Numerical determinacy guards, not physical measurement uncertainty.
pub const MIN_BACKING_CONTRAST: f64 = 0.05;
pub const MIN_FIT_TRANSMITTANCE: f64 = 1.0e-6;
pub type Spectrum = [f64; N];
pub type MatchingFunctions = [[f64; 3]; N];
pub type Triple = [f64; 3];

pub fn wavelengths() -> [u16; N] {
    std::array::from_fn(|i| FIRST_NM + i as u16 * STEP_NM)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Units {
    PerMillimeter,
    VirtualInverseLength,
}
impl Units {
    pub fn csv_header(self) -> &'static str {
        match self {
            Self::PerMillimeter => "wavelength_nm,k_per_mm,s_per_mm",
            Self::VirtualInverseLength => "wavelength_nm,k_virtual,s_virtual",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::PerMillimeter => "mm⁻¹ coefficients; thickness in mm",
            Self::VirtualInverseLength => "virtual inverse-length coefficients; virtual thickness",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// User declaration of an authored/numerical model, never measured data.
    Model,
    /// User-declared effective measured/fitted coefficients; not independently
    /// authenticated calibration, chemistry, pigment or paint identity.
    DeclaredMeasured,
}
impl Origin {
    pub fn label(self) -> &'static str {
        match self {
            Self::Model => "Numerical model input, not measured paint",
            Self::DeclaredMeasured => "User-declared measured basis, not instrument-verified",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Protocol {
    units: Units,
    origin: Origin,
    medium_state: String,
    method_id: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProtocolDraft<'a> {
    units: Units,
    origin: Origin,
    medium_state: &'a str,
    method_id: &'a str,
}
#[cfg(test)]
std::thread_local! {
    static PROTOCOL_OWNED_LABELS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
impl ProtocolDraft<'_> {
    /// The same exact normalized declaration as the already admitted owner.
    /// Both borrowed labels have passed the full original validation.
    pub fn matches(self, protocol: &Protocol) -> bool {
        self.units == protocol.units
            && self.origin == protocol.origin
            && self.medium_state == protocol.medium_state.as_str()
            && self.method_id == protocol.method_id.as_str()
    }
    /// Allocate the two admitted labels only when keeping this declaration.
    pub fn into_owned(self) -> Protocol {
        #[cfg(test)]
        PROTOCOL_OWNED_LABELS.with(|n| n.set(n.get() + 2));
        Protocol {
            units: self.units,
            origin: self.origin,
            medium_state: self.medium_state.to_owned(),
            method_id: self.method_id.to_owned(),
        }
    }
}
impl Protocol {
    /// medium_state includes the actual common binder, formulation and film
    /// condition (e.g. cured vs wet). method_id identifies the common
    /// preparation, thickness/measurement geometry, concentration basis and
    /// fitting/calibration procedure. Both are explicit user declarations,
    /// not a compatibility claim inferred from matching color names.
    pub fn new(units: Units, origin: Origin, medium_state: &str, method_id: &str) -> Result<Self, Error> {
        Ok(Self::draft(units, origin, medium_state, method_id)?.into_owned())
    }
    /// Validate the same complete declaration without constructing owned
    /// strings. The normalized slices borrow only the admitted draft text.
    pub fn draft<'a>(
        units: Units,
        origin: Origin,
        medium_state: &'a str,
        method_id: &'a str,
    ) -> Result<ProtocolDraft<'a>, Error> {
        if origin == Origin::DeclaredMeasured && units != Units::PerMillimeter {
            return Err(Error::Protocol);
        }
        Ok(ProtocolDraft { units, origin, medium_state: label_view(medium_state)?, method_id: label_view(method_id)? })
    }
    pub fn units(&self) -> Units {
        self.units
    }
    pub fn origin(&self) -> Origin {
        self.origin
    }
    pub fn medium_state(&self) -> &str {
        &self.medium_state
    }
    pub fn method_id(&self) -> &str {
        &self.method_id
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Label,
    Protocol,
    IncompatibleProtocol,
    Coefficient,
    Thickness,
    Portion,
    Backing,
    Oversize,
    CsvHeader,
    CsvGrid,
    CsvNumeric,
    DrawdownContrast(u16),
    DrawdownNonPhysical(u16),
    DrawdownIndeterminate(u16),
    NonPhysical,
    RelativeNormalization,
    DisplayBasis,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::DrawdownContrast(nm) => write!(f, "Insufficient known backing contrast at {nm} nm"),
            Self::DrawdownNonPhysical(nm) => write!(f, "Drawdown inconsistent with passive two-flux model at {nm} nm"),
            Self::DrawdownIndeterminate(nm) => {
                write!(f, "Separate finite K and S not identifiable within the bounded model at {nm} nm")
            }
            _ => f.write_str(match self {
                Self::Label => "Enter a bounded explicit source or protocol label",
                Self::Protocol => {
                    "Declared measured coefficients require inverse mm and an explicit compatible medium/protocol"
                }
                Self::IncompatibleProtocol => {
                    "Positive-volume constituents have different units, model/declared origin, medium state or protocol"
                }
                Self::Coefficient => "K and S must each be finite nonnegative within the declared software bound",
                Self::Thickness => "Film thickness outside bounded finite domain",
                Self::Portion => {
                    "Use 1–8 constituents with finite nonnegative relative volume parts; at least one positive"
                }
                Self::Backing => "Backing/reflectance must be passive finite fractions in 0..1",
                Self::Oversize => "Coefficient CSV exceeds 64 KiB",
                Self::CsvHeader => "Wrong explicit coefficient/unit CSV header",
                Self::CsvGrid => "Expected exact ascending 380..780 nm, 5 nm grid, no omissions or interpolation",
                Self::CsvNumeric => "Invalid finite nonnegative K/S number",
                Self::NonPhysical => "Numerical result outside passive energy bounds",
                Self::RelativeNormalization => "No usable overlap or bounded relative observer normalization",
                Self::DisplayBasis => "sRGB preview requires a declared D65/1931 reference with valid sampled white",
                // Already handled above.
                _ => "Spectral mixture error",
            }),
        }
    }
}
impl std::error::Error for Error {}

fn label(s: &str) -> Result<String, Error> {
    Ok(label_view(s)?.to_owned())
}
fn label_view(s: &str) -> Result<&str, Error> {
    if s.chars().any(char::is_control) {
        return Err(Error::Label);
    }
    let s = s.trim();
    if s.is_empty() || s.len() > 512 || s.chars().count() > 128 {
        return Err(Error::Label);
    }
    Ok(s)
}
fn bounded(x: f64, max: f64) -> bool {
    x.is_finite() && (0.0..=max).contains(&x)
}
fn passive(s: &Spectrum) -> bool {
    s.iter().copied().all(|x| bounded(x, 1.0))
}
fn unit(x: f64) -> Result<f64, Error> {
    if x.is_finite() && (-EPS..=1.0 + EPS).contains(&x) { Ok(x.clamp(0.0, 1.0)) } else { Err(Error::NonPhysical) }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Coefficients {
    k: Spectrum,
    s: Spectrum,
}
impl Coefficients {
    pub fn new(k: Spectrum, s: Spectrum) -> Result<Self, Error> {
        if !k.iter().chain(&s).copied().all(|x| bounded(x, MAX_COEFFICIENT)) {
            return Err(Error::Coefficient);
        }
        Ok(Self { k, s })
    }
    pub fn absorption(&self) -> &Spectrum {
        &self.k
    }
    pub fn scattering(&self) -> &Spectrum {
        &self.s
    }
    /// Infinite-thickness two-flux diffuse reflectivity. Undefined only
    /// where both K and S vanish: a completely optically empty medium
    /// does not become opaque merely by changing the model label.
    pub fn infinite_reflectance(&self) -> [Option<f64>; N] {
        let mut out = [None; N];
        for ((value, &k), &s) in out.iter_mut().zip(&self.k).zip(&self.s) {
            *value = infinite_terms(k, s).map(|terms| terms.reflectance());
        }
        out
    }
}

// The semi-infinite homogeneous limit depends on the ratio of K and S,
// not on their common dimensional scale. Keep the incumbent ordinary
// arithmetic; lift only the range where dimensional q could be subnormal.
const NORMAL_RATIO_SCALE: f64 = (1_u64 << 52) as f64;
const MIN_UNSCALED_RATIO: f64 = f64::MIN_POSITIVE * ((1_u64 << 54) as f64); // 2^-968.

struct InfiniteTerms {
    k: f64,
    s: f64,
    q: f64,
    denominator: f64,
}
impl InfiniteTerms {
    fn reflectance(&self) -> f64 {
        self.s / self.denominator
    }
}
fn infinite_terms(k: f64, s: f64) -> Option<InfiniteTerms> {
    if k == 0. && s == 0. {
        return None;
    }
    // Common exact binary scaling takes the least positive subnormal
    // 2^-1074 to the least normal 2^-1022. In the narrowly gated range
    // no overflow is possible; q >= K for K>0 is then normal too.
    // Outside the gate, either K is already >=2^-968 or S is and the
    // smallest possible positive K gives q >=2^-1020.5. No ordinary
    // value or extreme asymmetric tiny-K/ordinary-S ratio is rescaled.
    let (k, s) = if k.max(s) < MIN_UNSCALED_RATIO { (k * NORMAL_RATIO_SCALE, s * NORMAL_RATIO_SCALE) } else { (k, s) };
    let q = k.sqrt() * (k + 2. * s).sqrt();
    Some(InfiniteTerms { k, s, q, denominator: k + s + q })
}

/// Direct opaque-limit absorption, not 1 minus rounded reflectance.
/// A weakly absorbing semi-infinite scatterer may have R rounded to 1
/// but a separately representable positive fraction of optical loss.
fn infinite_band(k: f64, s: f64) -> Option<Band> {
    infinite_terms(k, s).map(|terms| Band {
        reflectance: terms.reflectance(),
        transmittance: 0.,
        absorption: if k == 0. {
            0.
        } else if s == 0. {
            1.
        } else {
            (terms.k + terms.q) / terms.denominator
        },
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drawdown {
    pub thickness: f64,
    /// Actual supplied opaque backing reflectance spectra (fractions).
    pub dark: Spectrum,
    pub light: Spectrum,
    /// Same preparation and thickness; actual supplied complete reflected
    /// spectra of film over the respective backings, not bare paint RGB.
    pub film_over_dark: Spectrum,
    pub film_over_light: Spectrum,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Route {
    ExplicitCoefficients,
    ImportedCsv,
    /// Keep the exact original fitted evidence; a modeled drawdown is
    /// distinguishable from user-declared measured by the Protocol origin.
    FittedDrawdown(Box<Drawdown>),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Pigment {
    name: String,
    protocol: Protocol,
    coefficients: Coefficients,
    route: Route,
}
impl Pigment {
    /// This admits only explicit independently supplied coefficients.
    /// No API accepts RGB, a Munsell index or opaque reflectance as K and S.
    pub fn new(name: &str, protocol: Protocol, coefficients: Coefficients) -> Result<Self, Error> {
        Ok(Self { name: label(name)?, protocol, coefficients, route: Route::ExplicitCoefficients })
    }
    pub fn from_csv(name: &str, protocol: Protocol, bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > MAX_CSV_BYTES {
            return Err(Error::Oversize);
        }
        let txt = std::str::from_utf8(bytes).map_err(|_| Error::CsvNumeric)?;
        let mut rows = txt.lines();
        if rows.next() != Some(protocol.units.csv_header()) {
            return Err(Error::CsvHeader);
        }
        let mut k = [0.; N];
        let mut s = [0.; N];
        for ((nm, kk), ss) in wavelengths().into_iter().zip(&mut k).zip(&mut s) {
            let line = rows.next().ok_or(Error::CsvGrid)?;
            if line.len() > 256 {
                return Err(Error::CsvNumeric);
            }
            let mut cells = line.split(',');
            if cells.next().and_then(|v| v.trim().parse::<u16>().ok()) != Some(nm) {
                return Err(Error::CsvGrid);
            }
            let number = |v: Option<&str>| {
                v.and_then(|v| v.trim().parse::<f64>().ok())
                    .filter(|v| bounded(*v, MAX_COEFFICIENT))
                    .ok_or(Error::CsvNumeric)
            };
            *kk = number(cells.next())?;
            *ss = number(cells.next())?;
            if cells.next().is_some() {
                return Err(Error::CsvNumeric);
            }
        }
        if rows.next().is_some() {
            return Err(Error::CsvGrid);
        }
        Ok(Self { name: label(name)?, protocol, coefficients: Coefficients::new(k, s)?, route: Route::ImportedCsv })
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn protocol(&self) -> &Protocol {
        &self.protocol
    }
    pub fn coefficients(&self) -> &Coefficients {
        &self.coefficients
    }
    pub fn route(&self) -> &Route {
        &self.route
    }
}

pub struct Portion<'a> {
    pub pigment: &'a Pigment,
    /// Relative VOLUME parts of the identically prepared constituents.
    /// Not mass parts, count of pixels, normalized alpha or RGB weights.
    pub volume: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Constituent {
    pub pigment: Pigment,
    pub volume_fraction: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Mixture {
    protocol: Protocol,
    components: Vec<Constituent>,
    coefficients: Coefficients,
}
// The smallest exact product of two positive binary64 inputs is
// 2^-2148. In the narrow subnormal-mixture fallback, the maximum
// legacy total is 8 × MIN_POSITIVE (2^-1019). Each nonnegative
// rounded term is <= that total, so each exact term is <16 ×
// MIN_POSITIVE and at most eight give <128 × MIN_POSITIVE (2^-1015).
// 18 limbs span 1152 bits, more than the necessary 1133 on the
// 2^-2148 lattice, with guarded carries and no heap.
// Products use a u128 (two 53-bit significands), shifted on that
// common power-of-two scale. Round once, ties-to-even, at the end.
// This also retains a tiny positive tail past an exact midpoint.
#[derive(Default)]
struct TinyWeightedSum([u64; 18]);
impl TinyWeightedSum {
    fn add_word(&mut self, mut index: usize, mut word: u64) -> Result<(), Error> {
        while word != 0 {
            let slot = self.0.get_mut(index).ok_or(Error::Coefficient)?;
            let (sum, carry) = slot.overflowing_add(word);
            *slot = sum;
            word = carry as u64;
            index += 1;
        }
        Ok(())
    }
    fn product(&mut self, fraction: f64, coefficient: f64) -> Result<(), Error> {
        // Both operands already satisfy finite nonnegative admission.
        // Express each as significand × 2^(shift-1074). Zero products
        // have no bits and need no addition.
        let parts = |v: f64| {
            let bits = v.to_bits();
            let exponent = ((bits >> 52) & 0x7ff) as usize;
            let fraction = bits & ((1_u64 << 52) - 1);
            if exponent == 0 { (u128::from(fraction), 0) } else { (u128::from(fraction | (1_u64 << 52)), exponent - 1) }
        };
        let (a, ashift) = parts(fraction);
        let (b, bshift) = parts(coefficient);
        let mut product = a * b;
        let shift = ashift + bshift;
        let mut index = shift / 64;
        let offset = shift % 64;
        while product != 0 {
            let word = product as u64;
            self.add_word(index, word << offset)?;
            if offset != 0 {
                self.add_word(index + 1, word >> (64 - offset))?;
            }
            product >>= 64;
            index += 1;
        }
        Ok(())
    }
    fn finish(self) -> Result<f64, Error> {
        let Some(index) = self.0.iter().rposition(|&word| word != 0) else {
            return Ok(0.);
        };
        let top = index * 64 + 63 - self.0.get(index).ok_or(Error::Coefficient)?.leading_zeros() as usize;
        // At least 1074 low bits are below the smallest binary64
        // quantum. Near the normal seam, retain the appropriate 53
        // significand bits instead. The admitted range keeps the
        // output spacing a tiny subnormal power of two.
        let cut = 1074.max(top.saturating_sub(52));
        let shift = cut - 1074;
        if shift >= 52 {
            return Err(Error::Coefficient);
        }
        let bit = |i: usize| self.0.get(i / 64).map(|word| (word >> (i % 64)) & 1).ok_or(Error::Coefficient);
        let mut significand = 0_u64;
        for i in (cut..=top).rev() {
            significand = (significand << 1) | bit(i)?;
        }
        let halfway = cut - 1;
        let word = halfway / 64;
        let mask = (1_u64 << (halfway % 64)) - 1;
        let sticky = self.0.get(..word).ok_or(Error::Coefficient)?.iter().any(|&x| x != 0)
            || self.0.get(word).ok_or(Error::Coefficient)? & mask != 0;
        if bit(halfway)? != 0 && (sticky || significand & 1 != 0) {
            significand += 1;
        }
        // Integer significand and chosen power-of-two spacing are
        // exactly representable; their product is the chosen float.
        Ok(significand as f64 * f64::from_bits(1_u64 << shift))
    }
}

fn tiny_weighted_band(
    ordinary: f64,
    components: &[Constituent],
    coefficient: impl Fn(&Coefficients) -> Option<f64>,
) -> Result<f64, Error> {
    // Preserve the actual ordinary multiplication/addition sequence
    // unchanged. Only reconsider channels near the subnormal range
    // which have a positive term that rounded into that range, its first
    // normal seam, or zero.
    // MAX_PORTIONS × minimum normal is an upper bound for the sum of
    // wholly subnormal products; the gate also covers its normal seam.
    if ordinary > MAX_PORTIONS as f64 * f64::MIN_POSITIVE {
        return Ok(ordinary);
    }
    let mut vulnerable = false;
    for c in components {
        let k = coefficient(c.pigment.coefficients()).ok_or(Error::Coefficient)?;
        if k > 0. && c.volume_fraction * k <= f64::MIN_POSITIVE {
            vulnerable = true;
            break;
        }
    }
    if !vulnerable {
        return Ok(ordinary);
    }
    let mut scaled = TinyWeightedSum::default();
    for c in components {
        scaled.product(c.volume_fraction, coefficient(c.pigment.coefficients()).ok_or(Error::Coefficient)?)?;
    }
    scaled.finish()
}

impl Mixture {
    /// Add effective K and S separately by relative volume. This is not
    /// mixing K/S ratios, per-band reflectance, colorimetric coordinates or
    /// encoded RGB. The protocol must match for all positive portions.
    /// Preserve exact constituent inputs and normalized volume fractions.
    pub fn new(portions: &[Portion<'_>]) -> Result<Self, Error> {
        if portions.is_empty()
            || portions.len() > MAX_PORTIONS
            || !portions.iter().all(|p| bounded(p.volume, MAX_VOLUME_PARTS))
        {
            return Err(Error::Portion);
        }
        let first = portions.iter().find(|p| p.volume > 0.).ok_or(Error::Portion)?;
        let protocol = &first.pigment.protocol;
        let mut total = 0.;
        for p in portions.iter().filter(|p| p.volume > 0.) {
            if &p.pigment.protocol != protocol {
                return Err(Error::IncompatibleProtocol);
            }
            total += p.volume;
        }
        if !(total > 0. && total.is_finite()) {
            return Err(Error::Portion);
        }
        let mut k = [0.; N];
        let mut s = [0.; N];
        let mut components = Vec::with_capacity(portions.len());
        for p in portions.iter().filter(|p| p.volume > 0.) {
            let fraction = p.volume / total;
            if !(fraction > 0. && fraction <= 1.) {
                return Err(Error::Portion);
            }
            let c = &p.pigment.coefficients;
            for (((ka, sa), &kb), &sb) in k.iter_mut().zip(&mut s).zip(&c.k).zip(&c.s) {
                *ka += fraction * kb;
                *sa += fraction * sb;
            }
            components.push(Constituent { pigment: (*p.pigment).clone(), volume_fraction: fraction });
        }
        // Independently recover only vulnerable K/S channels after all
        // positive, normalized fractions and component receipts are fixed.
        for (i, (k, s)) in k.iter_mut().zip(&mut s).enumerate() {
            *k = tiny_weighted_band(*k, &components, |c| c.k.get(i).copied())?;
            *s = tiny_weighted_band(*s, &components, |c| c.s.get(i).copied())?;
        }
        // A convex combination can exceed its endpoint only by roundoff.
        for x in k.iter_mut().chain(&mut s) {
            if !x.is_finite() || *x < 0. || *x > MAX_COEFFICIENT * (1. + EPS) {
                return Err(Error::Coefficient);
            }
            *x = (*x).min(MAX_COEFFICIENT);
        }
        Ok(Self { protocol: protocol.clone(), components, coefficients: Coefficients::new(k, s)? })
    }
    pub fn protocol(&self) -> &Protocol {
        &self.protocol
    }
    pub fn components(&self) -> &[Constituent] {
        &self.components
    }
    pub fn coefficients(&self) -> &Coefficients {
        &self.coefficients
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    /// Isolated slab reciprocal diffuse reflectance and transmission.
    pub reflectance: f64,
    pub transmittance: f64,
    /// Direct absorbed incident fraction, not a subtractive R/T residual.
    pub absorption: f64,
}
/// Shared optical kernel; callers have already admitted finite nonnegative K/S and d.
pub(crate) fn slab(k: f64, s: f64, d: f64) -> Result<Band, Error> {
    // Equivalent to hyperbolic two-flux solution, but no cosh overflow
    // and continuous at K=S=0, pure scattering, or zero thickness.
    let q = k.sqrt() * (k + 2. * s).sqrt();
    let x = q * d;
    let u = if x.abs() < 1e-6 { d * (1. - x * x / 3.) } else { x.tanh() / q };
    let e = (-x).exp();
    let sech = 2. * e / (1. + e * e);
    let denom = 1. + (k + s) * u;
    let r = unit(s * u / denom)?;
    let t = unit(sech / denom)?;
    if r + t > 1. + EPS {
        return Err(Error::NonPhysical);
    }
    // Preserve the existing R/T arithmetic and passivity correction exactly.
    let t = t.min(1. - r);
    // Algebraically A = (K*u + 1 - sech(x))/denom, but 1-sech(x) and
    // 1-R-T both lose small physical absorption through cancellation.
    // (1-e)^2/(1+e^2) is exactly 1-sech(x). For small x use expm1
    // rather than subtracting two nearly equal values; otherwise reuse e.
    // The lossless K=0 and zero-thickness cases have exact positive zero.
    let absorption = if k == 0. || d == 0. {
        0.
    } else {
        let m = if x < 0.5 { -(-x).exp_m1() } else { 1. - e };
        unit((k * u + m * m / (1. + e * e)) / denom)?
    };
    if (r + t + absorption - 1.).abs() > EPS {
        return Err(Error::NonPhysical);
    }
    Ok(Band { reflectance: r, transmittance: t, absorption })
}
// Reflection near unit return can lose a physically representable deficit
// when each transmission or reflection contribution rounded independently.
// Use the separately solved loss when return's deficit loses at least half
// of a binary64 significand (2^-26 from unity), after
// the caller checked both independently solved directions close energy.
// Ordinary return retains its existing arithmetic, particularly tiny R.
pub(crate) fn near_unit_return(reflected: f64, nonreturn: f64) -> f64 {
    const BOUNDARY: f64 = 1. / (1_u64 << 26) as f64;
    if reflected >= 1. - BOUNDARY || nonreturn <= BOUNDARY { 1. - nonreturn } else { reflected }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Backed {
    reflected: f64,
    film_loss: f64,
    ground_loss: f64,
}
fn backed(b: Band, rho: f64) -> Result<Backed, Error> {
    let denom = 1. - b.reflectance * rho;
    if denom == 0. && b.transmittance == 0. {
        // Exact model limit: perfectly reflecting and nontransmitting.
        return Ok(Backed { reflected: 1., film_loss: 0., ground_loss: 0. });
    }
    if denom <= 0. {
        return Err(Error::NonPhysical);
    }
    let returning = b.transmittance * rho / denom;
    let reflected = unit(b.reflectance + b.transmittance * returning)?;
    let film_loss = unit(b.absorption * (1. + returning))?;
    let ground_loss = unit(b.transmittance * (1. - rho) / denom)?;
    if (reflected + film_loss + ground_loss - 1.).abs() > 8. * EPS {
        return Err(Error::NonPhysical);
    }
    let reflected = near_unit_return(reflected, film_loss + ground_loss);
    Ok(Backed { reflected, film_loss, ground_loss })
}
#[derive(Clone, Debug, PartialEq)]
pub struct FilmResult {
    pub thickness: f64,
    pub bands: [Band; N],
    /// Actual model reflected fractions, on the supplied opaque backing.
    pub reflectance: Spectrum,
    /// Loss in the film (including light repeatedly returning from backing).
    pub film_absorption: Spectrum,
    /// Incident energy lost in the opaque backing; film transmission is
    /// not the same as total backing absorption.
    pub backing_absorption: Spectrum,
}
pub fn film(c: &Coefficients, thickness: f64, backing: &Spectrum) -> Result<FilmResult, Error> {
    if !bounded(thickness, MAX_THICKNESS) {
        return Err(Error::Thickness);
    }
    if !passive(backing) {
        return Err(Error::Backing);
    }
    let mut out = FilmResult {
        thickness,
        bands: [Band { reflectance: 0., transmittance: 1., absorption: 0. }; N],
        reflectance: [0.; N],
        film_absorption: [0.; N],
        backing_absorption: [0.; N],
    };
    for ((((((&k, &s), &rho), b), r), a), g) in
        c.k.iter()
            .zip(&c.s)
            .zip(backing)
            .zip(&mut out.bands)
            .zip(&mut out.reflectance)
            .zip(&mut out.film_absorption)
            .zip(&mut out.backing_absorption)
    {
        *b = slab(k, s, thickness)?;
        let backed = backed(*b, rho)?;
        *r = backed.reflected;
        *a = backed.film_loss;
        *g = backed.ground_loss;
    }
    Ok(out)
}
impl Mixture {
    pub fn film(&self, thickness: f64, backing: &Spectrum) -> Result<FilmResult, Error> {
        film(&self.coefficients, thickness, backing)
    }
}

/// Strict two-backing model fit. Both actual backing spectra and common
/// positive film thickness are essential; no fit from single R∞ or RGB.
/// Exact passive fits only: refuse weak contrast, opaque/underflowing
/// transmission, or inconsistent samples instead of clamping measured data.
pub fn fit_drawdown(name: &str, protocol: Protocol, evidence: Drawdown) -> Result<Pigment, Error> {
    let d = evidence.thickness;
    if !bounded(d, MAX_THICKNESS) || d <= 0. {
        return Err(Error::Thickness);
    }
    if ![&evidence.dark, &evidence.light, &evidence.film_over_dark, &evidence.film_over_light].into_iter().all(passive)
    {
        return Err(Error::Backing);
    }
    let mut k = [0.; N];
    let mut s = [0.; N];
    for ((((((nm, kk), ss), &g0), &g1), &y0), &y1) in wavelengths()
        .into_iter()
        .zip(&mut k)
        .zip(&mut s)
        .zip(&evidence.dark)
        .zip(&evidence.light)
        .zip(&evidence.film_over_dark)
        .zip(&evidence.film_over_light)
    {
        let (kb, sb) = fit_band(nm, d, g0, g1, y0, y1)?;
        *kk = kb;
        *ss = sb;
    }
    Ok(Pigment {
        name: label(name)?,
        protocol,
        coefficients: Coefficients::new(k, s)?,
        route: Route::FittedDrawdown(Box::new(evidence)),
    })
}

// Shared strict point inverse used by the independent diagnostic.
fn fit_band(nm: u16, d: f64, g0: f64, g1: f64, y0: f64, y1: f64) -> Result<(f64, f64), Error> {
    let invalid = || Error::DrawdownNonPhysical(nm);
    let unknown = || Error::DrawdownIndeterminate(nm);
    let contrast = g1 - g0;
    if contrast < MIN_BACKING_CONTRAST {
        return Err(Error::DrawdownContrast(nm));
    }
    if y1 < y0 - EPS {
        return Err(invalid());
    }
    let denom = contrast + g0 * g1 * (y0 - y1);
    if denom <= EPS {
        return Err(unknown());
    }
    // Inverting R_i=r+t²*g_i/(1-r*g_i), two distinct known opaque grounds.
    let r = unit((g1 * y0 - g0 * y1) / denom).map_err(|_| invalid())?;
    // Subtract the two original observations, not one observation
    // and the rounded fitted r. From the two return equations,
    // T²=(y1-y0)(1-r*g0)(1-r*g1)/contrast. Substituting the exact
    // expression for r gives the equivalent form below, avoiding
    // a second cancellation through rounded r near bright grounds.
    let delta = y1 - y0;
    let c0 = (-g0).mul_add(y1, 1.);
    let c1 = (-g1).mul_add(y0, 1.);
    let t2 = delta * contrast * c0 * c1 / (denom * denom);
    if !t2.is_finite() || t2 < -EPS {
        return Err(invalid());
    }
    let mut t = t2.max(0.).sqrt();
    if t < MIN_FIT_TRANSMITTANCE {
        return Err(unknown());
    }
    if r + t > 1. + EPS {
        return Err(invalid());
    }
    // Roundoff limited to passivity tolerance, never a measured-data fit.
    t = t.min(1. - r);
    if t < MIN_FIT_TRANSMITTANCE {
        return Err(unknown());
    }
    let (kb, sb) = if r == 0. {
        (-t.ln() / d, 0.)
    } else {
        // a−1 avoids subtracting nearly equal large terms near pure
        // scattering; asinh(z)/z tends continuously to one.
        let a_minus1 = ((1. - r) - t) * ((1. - r) + t) / (2. * r);
        let b = a_minus1.sqrt() * (a_minus1 + 2.).sqrt();
        let z = b * r / t;
        let factor = if z.abs() < 1e-6 { 1. - z * z / 6. } else { z.asinh() / z };
        let scattering = (r / t) * factor / d;
        (scattering * a_minus1, scattering)
    };
    if !bounded(kb, MAX_COEFFICIENT) || !bounded(sb, MAX_COEFFICIENT) {
        return Err(unknown());
    }
    let fitted = slab(kb, sb, d).map_err(|_| unknown())?;
    let p0 = backed(fitted, g0).map_err(|_| invalid())?.reflected;
    let p1 = backed(fitted, g1).map_err(|_| invalid())?.reflected;
    if (p0 - y0).abs() > FIT_EPS || (p1 - y1).abs() > FIT_EPS {
        return Err(invalid());
    }
    Ok((kb, sb))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RelativeResponse {
    /// Perfect-reflecting diffuser under the same supplied weighting,
    /// second channel normalized to 100 (relative XYZ only when the
    /// actual observer is an independently identified CIE observer).
    pub white: Triple,
    pub object: Triple,
}
/// Discrete object spectrum × relative light × declared matching functions.
/// Global light/observer scales and uniform 5 nm interval cancel in the
/// diffuser normalization. Arbitrary numerical functions are NOT CIE XYZ.
pub fn relative_response(
    reflectance: &Spectrum,
    light: &Spectrum,
    observer: &MatchingFunctions,
) -> Result<RelativeResponse, Error> {
    if !passive(reflectance) {
        return Err(Error::Backing);
    }
    if !light.iter().copied().all(|x| bounded(x, 1e12)) || !observer.iter().flatten().copied().all(|x| bounded(x, 1e6))
    {
        return Err(Error::RelativeNormalization);
    }
    let lmax = light.iter().copied().fold(0., f64::max);
    let cmax = observer.iter().flatten().copied().fold(0., f64::max);
    if !(lmax > 0. && cmax > 0.) {
        return Err(Error::RelativeNormalization);
    }
    let mut w = [0.; 3];
    let mut v = [0.; 3];
    for ((&r, &l), f) in reflectance.iter().zip(light).zip(observer) {
        for ((w, v), &f) in w.iter_mut().zip(&mut v).zip(f) {
            let q = (l / lmax) * (f / cmax);
            *w += q;
            *v += r * q;
        }
    }
    let [wx, wy, wz] = w;
    if !wy.is_finite() || wy < 1e-12 {
        return Err(Error::RelativeNormalization);
    }
    let scale = 100. / wy;
    let white = [wx * scale, 100., wz * scale];
    let object = v.map(|x| x * scale);
    if !white.into_iter().chain(object).all(|x| bounded(x, 1e9)) {
        return Err(Error::RelativeNormalization);
    }
    Ok(RelativeResponse { white, object })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayReference {
    pub sampled: RelativeResponse,
    /// Bradford correction from sampled D65 diffuser white to the native
    /// sRGB D65 primary white (explicit numerical small-grid correction).
    pub adapted_xyz: Triple,
    pub linear_srgb: Triple,
    pub rgb: u32,
    pub in_gamut: bool,
}
type Matrix = [Triple; 3];
const BRADFORD: Matrix = [[0.8951, 0.2664, -0.1614], [-0.7502, 1.7135, 0.0367], [0.0389, -0.0685, 1.0296]];
const BRADFORD_INV: Matrix = [
    [0.9869929055, -0.1470542564, 0.1599626517],
    [0.4323052697, 0.5183602715, 0.0492912282],
    [-0.0085286646, 0.0400428217, 0.9684866958],
];
const XYZ_TO_RGB: Matrix = [
    [3.2409699419, -1.5373831776, -0.4986107603],
    [-0.9692436363, 1.8759675015, 0.0415550574],
    [0.0556300797, -0.2039769589, 1.0569715142],
];
fn mul(m: Matrix, [x, y, z]: Triple) -> Triple {
    m.map(|[a, b, c]| a * x + b * y + c * z)
}
fn encode(c: f64) -> u32 {
    let c = c.clamp(0., 1.);
    let e = if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1. / 2.4) - 0.055 };
    (e * 255.).round() as u32
}
/// Numeric reference ONLY for samples calculated under D65 + CIE 1931.
/// The authoritative host must separately check its actual typed spectral
/// receipts (never selecting a standard merely by user label). The numerical
/// white check catches obvious wrong basis but does NOT authenticate it.
/// No monitor, ICC, pigment, arbitrary observer or actual light calibration.
pub fn d65_display_reference(sample: RelativeResponse) -> Result<DisplayReference, Error> {
    let white = sample.white.map(|x| x / 100.);
    let object = sample.object.map(|x| x / 100.);
    let target = [0.3127 / 0.3290, 1., (1. - 0.3127 - 0.3290) / 0.3290];
    if !white.iter().zip(target).all(|(&x, t)| x.is_finite() && (x - t).abs() < 0.005)
        || !object.iter().zip(white).all(|(&x, w)| bounded(x, w + EPS))
    {
        return Err(Error::DisplayBasis);
    }
    let [l, m, s] = mul(BRADFORD, white);
    let [lt, mt, st] = mul(BRADFORD, target);
    if [l, m, s].into_iter().any(|x| !x.is_finite() || x <= 0.) {
        return Err(Error::DisplayBasis);
    }
    let [x, y, z] = mul(BRADFORD, object);
    let adapted = mul(BRADFORD_INV, [x * lt / l, y * mt / m, z * st / s]);
    let linear_srgb = mul(XYZ_TO_RGB, adapted);
    if !linear_srgb.into_iter().all(f64::is_finite) {
        return Err(Error::DisplayBasis);
    }
    // White conversion roundoff only, same distinction as Munsell previews.
    let in_gamut = linear_srgb.iter().all(|&c| (-1e-8..=1. + 1e-8).contains(&c));
    let [r, g, b] = linear_srgb.map(encode);
    Ok(DisplayReference {
        sampled: sample,
        adapted_xyz: adapted.map(|x| x * 100.),
        linear_srgb,
        rgb: (r << 16) | (g << 8) | b,
        in_gamut,
    })
}

/// Four original authored virtual K/S spectra, not measured paint or named
/// actual pigments. One shared source for the Pigment Lab and optional
/// illustrative live oil palette. Index order is stable: short, long,
/// broad scatter, middle absorber. Consumers must map their material slots
/// explicitly and never treat these arrays as CIE matching functions.
pub fn authored_virtual_coefficients(index: usize) -> Option<(&'static str, Coefficients)> {
    let name = *[
        "Virtual short-band return",
        "Virtual long-band return",
        "Virtual broad scatter",
        "Virtual middle-band absorber",
    ]
    .get(index)?;
    let g = |n: f64, center: f64, width: f64| (-0.5 * ((n - center) / width).powi(2)).exp();
    let terms = wavelengths().map(|n| {
        let n = f64::from(n);
        match index {
            0 => (0.2 + 3.2 * g(n, 630., 70.), 0.65 + 0.55 * g(n, 460., 85.)),
            1 => (0.12 + 3.5 * g(n, 440., 75.), 0.9 + 0.5 * g(n, 590., 100.)),
            2 => (0.035 + 0.05 * g(n, 410., 45.), 4.3 + 1.2 * g(n, 550., 120.)),
            _ => (0.15 + 2.8 * g(n, 545., 65.), 0.42 + 0.25 * g(n, 690., 90.)),
        }
    });
    Some((name, Coefficients::new(terms.map(|(k, _)| k), terms.map(|(_, s)| s)).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borrowed_protocol_admission_has_exact_owned_validation_and_no_owned_label_construction_on_match() {
        fn old_label(s: &str) -> Result<String, Error> {
            if s.chars().any(char::is_control) {
                return Err(Error::Label);
            }
            let s = s.trim();
            if s.is_empty() || s.len() > 512 || s.chars().count() > 128 {
                return Err(Error::Label);
            }
            Ok(s.to_owned())
        }
        fn former(units: Units, origin: Origin, medium: &str, method: &str) -> Result<Protocol, Error> {
            if origin == Origin::DeclaredMeasured && units != Units::PerMillimeter {
                return Err(Error::Protocol);
            }
            Ok(Protocol { units, origin, medium_state: old_label(medium)?, method_id: old_label(method)? })
        }
        let labels = [
            String::new(),
            " ".into(),
            "oil study".into(),
            "\u{2003}oil study\u{00a0}".into(),
            "oil\tstudy".into(),
            "\u{0085}oil".into(),
            "oil\u{0000}".into(),
            "a".repeat(128),
            "a".repeat(129),
            "🟢".repeat(128),
            "🟢".repeat(129),
            format!("  {}  ", "🟢".repeat(128)),
            format!("{}{}", "a".repeat(127), "\u{0301}"),
        ];
        let mut checked = 0;
        for units in [Units::PerMillimeter, Units::VirtualInverseLength] {
            for origin in [Origin::Model, Origin::DeclaredMeasured] {
                for medium in &labels {
                    for method in &labels {
                        let old = former(units, origin, medium, method);
                        PROTOCOL_OWNED_LABELS.with(|n| n.set(0));
                        let candidate = Protocol::draft(units, origin, medium, method);
                        assert_eq!(candidate.as_ref().err(), old.as_ref().err());
                        assert_eq!(PROTOCOL_OWNED_LABELS.with(std::cell::Cell::get), 0);
                        if let (Ok(draft), Ok(expected)) = (candidate, old) {
                            for _ in 0..16 {
                                assert!(draft.matches(&expected));
                            }
                            let mut different = expected.clone();
                            different.method_id.push('x');
                            assert!(!draft.matches(&different));
                            assert_eq!(PROTOCOL_OWNED_LABELS.with(std::cell::Cell::get), 0);
                            let owned = draft.into_owned();
                            assert_eq!(owned, expected);
                            assert_eq!(PROTOCOL_OWNED_LABELS.with(std::cell::Cell::get), 2);
                            assert_eq!(Protocol::new(units, origin, medium, method).unwrap(), owned);
                        }
                        checked += 1;
                    }
                }
            }
        }
        assert_eq!(checked, 676);
        let prior = Protocol::new(Units::VirtualInverseLength, Origin::Model, "medium", "method").unwrap();
        let same =
            Protocol::draft(Units::VirtualInverseLength, Origin::Model, "\u{2003}medium ", " method\u{00a0}").unwrap();
        assert!(same.matches(&prior));
        for different in [
            Protocol::draft(Units::PerMillimeter, Origin::Model, "medium", "method").unwrap(),
            Protocol::draft(Units::PerMillimeter, Origin::DeclaredMeasured, "medium", "method").unwrap(),
            Protocol::draft(Units::VirtualInverseLength, Origin::Model, "Medium", "method").unwrap(),
            Protocol::draft(Units::VirtualInverseLength, Origin::Model, "medium", "Method").unwrap(),
        ] {
            assert!(!different.matches(&prior));
        }
    }

    fn near(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a:.15} != {b:.15} (tol {tol})");
    }
    fn model() -> Protocol {
        Protocol::new(
            Units::VirtualInverseLength,
            Origin::Model,
            "Original common virtual-vehicle state",
            "Volume-normalized synthetic test",
        )
        .unwrap()
    }
    fn coeff(k: f64, s: f64) -> Coefficients {
        Coefficients::new([k; N], [s; N]).unwrap()
    }
    fn pigment(name: &str, k: f64, s: f64) -> Pigment {
        Pigment::new(name, model(), coeff(k, s)).unwrap()
    }
    fn csv(header: &str, k: f64, s: f64) -> Vec<u8> {
        let mut out = format!("{header}\n");
        for nm in wavelengths() {
            out.push_str(&format!("{nm},{k},{s}\n"));
        }
        out.into_bytes()
    }

    #[test]
    fn pigment_spectral_relative_volume_mixture_separate_coefficients_not_rgb_or_ratios() {
        let a = pigment("Abstract absorption A", 2., 1.);
        let b = pigment("Abstract scattering B", 1., 5.);
        let m = Mixture::new(&[Portion { pigment: &a, volume: 3. }, Portion { pigment: &b, volume: 1. }]).unwrap();
        assert_eq!(m.coefficients().absorption(), &[1.75; N]);
        assert_eq!(m.coefficients().scattering(), &[2.; N]);
        assert_eq!(m.components()[0].volume_fraction, 0.75);
        near(m.components().iter().map(|i| i.volume_fraction).sum(), 1., 1e-15);
        let reference = m.coefficients().infinite_reflectance()[0].unwrap();
        let area_mix = 0.75 * a.coefficients().infinite_reflectance()[0].unwrap()
            + 0.25 * b.coefficients().infinite_reflectance()[0].unwrap();
        near(reference, 0.2889278074438099, 1e-12);
        assert!((reference - area_mix).abs() > 0.02, "intimate mixture is not a reflectance mosaic");
        let ratio_model: f64 = 3. * (2. / 1.) / 4. + (1. / 5.) / 4.;
        assert!((ratio_model - 1.75 / 2.).abs() > 0.5);
        let swapped =
            Mixture::new(&[Portion { pigment: &b, volume: 7. }, Portion { pigment: &a, volume: 21. }]).unwrap();
        assert_eq!(swapped.coefficients(), m.coefficients());
        let whole = Mixture::new(&[Portion { pigment: &a, volume: 2. }, Portion { pigment: &b, volume: 0. }]).unwrap();
        assert_eq!(whole.coefficients(), a.coefficients());
        assert_eq!(whole.components().len(), 1);
        let again =
            Mixture::new(&[Portion { pigment: &a, volume: 0.1 }, Portion { pigment: &a, volume: 0.3 }]).unwrap();
        near(again.coefficients().absorption()[0], 2., 1e-14);
    }

    #[test]
    fn pigment_spectral_mixture_exact_subnormal_weighted_products_and_ties() {
        let min = f64::from_bits(1);
        let largest = f64::MIN_POSITIVE.next_down();
        let a = pigment("Minimum represented medium", min, min);
        let b = pigment("Five represented units", 5. * min, 5. * min);
        let zero = pigment("Optically empty medium", 0., 0.);
        let ignored = pigment("Dormant ordinary medium", 1., 2.);
        let equal = Mixture::new(&[
            Portion { pigment: &a, volume: 1. },
            Portion { pigment: &ignored, volume: 0. },
            Portion { pigment: &a, volume: 1. },
        ])
        .unwrap();
        assert_eq!(0.5 * min + 0.5 * min, 0., "former independently rounded products");
        assert_eq!(equal.coefficients(), a.coefficients());
        assert_eq!(equal.components().len(), 2);
        for c in equal.components() {
            assert_eq!(&c.pigment, &a);
            assert_eq!(c.volume_fraction, 0.5);
        }
        assert_eq!(equal.coefficients().infinite_reflectance(), a.coefficients().infinite_reflectance());
        assert!(equal.coefficients().infinite_reflectance()[0].is_some());
        assert_eq!(equal.film(1., &[0.; N]).unwrap().bands[0].absorption, min);

        let pair = [Portion { pigment: &a, volume: 1. }, Portion { pigment: &b, volume: 1. }];
        let m = Mixture::new(&pair).unwrap();
        assert_eq!(0.5 * min + 0.5 * (5. * min), 2. * min);
        assert_eq!(m.coefficients().absorption(), &[3. * min; N]);
        assert_eq!(m.coefficients().scattering(), &[3. * min; N]);
        assert_eq!((&m.components()[0].pigment, &m.components()[1].pigment), (&a, &b));
        let reverse =
            Mixture::new(&[Portion { pigment: &b, volume: 1. }, Portion { pigment: &a, volume: 1. }]).unwrap();
        assert_eq!(reverse.coefficients(), m.coefficients());
        assert_eq!((&reverse.components()[0].pigment, &reverse.components()[1].pigment), (&b, &a));

        let seam = pigment("Largest subnormal", largest, largest);
        assert_eq!(0.5 * largest + 0.5 * largest, f64::MIN_POSITIVE);
        let m =
            Mixture::new(&[Portion { pigment: &seam, volume: 1. }, Portion { pigment: &seam, volume: 1. }]).unwrap();
        assert_eq!(m.coefficients(), seam.coefficients());

        let m = Mixture::new(&[Portion { pigment: &a, volume: 1. }, Portion { pigment: &zero, volume: 1. }]).unwrap();
        assert_eq!(m.coefficients(), zero.coefficients(), "true midpoint rounds to even zero");
        // The positive fraction of the third, tiny constituent remains
        // admitted. Its product is 2^-2148, beyond even scaled float
        // precision in a simple fallback, but makes the midpoint round up.
        let m = Mixture::new(&[
            Portion { pigment: &a, volume: 1. },
            Portion { pigment: &zero, volume: 1. },
            Portion { pigment: &a, volume: 2. * min },
        ])
        .unwrap();
        assert_eq!(m.components()[2].volume_fraction.to_bits(), 1);
        assert_eq!(m.coefficients(), a.coefficients(), "positive sticky tail cannot disappear at a midpoint");

        // Ordinary K and S retain the former coefficient bits even with
        // a tiny term in one constituent or a different source order.
        let ordinary = pigment("Ordinary medium", 0.19876423768912346, 1.2345678901234567);
        let portions = [Portion { pigment: &ordinary, volume: 0.3 }, Portion { pigment: &a, volume: 0.7 }];
        let m = Mixture::new(&portions).unwrap();
        let legacy = |f: fn(&Coefficients) -> f64| {
            let total = portions.iter().map(|p| p.volume).sum::<f64>();
            let mut sum = 0.;
            for p in &portions {
                sum += (p.volume / total) * f(p.pigment.coefficients());
            }
            sum
        };
        assert_eq!(m.coefficients().absorption()[0].to_bits(), legacy(|c| c.k[0]).to_bits());
        assert_eq!(m.coefficients().scattering()[0].to_bits(), legacy(|c| c.s[0]).to_bits());
        eprintln!(
            "PIGMENT EXACT SUBNORMAL WEIGHTED MIXTURE EXECUTED direct products, seam, sticky midpoint, order and ordinary bits"
        );
    }

    #[test]
    fn pigment_spectral_passive_slab_limits_and_arbitrary_backing_energy() {
        let ground = std::array::from_fn(|i| i as f64 / (N - 1) as f64);
        for (k, s) in [(0., 0.), (2., 0.), (0., 4.), (0.25, 3.5), (1e6, 1e6), (1e-12, 1e6)] {
            for thickness in [0., 1e-9, 0.01, 1., MAX_THICKNESS] {
                let f = film(&coeff(k, s), thickness, &ground).unwrap();
                for (i, &ground_value) in ground.iter().enumerate() {
                    let b = f.bands[i];
                    near(b.reflectance + b.transmittance + b.absorption, 1., 2e-11);
                    near(f.reflectance[i] + f.film_absorption[i] + f.backing_absorption[i], 1., 8e-11);
                    assert!(
                        [
                            b.reflectance,
                            b.transmittance,
                            b.absorption,
                            f.reflectance[i],
                            f.film_absorption[i],
                            f.backing_absorption[i]
                        ]
                        .into_iter()
                        .all(|v| (0.0..=1.0).contains(&v))
                    );
                    if thickness == 0. || k == 0. && s == 0. {
                        near(f.reflectance[i], ground_value, 1e-12);
                    }
                    if s == 0. {
                        near(b.reflectance, 0., 1e-12);
                        near(b.transmittance, (-k * thickness).exp(), 1e-12);
                    }
                    if k == 0. {
                        near(b.reflectance, s * thickness / (1. + s * thickness), 1e-12);
                        near(b.absorption, 0., 1e-12);
                    }
                }
            }
        }
        let c = coeff(0.8, 1.7);
        let black = film(&c, 64., &[0.; N]).unwrap();
        let white = film(&c, 64., &[1.; N]).unwrap();
        near(black.reflectance[0], white.reflectance[0], 1e-12);
        near(black.reflectance[0], c.infinite_reflectance()[0].unwrap(), 1e-12);
        assert_eq!(coeff(0., 0.).infinite_reflectance(), [None; N]);
        assert!(film(&c, f64::NAN, &[0.; N]).is_err());
        assert!(film(&c, 1., &[1.01; N]).is_err());
    }

    #[test]
    fn pigment_spectral_semi_infinite_subnormal_coefficients_preserve_ratio_and_ordinary_bits() {
        let min = f64::from_bits(1);
        // Powers of two shift the represented small coefficient pair
        // into an ordinary equal-ratio model without changing its ratio.
        for (k, s) in [(1., 1.), (1., 2.), (2., 1.), (3., 5.), (17., 101.), (256., 0.), (0., 4096.)] {
            let tiny = infinite_band(k * min, s * min).unwrap();
            let ordinary = infinite_band(k, s).unwrap();
            assert_eq!(tiny.reflectance.to_bits(), ordinary.reflectance.to_bits());
            assert_eq!(tiny.absorption.to_bits(), ordinary.absorption.to_bits());
            assert_eq!(tiny.transmittance.to_bits(), 0_f64.to_bits());
            assert_eq!(coeff(k * min, s * min).infinite_reflectance()[0], Some(tiny.reflectance));
        }
        let equal = infinite_band(min, min).unwrap();
        let legacy_q = min.sqrt() * (min + 2. * min).sqrt();
        assert_eq!(min / (min + min + legacy_q), 0.25, "former dimensional result");
        assert!((equal.reflectance - 0.2679491924311227_f64).abs() <= f64::EPSILON);
        assert!((equal.absorption - 0.7320508075688773_f64).abs() <= f64::EPSILON);
        let mixed = infinite_band(min, f64::MIN_POSITIVE).unwrap();
        let expected = infinite_band(2_f64.powi(-52), 1.).unwrap();
        assert_eq!(mixed.reflectance.to_bits(), expected.reflectance.to_bits());
        assert_eq!(mixed.absorption.to_bits(), expected.absorption.to_bits());
        assert!((mixed.absorption / 2.107342403340241e-8_f64 - 1.).abs() < 4e-15);

        // No new arithmetic in the unscaled region, including the
        // minimum coefficient against ordinary strong scattering.
        for k in [0., min, 1e-300, 1e-280, 1e-20, 0.25, 1., 1e6] {
            for s in [0., min, 1e-280, MIN_UNSCALED_RATIO, 1e-20, 1., 1e6] {
                if k.max(s) < MIN_UNSCALED_RATIO {
                    continue;
                }
                let q = k.sqrt() * (k + 2. * s).sqrt();
                let denominator = k + s + q;
                let old_r = s / denominator;
                let old_a = if k == 0. {
                    0.
                } else if s == 0. {
                    1.
                } else {
                    (k + q) / denominator
                };
                let band = infinite_band(k, s).unwrap();
                assert_eq!(band.reflectance.to_bits(), old_r.to_bits());
                assert_eq!(band.absorption.to_bits(), old_a.to_bits());
            }
        }
        assert!(infinite_band(0., 0.).is_none());
        assert_eq!(infinite_band(-0., min).unwrap().absorption.to_bits(), 0_f64.to_bits());
        assert_eq!(infinite_band(min, -0.).unwrap().absorption, 1.);
        let boundary = infinite_band(min, MIN_UNSCALED_RATIO).unwrap();
        let before = infinite_band(min, MIN_UNSCALED_RATIO.next_down()).unwrap();
        assert!((boundary.absorption - before.absorption).abs() <= 2e-31);
        eprintln!(
            "PIGMENT SEMI-INFINITE SCALE INVARIANCE EXECUTED paired subnormal normal crossover and exact ordinary bits"
        );
    }
    #[test]
    fn pigment_spectral_direct_absorption_preserves_exact_zero_tiny_loss_and_legacy_rt() {
        let legacy = |k: f64, s: f64, d: f64| {
            let q = k.sqrt() * (k + 2. * s).sqrt();
            let x = q * d;
            let u = if x.abs() < 1e-6 { d * (1. - x * x / 3.) } else { x.tanh() / q };
            let e = (-x).exp();
            let sech = 2. * e / (1. + e * e);
            let denom = 1. + (k + s) * u;
            let r = unit(s * u / denom).unwrap();
            let t = unit(sech / denom).unwrap().min(1. - r);
            (r, t)
        };
        let min = f64::from_bits(1);
        for k in [0., min, 1e-300, 1e-20, 1e-12, 0.1, 1., 1e6] {
            for s in [0., min, 1e-300, 1e-20, 1e-12, 0.1, 1.7, 1e6] {
                for d in [0., min, 1e-300, 1e-20, 1e-6, 0.37, 7., 64.] {
                    let f = film(&coeff(k, s), d, &[0.37; N]).unwrap();
                    let old = legacy(k, s, d);
                    let band = f.bands[0];
                    assert_eq!(band.reflectance.to_bits(), old.0.to_bits());
                    assert_eq!(band.transmittance.to_bits(), old.1.to_bits());
                    let old_reflection = unit(old.0 + old.1 * (old.1 * 0.37 / (1. - old.0 * 0.37))).unwrap();
                    assert_eq!(f.reflectance[0].to_bits(), old_reflection.to_bits());
                    near(band.reflectance + band.transmittance + band.absorption, 1., EPS);
                    near(f.reflectance[0] + f.film_absorption[0] + f.backing_absorption[0], 1., 8. * EPS);
                    if k == 0. || d == 0. {
                        assert_eq!(band.absorption.to_bits(), 0_f64.to_bits());
                        assert_eq!(f.film_absorption[0].to_bits(), 0_f64.to_bits());
                    }
                }
            }
        }
        let (r, t) = legacy(0., 0.1, 7.);
        assert_eq!(1. - r - t, f64::EPSILON / 2., "old residual creates a loss in an exactly conservative slab");
        for rho in [0., 0.1, 0.37, 1.] {
            let pure = film(&coeff(0., 0.1), 7., &[rho; N]).unwrap();
            assert_eq!(pure.bands[0].absorption, 0.);
            assert_eq!(pure.film_absorption[0], 0.);
            let tiny = film(&coeff(1e-20, 0.1), 7., &[rho; N]).unwrap();
            near(tiny.bands[0].absorption, 7e-20, 2e-34);
            let return_flux = tiny.bands[0].transmittance * rho / (1. - tiny.bands[0].reflectance * rho);
            near(tiny.film_absorption[0], 7e-20 * (1. + return_flux), 4e-34);
        }
        let tiny_absorber = film(&coeff(1e-20, 0.), 1., &[0.; N]).unwrap();
        assert_eq!(tiny_absorber.bands[0].transmittance, 1.);
        near(tiny_absorber.bands[0].absorption, 1e-20, 1e-35);
        let min_absorber = film(&coeff(min, 0.), 1., &[0.; N]).unwrap();
        assert_eq!(min_absorber.bands[0].absorption, min);
        eprintln!("PIGMENT DIRECT ABSORPTION EXECUTED zero, subnormal, exact prior R/T and backed reflection");
    }

    #[test]
    fn pigment_spectral_near_unit_backed_return_retains_combined_direct_loss() {
        let k = 2_f64.powi(-55);
        let half = film(&coeff(k, 0.), 1., &[1.; N]).unwrap();
        let full = film(&coeff(k, 0.), 2., &[1.; N]).unwrap();
        // Each transmission rounds to one. Reconstructing the backed
        // return from its rounded product used to report one for both.
        assert_eq!(half.bands[0].transmittance, 1.);
        assert_eq!(full.bands[0].transmittance, 1.);
        assert_eq!(half.reflectance, [1.; N]);
        assert_eq!(half.film_absorption, [2_f64.powi(-54); N]);
        // Independent pure absorption over a mirror: exp(-2 K d);
        // total nonreturn is -expm1(-2 K d), not 1 - rounded R.
        let exact_return = (-4. * k).exp();
        let exact_nonreturn = -(-4. * k).exp_m1();
        assert_eq!(exact_return, 1_f64.next_down());
        assert_eq!(full.reflectance, [exact_return; N]);
        assert_eq!(full.film_absorption, [exact_nonreturn; N]);
        assert_eq!(full.backing_absorption, [0.; N]);

        let clear = slab(0., 0., 0.).unwrap();
        for rho in [0., f64::from_bits(1), 0.37, 0.75, 1_f64.next_down(), 1.] {
            let f = backed(clear, rho).unwrap();
            assert_eq!(f.reflected.to_bits(), rho.to_bits());
            assert_eq!(f.film_loss, 0.);
            assert_eq!(f.ground_loss, 1. - rho);
        }
        for (r, loss) in [(0.37, 0.63), (0.75, 0.25), (0., 1.)] {
            assert_eq!(near_unit_return(r, loss).to_bits(), r.to_bits());
        }
        eprintln!("PIGMENT NEAR UNIT BACKED RETURN EXECUTED exact direct-loss boundary and ordinary controls");
    }

    fn drawdown(c: &Coefficients, thickness: f64, dark: Spectrum, light: Spectrum) -> Drawdown {
        let film_over_dark = film(c, thickness, &dark).unwrap().reflectance;
        let film_over_light = film(c, thickness, &light).unwrap().reflectance;
        Drawdown { thickness, dark, light, film_over_dark, film_over_light }
    }
    #[test]
    fn pigment_spectral_two_backing_fit_varied_independent_k_s_and_thickness() {
        // Independent spectral ramps, including purely absorbing and purely
        // scattering endpoints. No actual artist/paint identity is implied.
        let k = std::array::from_fn(|i| i as f64 / 40.);
        let s = std::array::from_fn(|i| (N - 1 - i) as f64 / 25.);
        let c = Coefficients::new(k, s).unwrap();
        let dark = std::array::from_fn(|i| 0.04 + 0.04 * i as f64 / (N - 1) as f64);
        let light = std::array::from_fn(|i| 0.91 - 0.08 * i as f64 / (N - 1) as f64);
        let evidence = drawdown(&c, 0.37, dark, light);
        let fit = fit_drawdown("Original finite numerical drawdown", model(), evidence.clone()).unwrap();
        assert_eq!(fit.route(), &Route::FittedDrawdown(Box::new(evidence)));
        for i in 0..N {
            near(fit.coefficients().absorption()[i], k[i], 5e-8);
            near(fit.coefficients().scattering()[i], s[i], 5e-8);
        }
        // Predict a genuinely different thickness and third independently
        // supplied backing, not simply repeat the two fitted observations.
        let third = std::array::from_fn(|i| 0.2 + 0.6 * i as f64 / (N - 1) as f64);
        let direct = film(&c, 1.1, &third).unwrap();
        let estimate = film(fit.coefficients(), 1.1, &third).unwrap();
        for (a, b) in direct.reflectance.iter().zip(&estimate.reflectance) {
            near(*a, *b, 2e-9);
        }
        for (k, s) in [(0., 0.), (0., 2.), (2., 0.), (0.1, 0.02)] {
            let expected = coeff(k, s);
            let f = fit_drawdown("Limit", model(), drawdown(&expected, 0.5, [0.; N], [1.; N])).unwrap();
            near(f.coefficients().absorption()[0], k, 1e-10);
            near(f.coefficients().scattering()[0], s, 1e-10);
        }
        let mut bad = drawdown(&c, 0.37, dark, light);
        bad.light[3] = bad.dark[3] + 0.001;
        assert_eq!(fit_drawdown("bad", model(), bad), Err(Error::DrawdownContrast(395)));
        let mut bad = drawdown(&c, 0.37, dark, light);
        bad.film_over_light[4] = 0.;
        assert_eq!(fit_drawdown("bad", model(), bad), Err(Error::DrawdownNonPhysical(400)));
        let thick = drawdown(&coeff(200., 100.), 2., [0.; N], [1.; N]);
        assert_eq!(fit_drawdown("Opaque", model(), thick), Err(Error::DrawdownIndeterminate(380)));
    }

    #[test]
    fn pigment_spectral_two_backing_transmission_determinacy_from_actual_observation_difference() {
        let (g0, g1, y0) = (0.125_f64, 0.25_f64, 0.75_f64);
        let observation = |n| f64::from_bits(y0.to_bits() + n);
        let old_t = |y1: f64| {
            let d = g1 - g0 + g0 * g1 * (y0 - y1);
            let r = (g1 * y0 - g0 * y1) / d;
            ((y1 - r) * (1. - r * g1) / g1).sqrt()
        };
        assert!(
            old_t(observation(1529)) > MIN_FIT_TRANSMITTANCE,
            "literal former subtractive fit admitted this exact below-threshold drawdown"
        );
        // Independent exact-rational threshold references for these
        // particular stored binary64 values (not measured uncertainty).
        for (n, expected, admitted) in [
            (1528, 9.996488716931345e-7_f64, false),
            (1529, 9.999759284241798e-7, false),
            (1530, 1.0003028782215133e-6, true),
        ] {
            let y1 = observation(n);
            assert_eq!(expected >= MIN_FIT_TRANSMITTANCE, admitted);
            let data = Drawdown {
                thickness: 1.,
                dark: [g0; N],
                light: [g1; N],
                film_over_dark: [y0; N],
                film_over_light: [y1; N],
            };
            if !admitted {
                assert_eq!(
                    fit_drawdown("Below point threshold", model(), data),
                    Err(Error::DrawdownIndeterminate(380))
                );
                assert_eq!(fit_band(780, 1., g0, g1, y0, y1), Err(Error::DrawdownIndeterminate(780)));
            } else {
                let fitted = fit_drawdown("Admitted point threshold", model(), data.clone()).unwrap();
                assert_eq!(fitted.route(), &Route::FittedDrawdown(Box::new(data)));
                let k = fitted.coefficients().absorption()[0];
                let s = fitted.coefficients().scattering()[0];
                let isolated = slab(k, s, 1.).unwrap();
                assert!(isolated.transmittance >= MIN_FIT_TRANSMITTANCE);
                assert!((isolated.transmittance - expected).abs() < 1e-20);
                assert!((backed(isolated, g0).unwrap().reflected - y0).abs() < 1e-14);
                assert!((backed(isolated, g1).unwrap().reflected - y1).abs() < 1e-14);
            }
        }
        // The old forward residual could not distinguish these cases;
        // preserve exact-zero signal and reversed/weak source refusal.
        assert_eq!(fit_band(380, 1., g0, g1, y0, y0), Err(Error::DrawdownIndeterminate(380)));
        assert_eq!(fit_band(380, 1., g0, g0, y0, y0), Err(Error::DrawdownContrast(380)));
        assert_eq!(fit_band(380, 1., g0, g1, y0, 0.5), Err(Error::DrawdownNonPhysical(380)));
        eprintln!("PIGMENT DIRECT TWO-BACKING TRANSMISSION THRESHOLD EXECUTED 1528/1529 refusal 1530 admit");
    }

    #[test]
    fn pigment_spectral_strict_csv_protocol_fraction_and_no_rgb_route() {
        let p = model();
        let data = csv(p.units().csv_header(), 1., 2.);
        let a = Pigment::from_csv("Original coefficient table", p.clone(), &data).unwrap();
        assert_eq!(a.route(), &Route::ImportedCsv);
        assert_eq!(a.coefficients(), &coeff(1., 2.));
        for invalid in [
            String::from_utf8(data.clone()).unwrap().replace("385,1,2", "380,1,2"),
            String::from_utf8(data.clone()).unwrap().replace("385,1,2\n", ""),
            String::from_utf8(data.clone()).unwrap().replace("385,1,2", "385,NaN,2"),
            String::from_utf8(data.clone()).unwrap().replace("385,1,2", "385,-1,2"),
            String::from_utf8(data.clone()).unwrap().replace("385,1,2", "385,1,1000001"),
            String::from_utf8(data.clone()).unwrap().replace("385,1,2", "385,1,2,3"),
            String::from_utf8(data.clone()).unwrap().replace("k_virtual,s_virtual", "reflectance_fraction"),
            String::from_utf8(data.clone()).unwrap().replace("k_virtual,s_virtual", "k_per_mm,s_per_mm"),
        ] {
            assert!(Pigment::from_csv("Malformed", p.clone(), invalid.as_bytes()).is_err());
        }
        assert_eq!(Pigment::from_csv("Oversize", p.clone(), &vec![b'a'; MAX_CSV_BYTES + 1]), Err(Error::Oversize));
        assert_eq!(
            Protocol::new(Units::VirtualInverseLength, Origin::DeclaredMeasured, "m", "setup"),
            Err(Error::Protocol)
        );
        let m = Protocol::new(
            Units::PerMillimeter,
            Origin::DeclaredMeasured,
            "Declared vehicle A",
            "Shared declared setup A",
        )
        .unwrap();
        let b = Pigment::from_csv(
            "Declared coefficients, no hardware verification",
            m.clone(),
            &csv(m.units().csv_header(), 1., 2.),
        )
        .unwrap();
        assert_eq!(
            Mixture::new(&[Portion { pigment: &a, volume: 1. }, Portion { pigment: &b, volume: 1. }]),
            Err(Error::IncompatibleProtocol)
        );
        let c = Pigment::new(
            "Different actual medium",
            Protocol::new(
                Units::PerMillimeter,
                Origin::DeclaredMeasured,
                "Declared vehicle B",
                "Shared declared setup A",
            )
            .unwrap(),
            coeff(1., 2.),
        )
        .unwrap();
        assert_eq!(
            Mixture::new(&[Portion { pigment: &b, volume: 1. }, Portion { pigment: &c, volume: 1. }]),
            Err(Error::IncompatibleProtocol)
        );
        assert_eq!(Mixture::new(&[Portion { pigment: &a, volume: 0. }]), Err(Error::Portion));
        assert_eq!(Mixture::new(&[Portion { pigment: &a, volume: -1. }]), Err(Error::Portion));
        assert_eq!(Mixture::new(&[Portion { pigment: &a, volume: f64::INFINITY }]), Err(Error::Portion));
        assert!(Coefficients::new([f64::NAN; N], [1.; N]).is_err());
    }

    #[test]
    fn pigment_spectral_actual_weighted_response_relights_same_unchanged_spectrum() {
        // Three simple authored nonstandard matching functions, not CIE.
        let mut f = [[0.; 3]; N];
        f[0] = [1., 0., 0.];
        f[1] = [0., 1., 0.];
        f[2] = [0., 0., 1.];
        f[3] = [1.; 3];
        let mut reflectance = [0.5; N];
        reflectance[..4].copy_from_slice(&[0.75, 0.75, 0.75, 0.25]);
        let ref1 = relative_response(&reflectance, &[1.; N], &f).unwrap();
        assert_eq!(ref1.white, [100.; 3]);
        assert_eq!(ref1.object, [50.; 3]);
        let mut lamp = [1.; N];
        lamp[3] = 2.;
        let alt = relative_response(&reflectance, &lamp, &f).unwrap();
        for value in alt.object {
            near(value, 125. / 3., 1e-12);
        }
        assert_eq!(alt, relative_response(&reflectance, &lamp.map(|v| v * 7.), &f).unwrap());
        assert_eq!(d65_display_reference(ref1), Err(Error::DisplayBasis));
        assert!(relative_response(&reflectance, &[0.; N], &f).is_err());
        assert_eq!(reflectance[..4], [0.75, 0.75, 0.75, 0.25]);
    }

    #[test]
    fn pigment_spectral_d65_preview_preserves_raw_and_marks_actual_gamut() {
        // Independent assumed numerical sampled-near-D65 white, not a CIE
        // file or authenticated light. Host proof is a separate receipt gate.
        let white = [95.04, 100., 108.88];
        let r = RelativeResponse { white, object: white };
        let w = d65_display_reference(r).unwrap();
        assert_eq!(w.sampled, r);
        assert_eq!(w.rgb, 0xFFFFFF);
        assert!(w.in_gamut);
        let neutral = d65_display_reference(RelativeResponse { white, object: white.map(|v| v * 0.25) }).unwrap();
        assert!(neutral.in_gamut);
        assert_eq!(neutral.rgb, 0x898989);
        let black = d65_display_reference(RelativeResponse { white, object: [0.; 3] }).unwrap();
        assert_eq!(black.rgb, 0);
        assert!(black.in_gamut);
        let intense = d65_display_reference(RelativeResponse { white, object: [0.001, 0.001, 90.] }).unwrap();
        assert!(!intense.in_gamut);
        assert!(intense.linear_srgb.iter().any(|v| *v < 0. || *v > 1.));
        assert!(d65_display_reference(RelativeResponse { white, object: [1000., 1., 1.] }).is_err());
    }
}
