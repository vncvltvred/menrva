//! Explicit user-supplied sampled reflectance, illuminant and matching functions.
//! 380..780 nm at 5 nm common spacing, nonnegative passive object color only.
//! No data download, built-in measured samples, wavelength extrapolation,
//! RGB reconstruction, canvas action, pigment recipe or CCT→SPD inference.
//! Generic functions yield relative responses, not CIE color differences.
//! An original CIE observer is identified only by official metadata SHA256,
//! and then also validated as its full original table before extracting rows.

use super::delta_e00;
use super::measurement::{Method, Origin, Triple, displayed_rounded, xyz_lab};
use crate::viewing_conditions::{Appearance, ViewingConditions, appearance_sampled_cie1931};
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read, path::Path};

pub mod grid_resolution;
pub mod mismatch_attribution;

pub const FIRST_NM: u16 = 380;
pub const LAST_NM: u16 = 780;
pub const STEP_NM: u16 = 5;
pub const N: usize = 81;
pub const MAX_BYTES: usize = 128 * 1024;
pub fn wavelengths() -> [u16; N] {
    std::array::from_fn(|i| FIRST_NM + i as u16 * STEP_NM)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Reflectance,
    Illuminant,
    Observer,
}
impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Self::Reflectance => "Reflectance",
            Self::Illuminant => "Relative illuminant SPD",
            Self::Observer => "Matching functions",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Official {
    Cie1931,
    Cie1964,
    A,
    D50,
    D65,
    C,
}
impl Official {
    pub const ALL: [Self; 6] = [Self::Cie1931, Self::Cie1964, Self::A, Self::D50, Self::D65, Self::C];
    pub fn label(self) -> &'static str {
        match self {
            Self::Cie1931 => "CIE 1931 2° standard colorimetric observer",
            Self::Cie1964 => "CIE 1964 10° standard colorimetric observer",
            Self::A => "CIE standard illuminant A",
            Self::D50 => "CIE standard illuminant D50",
            Self::D65 => "CIE standard illuminant D65",
            Self::C => "CIE illuminant C (historical)",
        }
    }
    pub fn doi(self) -> &'static str {
        match self {
            Self::Cie1931 => "10.25039/CIE.DS.xvudnb9b",
            Self::Cie1964 => "10.25039/CIE.DS.sqksu2n5",
            Self::A => "10.25039/CIE.DS.8jsxjrsn",
            Self::D50 => "10.25039/CIE.DS.etgmuqt5",
            Self::D65 => "10.25039/CIE.DS.hjfjmt59",
            Self::C => "10.25039/CIE.DS.mjdd2enu",
        }
    }
    pub fn sha256(self) -> &'static str {
        match self {
            Self::Cie1931 => "fa663e3535a7e0763a745993a1f0a192eb0275ac46ad2d1befd7626841e713c1",
            Self::Cie1964 => "1b27fd4e8ca1167b47c3a6aee3aafe56abc57eae51fa20032cb83704224a27dc",
            Self::A => "61ef23fe146b8b665c74706717ab28cec7db6c9022993490bdc71991f43cb59b",
            Self::D50 => "b23049c6f7b266c1c1fbe147aa271e8930ca02d6e569c5ae1804c036faea4193",
            Self::D65 => "e76f210bffff3d552ef7113025da5f325d5dfec200dd4b878b1a2f3a507032cb",
            Self::C => "51c53bf065345fc1fb9d50aff40fb0a2ce370bcf35121a3dc4bafc0888602f0b",
        }
    }
    fn role(self) -> Role {
        match self {
            Self::Cie1931 | Self::Cie1964 => Role::Observer,
            _ => Role::Illuminant,
        }
    }
    fn grids(self) -> &'static [[u16; 3]] {
        match self {
            Self::Cie1931 | Self::Cie1964 => &[[360, 830, 1]],
            Self::A | Self::D50 => &[[300, 830, 1]],
            // Official metadata description/column-bound discrepancies are
            // handled only after exact byte identity. Report the actual admitted
            // original grid. A different, unrecognized revision cannot use this.
            Self::D65 => &[[300, 830, 1], [360, 830, 1]],
            Self::C => &[[300, 780, 5], [380, 780, 5]],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Fraction,
    Percent,
    RelativeSpd,
    MatchingFunction,
}
impl Unit {
    pub fn label(self) -> &'static str {
        match self {
            Self::Fraction => "reflectance fraction",
            Self::Percent => "reflectance percent (normalized once)",
            Self::RelativeSpd => "relative SPD",
            Self::MatchingFunction => "three matching functions",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    name: String,
    sha: String,
    role: Role,
    unit: Unit,
    grid: [u16; 3],
    official: Option<Official>,
}
impl Receipt {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn sha256(&self) -> &str {
        &self.sha
    }
    pub fn role(&self) -> Role {
        self.role
    }
    pub fn unit(&self) -> Unit {
        self.unit
    }
    pub fn original_grid(&self) -> [u16; 3] {
        self.grid
    }
    pub fn official(&self) -> Option<Official> {
        self.official
    }
    pub fn description(&self) -> String {
        let verified = self.official.map_or(
            "User-supplied numerical table; not an independently verified CIE standard".into(),
            |s| {
                format!(
                    "Exact official CIE source bytes by metadata SHA256: {}; DOI {}; CC BY-SA 4.0",
                    s.label(),
                    s.doi()
                )
            },
        );
        format!(
            "{} — {}\n{}\n{}; original grid {}..{} nm / {} nm; calculation grid {}..{} nm / {} nm\nSHA256 {}",
            self.name,
            self.role.label(),
            verified,
            self.unit.label(),
            self.grid[0],
            self.grid[1],
            self.grid[2],
            FIRST_NM,
            LAST_NM,
            STEP_NM,
            self.sha
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    File,
    Oversize,
    Encoding,
    Header,
    WrongRole,
    Label,
    Grid,
    Numeric,
    Scope,
    IncompleteMethod,
    Method,
    Origin,
    Normalization,
    RmsPrecision,
}
impl Error {
    pub fn message(self) -> &'static str {
        match self {
            Self::File => "Choose a readable regular local CSV file.",
            Self::Oversize => "CSV exceeds the 128 KiB bounded import.",
            Self::Encoding => "Expected plain UTF-8 numeric CSV, not binary/spreadsheet/quoted metadata.",
            Self::Header => {
                "Use the exact declared column header and numeric values, or an exact hash-verified original official CIE CSV."
            }
            Self::WrongRole => "The official hash or declared columns identify a different table role.",
            Self::Label => "Enter a bounded nonempty source label without control characters.",
            Self::Grid => {
                "Expected complete ascending wavelength grid with exact 5 nm user samples (380–780), or the proven full original official grid. No gaps, duplicates or interpolation."
            }
            Self::Numeric => {
                "Values must be finite, nonnegative, in the declared bounded units. No missing data or arbitrary NaN/negative matching coefficients."
            }
            Self::Scope => {
                "Confirm opaque passive nonfluorescent, non-emissive scalar reflectance under the declared measurement setup."
            }
            Self::IncompleteMethod => {
                "Reflectance pair needs both declared geometry, backing, UV and a specific shared setup ID."
            }
            Self::Method => "Reflectance A/B measurement protocols differ; no implicit physical comparability.",
            Self::Origin => "Keep user-declared measured values and user-authored synthetic spectra separate.",
            Self::Normalization => {
                "No adequate positive overlap with the second matching function, or condition exceeded bounded numerical normalization range."
            }
            Self::RmsPrecision => crate::tr(
                "Positive reflectance differences have an RMS below representable nonzero numerical precision. No pair result admitted.",
            ),
        }
    }
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
/// Identify the exact bounded raw snapshot before a caller declares or
/// admits its scope. A digest is not a parsed spectral receipt, scientific
/// table admission, official-source authentication or calibration.
pub fn bounded_source_sha256(bytes: &[u8]) -> Result<String, Error> {
    if bytes.len() > MAX_BYTES {
        return Err(Error::Oversize);
    }
    Ok(hash(bytes))
}
pub fn read_file(path: &Path) -> Result<Vec<u8>, Error> {
    let initial = std::fs::metadata(path).map_err(|_| Error::File)?;
    if !initial.is_file() {
        return Err(Error::File);
    }
    if initial.len() > MAX_BYTES as u64 {
        return Err(Error::Oversize);
    }
    // Use existing safe rustix Unix owner with NONBLOCK so a substituted
    // FIFO cannot block between metadata and open. Verify the acquired fd.
    #[cfg(unix)]
    let f = File::from(
        rustix::fs::open(
            path,
            rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NONBLOCK | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        )
        .map_err(|_| Error::File)?,
    );
    #[cfg(not(unix))]
    let f = File::open(path).map_err(|_| Error::File)?;
    let m = f.metadata().map_err(|_| Error::File)?;
    if !m.is_file() {
        return Err(Error::File);
    }
    if m.len() > MAX_BYTES as u64 {
        return Err(Error::Oversize);
    }
    let mut b = Vec::with_capacity(m.len() as usize);
    f.take(MAX_BYTES as u64 + 1).read_to_end(&mut b).map_err(|_| Error::File)?;
    if b.len() > MAX_BYTES {
        return Err(Error::Oversize);
    }
    Ok(b)
}
fn label(s: &str) -> Result<String, Error> {
    if s.chars().any(char::is_control) {
        return Err(Error::Label);
    }
    let s = s.trim();
    if s.is_empty() || s.len() > 256 || s.chars().count() > 64 {
        return Err(Error::Label);
    }
    Ok(s.to_owned())
}
type Row = (u16, Triple);
struct Table {
    receipt: Receipt,
    values: [Triple; N],
}
fn parse(name: &str, bytes: &[u8], role: Role) -> Result<Table, Error> {
    let name = label(name)?;
    if bytes.len() > MAX_BYTES {
        return Err(Error::Oversize);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Error::Encoding)?;
    let sha = hash(bytes);
    let official = Official::ALL.into_iter().find(|o| o.sha256() == sha);
    let mut lines = text.lines();
    let unit = if let Some(o) = official {
        if o.role() != role {
            return Err(Error::WrongRole);
        }
        if role == Role::Observer { Unit::MatchingFunction } else { Unit::RelativeSpd }
    } else {
        let h = lines.next().ok_or(Error::Header)?;
        let (r, u) = match h {
            "wavelength_nm,reflectance_fraction" => (Role::Reflectance, Unit::Fraction),
            "wavelength_nm,reflectance_percent" => (Role::Reflectance, Unit::Percent),
            "wavelength_nm,relative_spd" => (Role::Illuminant, Unit::RelativeSpd),
            "wavelength_nm,x_bar,y_bar,z_bar" => (Role::Observer, Unit::MatchingFunction),
            _ => return Err(Error::Header),
        };
        if r != role {
            return Err(Error::WrongRole);
        }
        u
    };
    let columns = if role == Role::Observer { 3 } else { 1 };
    let mut rows = Vec::<Row>::with_capacity(if official.is_some() { 531 } else { N });
    for line in lines {
        if line.len() > 384 || rows.len() >= 600 {
            return Err(Error::Grid);
        }
        let mut cells = line.split(',');
        let nm = cells.next().and_then(|v| v.trim().parse::<u16>().ok()).ok_or(Error::Grid)?;
        let mut v = [0.0; 3];
        for (j, output) in v.iter_mut().take(columns).enumerate() {
            let cell = cells.next().ok_or(Error::Header)?.trim();
            // Metadata explicitly gives 1964 z_bar last 559 nm (NaN beyond
            // it e.g. 579). Only exact official bytes are eligible for this
            // documented zero outside function support, never user spectra.
            let absent_tail = official == Some(Official::Cie1964) && j == 2 && nm >= 560;
            let x = if absent_tail && cell == "NaN" { 0.0 } else { cell.parse::<f64>().map_err(|_| Error::Numeric)? };
            let bound = match unit {
                Unit::Fraction => 1.0,
                Unit::Percent => 100.0,
                Unit::RelativeSpd => 1e12,
                Unit::MatchingFunction => 1e6,
            };
            if !x.is_finite() || !(0.0..=bound).contains(&x) || (absent_tail && x != 0.0) {
                return Err(Error::Numeric);
            }
            let value = if unit == Unit::Percent { x / 100.0 } else { x };
            // Parsing or percent conversion can round a nonzero sample
            // to zero, even allowing a tiny negative through as -0.0.
            // Only significand digits matter for an explicitly zero token.
            if value == 0.0 && cell.bytes().take_while(|&b| b != b'e' && b != b'E').any(|b| matches!(b, b'1'..=b'9')) {
                return Err(Error::Numeric);
            }
            *output = value;
        }
        if cells.next().is_some() {
            return Err(Error::Header);
        }
        rows.push((nm, v));
    }
    let first = rows.first().ok_or(Error::Grid)?.0;
    let last = rows.last().ok_or(Error::Grid)?.0;
    let step = rows.get(1).and_then(|r| r.0.checked_sub(first)).filter(|&v| v > 0).ok_or(Error::Grid)?;
    let grid = [first, last, step];
    if let Some(o) = official {
        if !o.grids().contains(&grid) {
            return Err(Error::Grid);
        }
    } else if grid != [FIRST_NM, LAST_NM, STEP_NM] {
        return Err(Error::Grid);
    }
    if rows.len() != usize::from(last.checked_sub(first).ok_or(Error::Grid)? / step) + 1
        || rows.iter().enumerate().any(|(i, (nm, _))| usize::from(*nm) != usize::from(first) + i * usize::from(step))
    {
        return Err(Error::Grid);
    }
    let mut values = [[0.0; 3]; N];
    for (output, nm) in values.iter_mut().zip(wavelengths()) {
        let offset = nm.checked_sub(first).ok_or(Error::Grid)?;
        if offset % step != 0 {
            return Err(Error::Grid);
        }
        let (actual, v) = *rows.get(usize::from(offset / step)).ok_or(Error::Grid)?;
        if actual != nm {
            return Err(Error::Grid);
        }
        *output = v;
    }
    if role != Role::Reflectance {
        // Each admitted function/illuminant needs some positive sample
        // on the actual computation grid. No inferred missing weights.
        if (0..columns).any(|j| !values.iter().any(|v| v.get(j).is_some_and(|&x| x > 0.0))) {
            return Err(Error::Numeric);
        }
    }
    Ok(Table { receipt: Receipt { name, sha, role, unit, grid, official }, values })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reflectance {
    receipt: Receipt,
    values: [f64; N],
    method: Method,
    origin: Origin,
}
impl Reflectance {
    pub fn from_csv(name: &str, bytes: &[u8], method: Method, origin: Origin, confirmed: bool) -> Result<Self, Error> {
        if !confirmed {
            return Err(Error::Scope);
        }
        let p = parse(name, bytes, Role::Reflectance)?;
        Ok(Self { receipt: p.receipt, values: p.values.map(|v| v[0]), method, origin })
    }
    pub fn receipt(&self) -> &Receipt {
        &self.receipt
    }
    pub fn values(&self) -> &[f64; N] {
        &self.values
    }
    pub fn method(&self) -> &Method {
        &self.method
    }
    pub fn origin(&self) -> Origin {
        self.origin
    }
    pub fn description(&self) -> String {
        format!("{}\n{}\n{}", self.receipt.description(), self.origin.label(), self.method.description())
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Illuminant {
    receipt: Receipt,
    values: [f64; N],
}
impl Illuminant {
    pub fn from_csv(name: &str, bytes: &[u8]) -> Result<Self, Error> {
        let p = parse(name, bytes, Role::Illuminant)?;
        Ok(Self { receipt: p.receipt, values: p.values.map(|v| v[0]) })
    }
    pub fn receipt(&self) -> &Receipt {
        &self.receipt
    }
    pub fn values(&self) -> &[f64; N] {
        &self.values
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Observer {
    receipt: Receipt,
    values: [Triple; N],
}
impl Observer {
    pub fn from_csv(name: &str, bytes: &[u8]) -> Result<Self, Error> {
        let p = parse(name, bytes, Role::Observer)?;
        Ok(Self { receipt: p.receipt, values: p.values })
    }
    pub fn receipt(&self) -> &Receipt {
        &self.receipt
    }
    pub fn values(&self) -> &[Triple; N] {
        &self.values
    }
    pub fn verified_cie(&self) -> Option<Official> {
        self.receipt.official.filter(|o| matches!(o, Official::Cie1931 | Official::Cie1964))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CieDifference {
    pub a_lab: Triple,
    pub b_lab: Triple,
    pub de00: f64,
    pub de76: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PairResult {
    pub white: Triple,
    pub a: Triple,
    pub b: Triple,
    /// Compensated sum of the signed sampled B−A band contributions.
    /// Not a subtraction of independently rounded absolute responses.
    pub delta: Triple,
    pub response_l2: f64,
    pub max_reflectance_delta: f64,
    pub rms_reflectance_delta: f64,
    pub cie: Option<CieDifference>,
}
/// Compact sampled numerical readout only. Keep ordinary fixed precision
/// and show truly nonzero values that would round to zero in scientific
/// notation. This is not an uncertainty or detectability threshold.
pub fn sampled_metric_text(value: f64, decimals: u8) -> String {
    displayed_rounded(value, usize::from(decimals.min(9)), false)
}
impl PairResult {
    pub fn description(self) -> String {
        let number = |v| sampled_metric_text(v, 9);
        let xyz = |v: Triple| v.map(number).join(", ");
        let mut out = format!(
            "Normalized three-channel white: {}\nA: {}\nB: {}\nB−A: {}\nResponse L2 {} (not a perceptual metric)\nReflectance max absolute difference {}, RMS {} (fractions)", // i18n: literal — canonical scientific receipt.
            xyz(self.white),
            xyz(self.a),
            xyz(self.b),
            xyz(self.delta),
            number(self.response_l2),
            number(self.max_reflectance_delta),
            number(self.rms_reflectance_delta)
        );
        if let Some(c) = self.cie {
            out.push_str(&format!("\nHash-verified CIE observer, sampled XYZ and common-white Lab: A {}; B {}; ΔE00 {}, ΔE76 {} (rounded numerical values, no universal perceptual tolerance)",xyz(c.a_lab),xyz(c.b_lab),sampled_metric_text(c.de00,6),sampled_metric_text(c.de76,6))); // i18n: literal — canonical scientific receipt.
        } else {
            out.push_str("\nNo standardized CIE Lab or ΔE00: observer not hash-verified CIE, or white unsuitable. Relative responses alone do not imply perceptual distance.");
        }
        out.push_str("\nB−A is integrated from signed band differences, not subtraction of rounded absolute A and B. Absolute responses and any CIE Lab/ΔE retain their separate numerical evaluation. Numerical readouts rounded for display; nonzero values that would disappear use scientific notation. Tiny residuals may reflect arithmetic roundoff, not instrument precision."); // i18n: literal — canonical scientific receipt.
        out
    }
}
pub fn compare_pair(
    a: &Reflectance,
    b: &Reflectance,
    light: &Illuminant,
    observer: &Observer,
) -> Result<PairResult, Error> {
    if a.origin != b.origin {
        return Err(Error::Origin);
    }
    if !a.method.complete() || !b.method.complete() {
        return Err(Error::IncompleteMethod);
    }
    if a.method != b.method {
        return Err(Error::Method);
    }
    compare_values(a.values(), b.values(), light, observer)
}

// The same Neumaier compensated accumulator for ordinary signed pair
// integration and wavelength attribution (doi:10.1002/zamm.19740540106).
#[derive(Clone, Copy, Debug, Default)]
struct CompensatedSum {
    value: f64,
    correction: f64,
}
impl CompensatedSum {
    fn push(&mut self, x: f64) {
        let next = self.value + x;
        self.correction += if self.value.abs() >= x.abs() { (self.value - next) + x } else { (x - next) + self.value };
        self.value = next;
    }
    fn total(self) -> f64 {
        self.value + self.correction
    }
}
// The identical source-weight producer serves both ordinary pair integration
// and signed mismatch attribution. Raw weights and positive diffuser sums
// retain the original arithmetic and wavelength/component ordering.
struct Weighting {
    raw: [[f64; 3]; N],
    sums: Triple,
    k: f64,
    lmax: f64,
}
impl Weighting {
    fn normalized_row(&self, raw: &Triple) -> Triple {
        raw.map(|x| x * self.k)
    }
}
fn weighting(light: &Illuminant, observer: &Observer) -> Result<Weighting, Error> {
    // Renormalize positive relative SPD and all observer channels by common
    // maxima only to keep arithmetic bounded. Both global scales cancel in k.
    // Equal 5 nm grid spacing also cancels in the perfect-diffuser normalization.
    let lmax = light.values.iter().copied().fold(0.0_f64, f64::max);
    let cmax = observer.values.iter().flatten().copied().fold(0.0_f64, f64::max);
    if !(lmax > 0.0 && cmax > 0.0) {
        return Err(Error::Normalization);
    }
    let mut raw = [[0.0; 3]; N];
    let mut w = [0.0; 3];
    for ((row, &value), functions) in raw.iter_mut().zip(light.values()).zip(observer.values()) {
        let s = value / lmax;
        for ((value, sum), &c) in row.iter_mut().zip(&mut w).zip(functions) {
            let weight = s * (c / cmax);
            *value = weight;
            *sum += weight;
        }
    }
    let [_, y, _] = w;
    if !y.is_finite() || y < 1e-12 {
        return Err(Error::Normalization);
    }
    let k = 100.0 / y;
    Ok(Weighting { raw, sums: w, k, lmax })
}

/// Private identical integration path for admitted reflectance pairs and
/// the bounded holdout reconstruction of one admitted reflectance record.
fn compare_values(a: &[f64; N], b: &[f64; N], light: &Illuminant, observer: &Observer) -> Result<PairResult, Error> {
    let table = weighting(light, observer)?;
    let mut ra = [0.0; 3];
    let mut rb = [0.0; 3];
    let mut signed = [CompensatedSum::default(); 3];
    let mut max_delta = 0.0_f64;
    let mut sum_sq = 0.0;
    for ((row, &a), &b) in table.raw.iter().zip(a).zip(b) {
        let d = b - a;
        let normalized = table.normalized_row(row);
        for (((ra, rb), signed), (&weight, normalized)) in
            ra.iter_mut().zip(&mut rb).zip(&mut signed).zip(row.iter().zip(normalized))
        {
            // Leave absolute white and object responses in their existing
            // order. Only their independently computed difference changes.
            *ra += weight * a;
            *rb += weight * b;
            signed.push(d * normalized);
        }
        max_delta = max_delta.max(d.abs());
        sum_sq += d * d;
    }
    let mean_sq = sum_sq / N as f64;
    let rms = if max_delta == 0.0 || mean_sq.is_normal() {
        // Preserve the incumbent ordinary path bit-for-bit, including
        // true identical spectra.
        mean_sq.sqrt()
    } else {
        // Each ratio is in [-1,1], with at least one magnitude 1.
        // Dividing before squaring avoids a subnormal/zero square of a
        // real, already representable reflectance difference.
        let scaled: f64 = a.iter().zip(b).map(|(&a, &b)| ((a - b) / max_delta).powi(2)).sum();
        max_delta * (scaled / N as f64).sqrt()
    };
    let k = table.k;
    let mut white = table.sums.map(|n| n * k);
    white[1] = 100.0;
    let a = ra.map(|n| n * k);
    let b = rb.map(|n| n * k);
    if !white.into_iter().chain(a).chain(b).all(|n| n.is_finite() && (0.0..=1e9).contains(&n)) {
        return Err(Error::Normalization);
    }
    let delta = signed.map(CompensatedSum::total);
    if !delta.into_iter().all(f64::is_finite) {
        return Err(Error::Normalization);
    }
    let l2 = delta[0].hypot(delta[1].hypot(delta[2]));
    let cie = if observer.verified_cie().is_some() && white.iter().all(|v| *v > 1e-9) {
        let (a_lab, b_lab) = (xyz_lab(a, white), xyz_lab(b, white));
        let de00 = delta_e00(a_lab, b_lab);
        let de76 = (a_lab[0] - b_lab[0]).hypot((a_lab[1] - b_lab[1]).hypot(a_lab[2] - b_lab[2]));
        if !de00.is_finite() || !de76.is_finite() {
            return Err(Error::Normalization);
        }
        Some(CieDifference { a_lab, b_lab, de00, de76 })
    } else {
        None
    };
    if max_delta > 0.0 && rms == 0.0 {
        // A real RMS can itself round to zero after division by sqrt(N).
        // Keep existing normalization/observer refusal precedence.
        return Err(Error::RmsPrecision);
    }
    Ok(PairResult {
        white,
        a,
        b,
        delta,
        response_l2: l2,
        max_reflectance_delta: max_delta,
        rms_reflectance_delta: rms,
        cie,
    })
}

/// An independent appearance calculation on the exact sampled XYZ/white of
/// two admitted passive samples under a hash-verified CIE 1931 2° observer.
/// Other observers retain their existing numerical colorimetry only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpectralAppearanceError {
    Observer,
    Conditions,
    Pair(Error),
    Domain,
}
impl SpectralAppearanceError {
    pub fn message(self) -> &'static str {
        match self {
            Self::Observer => {
                "CAM16 requires the exact hash-verified original CIE 1931 2° observer. CIE 1964 10° and user matching functions are not admitted."
            }
            Self::Conditions => "CAM16 needs valid explicitly chosen LA, Yb and surround conditions.",
            Self::Pair(e) => e.message(),
            Self::Domain => {
                "CAM16 is unavailable for these sampled XYZ and reference white in its supported numerical domain. The spectral colorimetry remains separate."
            }
        }
    }
}
fn require_cie1931(verified: Option<Official>) -> Result<(), SpectralAppearanceError> {
    if verified == Some(Official::Cie1931) { Ok(()) } else { Err(SpectralAppearanceError::Observer) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpectralAppearancePair {
    pub white: Triple,
    pub a_xyz: Triple,
    pub b_xyz: Triple,
    pub a: Appearance,
    pub b: Appearance,
    pub conditions: ViewingConditions,
}
impl SpectralAppearancePair {
    /// Compact human-facing report; keep the existing rounded viewing
    /// labels and derived presentation.
    pub fn description(self) -> String {
        self.describe(false)
    }

    /// Transfer the declared viewing hypotheses without losing their
    /// stored f64 identity. Derived model results remain rounded, and
    /// exact input representation is not measurement precision.
    pub fn receipt(self) -> String {
        self.describe(true)
    }

    fn describe(self, exact_conditions: bool) -> String {
        let condition = |v: f64| {
            if exact_conditions { v.to_string() } else { format!("{v:.3}") }
        };
        let precision = if exact_conditions {
            "Declared LA and Yb retain the exact stored numerical hypotheses, not measured precision. Derived values rounded for display" // i18n: literal — canonical scientific receipt.
        } else {
            "Rounded for display" // i18n: literal — existing canonical numerical label.
        };
        let xyz = |v: Triple| v.map(|n| displayed_rounded(n, 9, false)).join(", ");
        let value = |v| displayed_rounded(v, 6, false);
        let signed = |v| displayed_rounded(v, 6, true);
        let correlate = |v: Appearance| {
            let h = v.h.map_or_else(|| "undefined".to_owned(), |h| format!("{h:.6}°"));
            format!("J {}; C {}; h {}; Q {}; M {}; s {}", value(v.j), value(v.c), h, value(v.q), value(v.m), value(v.s))
        };
        let h = match (self.a.h, self.b.h) {
            (Some(a), Some(b)) => format!("{:+.6}°", (b - a + 180.0).rem_euclid(360.0) - 180.0),
            _ => "undefined".to_owned(),
        };
        format!(
            "CAM16 model · exact CIE 1931 observer · sampled white: {} (Y=100)\nHypothetical LA {} cd/m²; Yb {}; {:?} surround; full illuminant discount {}\nA XYZ: {}\nA: {}\nB XYZ: {}\nB: {}\nB−A: ΔJ {}; ΔC {}; shortest h angle {}; ΔQ {}; ΔM {}; Δs {}\nRelated-color model correlates; not display calibration, spectral reconstruction or a universal appearance difference. {precision}; nonzero magnitude values that would round to zero use scientific notation, not a visibility threshold.", // i18n: literal — canonical scientific receipt.
            xyz(self.white),
            condition(self.conditions.adapting_luminance),
            condition(self.conditions.background_luminance),
            self.conditions.surround,
            self.conditions.discount_illuminant,
            xyz(self.a_xyz),
            correlate(self.a),
            xyz(self.b_xyz),
            correlate(self.b),
            signed(self.b.j - self.a.j),
            signed(self.b.c - self.a.c),
            h,
            signed(self.b.q - self.a.q),
            signed(self.b.m - self.a.m),
            signed(self.b.s - self.a.s)
        )
    }
}

/// Reuse the admitted spectral-pair integration and its actual normalized
/// diffuser white. Do not accept the public numerical PairResult as an
/// input: it can be edited or originate from a non-1931 observer. The
/// immutable typed tables prove the matching observer/protocol here.
pub fn compare_appearance(
    a: &Reflectance,
    b: &Reflectance,
    light: &Illuminant,
    observer: &Observer,
    conditions: ViewingConditions,
) -> Result<SpectralAppearancePair, SpectralAppearanceError> {
    require_cie1931(observer.verified_cie())?;
    if !conditions.valid() {
        return Err(SpectralAppearanceError::Conditions);
    }
    let pair = compare_pair(a, b, light, observer).map_err(SpectralAppearanceError::Pair)?;
    let a = appearance_sampled_cie1931(pair.a, pair.white, conditions).ok_or(SpectralAppearanceError::Domain)?;
    let b = appearance_sampled_cie1931(pair.b, pair.white, conditions).ok_or(SpectralAppearanceError::Domain)?;
    Ok(SpectralAppearancePair { white: pair.white, a_xyz: pair.a, b_xyz: pair.b, a, b, conditions })
}

#[cfg(test)]
mod tests {
    use super::super::measurement::{Backing, Geometry, Uv};
    use super::*;
    fn scalar(header: &str, values: [f64; N]) -> Vec<u8> {
        let mut t = format!("{header}\n");
        for (nm, v) in wavelengths().into_iter().zip(values) {
            t.push_str(&format!("{nm},{v}\n"))
        }
        t.into_bytes()
    }
    fn functions(values: [Triple; N]) -> Vec<u8> {
        let mut t = "wavelength_nm,x_bar,y_bar,z_bar\n".to_string();
        for (nm, [a, b, c]) in wavelengths().into_iter().zip(values) {
            t.push_str(&format!("{nm},{a},{b},{c}\n"))
        }
        t.into_bytes()
    }
    fn method() -> Method {
        Method::new(
            Geometry::FortyFive0,
            Backing::Opaque,
            Uv::Controlled,
            "synthetic numerical protocol, not instrument",
        )
        .unwrap()
    }
    fn rho(values: [f64; N]) -> Reflectance {
        Reflectance::from_csv(
            "Original numerical fixture",
            &scalar("wavelength_nm,reflectance_fraction", values),
            method(),
            Origin::Synthetic,
            true,
        )
        .unwrap()
    }
    fn close(v: Triple, w: Triple) {
        for (a, b) in v.into_iter().zip(w) {
            assert!((a - b).abs() < 1e-12, "{a} vs {b}");
        }
    }
    fn toy() -> Observer {
        // Original mathematical fixture, NOT a standard or actual human
        // observer. 4 bins have independently authored 3-channel weights.
        let mut f = [[0.0; 3]; N];
        f[0] = [1.0, 0.0, 0.0];
        f[1] = [0.0, 1.0, 0.0];
        f[2] = [0.0, 0.0, 1.0];
        f[3] = [1.0; 3];
        Observer::from_csv("Three-channel synthetic fixture", &functions(f)).unwrap()
    }
    fn lamp(v: [f64; N]) -> Illuminant {
        Illuminant::from_csv("Synthetic relative weights", &scalar("wavelength_nm,relative_spd", v)).unwrap()
    }
    #[test]
    fn spectral_appearance_unverified_functions_and_1964_gate_refuse() {
        assert_eq!(require_cie1931(Some(Official::Cie1964)), Err(SpectralAppearanceError::Observer));
        assert_eq!(require_cie1931(None), Err(SpectralAppearanceError::Observer));
        assert_eq!(require_cie1931(Some(Official::Cie1931)), Ok(()));
        let f = Observer::from_csv("CIE 1931 2° claimed name only", &functions(*toy().values())).unwrap();
        let a = rho([0.5; N]);
        let light = lamp([1.0; N]);
        assert_eq!(
            compare_appearance(&a, &a, &light, &f, ViewingConditions::default()),
            Err(SpectralAppearanceError::Observer)
        );
        // Original generic numerical comparison remains available and unchanged.
        let numeric = compare_pair(&a, &a, &light, &f).unwrap();
        assert_eq!(numeric.response_l2, 0.0);
        assert!(numeric.cie.is_none());
    }

    fn external_fixture(var: &str) -> Vec<u8> {
        let path = std::env::var_os(var)
            .unwrap_or_else(|| panic!("Set {var} to the exact original official locally supplied CIE CSV"));
        read_file(Path::new(&path)).expect("bounded official fixture")
    }

    fn close_receipt(got: &[f64], want: &[f64]) {
        assert_eq!(got.len(), want.len());
        for (&g, &w) in got.iter().zip(want) {
            assert!((g - w).abs() < 1e-8, "{g} vs {w}")
        }
    }

    #[test]
    fn spectral_appearance_receipt_preserves_nonzero_near_black_magnitudes_and_ordinary_display() {
        // Direct forward-model formatting fixture, not an admitted source
        // or a claim of verified observer bytes. The existing real typed
        // CIE fixture separately exercises compare_appearance and its report.
        let p = ViewingConditions::default();
        let w = [95.05, 100., 108.88];
        let a_xyz = [0.; 3];
        let b_xyz = [1e-300, 2e-300, 3e-300];
        let a = appearance_sampled_cie1931(a_xyz, w, p).unwrap();
        let b = appearance_sampled_cie1931(b_xyz, w, p).unwrap();
        let pair = SpectralAppearancePair { white: w, a_xyz, b_xyz, a, b, conditions: p };
        let text = pair.description();
        assert!(text.contains("A XYZ: 0.000000000, 0.000000000, 0.000000000"));
        assert!(text.contains("A: J 0.000000; C 0.000000; h undefined; Q 0.000000; M 0.000000; s 0.000000"));
        assert!(text.contains("B XYZ: 1.000000000e-300, 2.000000000e-300, 3.000000000e-300"));
        assert!(text.contains(
            "B: J 3.109212e-167; C 4.138115e-195; h 194.593317°; Q 1.210235e-82; M 3.763268e-195; s 5.576319e-55"
        ));
        assert!(text.contains("B−A: ΔJ +3.109212e-167; ΔC +4.138115e-195; shortest h angle undefined; ΔQ +1.210235e-82; ΔM +3.763268e-195; Δs +5.576319e-55"));
        assert!(text.contains("not a visibility threshold"));
        let reversed = SpectralAppearancePair { a_xyz: b_xyz, b_xyz: a_xyz, a: b, b: a, ..pair }.description();
        assert!(reversed.contains("ΔJ -3.109212e-167; ΔC -4.138115e-195; shortest h angle undefined"));
        assert!(reversed.contains("ΔQ -1.210235e-82; ΔM -3.763268e-195; Δs -5.576319e-55"));
        let ordinary_xyz = [19.01, 20., 21.78];
        let ordinary = appearance_sampled_cie1931(ordinary_xyz, w, p).unwrap();
        let ordinary_pair = SpectralAppearancePair { b_xyz: ordinary_xyz, b: ordinary, ..pair };
        let text = ordinary_pair.description();
        assert!(text.contains("B XYZ: 19.010000000, 20.000000000, 21.780000000"));
        assert!(text.contains(&format!(
            "B: J {:.6}; C {:.6}; h {:.6}°; Q {:.6}; M {:.6}; s {:.6}",
            ordinary.j,
            ordinary.c,
            ordinary.h.unwrap(),
            ordinary.q,
            ordinary.m,
            ordinary.s
        )));
        assert_eq!(pair.b, appearance_sampled_cie1931(b_xyz, w, p).unwrap());
        eprintln!("NATIVE SPECTRAL CAM16 NONZERO MAGNITUDE RECEIPT EXECUTED");
    }

    #[test]
    fn spectral_appearance_declared_viewing_inputs_roundtrip_separate_from_rounded_description() {
        // Direct forward-model formatting witness, not an admitted or
        // fabricated official observer. The existing exact-source and
        // native clipboard tests exercise the real typed spectral route.
        let white = [95.05, 100., 108.88];
        let a_xyz = [19.01, 20., 21.78];
        let b_xyz = [21.2, 22., 24.1];
        let parse = |line: &str, p: ViewingConditions| {
            let tail = line.strip_prefix("Hypothetical LA ").unwrap();
            let (la, tail) = tail.split_once(" cd/m²; Yb ").unwrap();
            let (yb, tail) = tail.split_once("; ").unwrap();
            assert_eq!(la.parse::<f64>().unwrap().to_bits(), p.adapting_luminance.to_bits());
            assert_eq!(yb.parse::<f64>().unwrap().to_bits(), p.background_luminance.to_bits());
            assert_eq!(tail, format!("{:?} surround; full illuminant discount {}", p.surround, p.discount_illuminant));
        };
        let mut human = vec![];
        let mut exact = vec![];
        for (la, yb) in [
            (64.0001, 20.0001),
            (64.0002, 20.0002),
            (f64::from_bits(64_f64.to_bits() + 1), f64::from_bits(20_f64.to_bits() + 1)),
        ] {
            let p = ViewingConditions {
                adapting_luminance: la,
                background_luminance: yb,
                surround: crate::viewing_conditions::Surround::Dim,
                discount_illuminant: true,
            };
            assert!(p.valid());
            let a = appearance_sampled_cie1931(a_xyz, white, p).unwrap();
            let b = appearance_sampled_cie1931(b_xyz, white, p).unwrap();
            let pair = SpectralAppearancePair { white, a_xyz, b_xyz, a, b, conditions: p };
            let display = pair.description();
            let receipt = pair.receipt();
            let display_lines: Vec<_> = display.lines().collect();
            let receipt_lines: Vec<_> = receipt.lines().collect();
            assert_eq!(
                display_lines[1],
                "Hypothetical LA 64.000 cd/m²; Yb 20.000; Dim surround; full illuminant discount true"
            );
            // The model's XYZ and signed/unsigned derived correlates are
            // deliberately still the existing precise/rounded display.
            assert_eq!(&receipt_lines[2..7], &display_lines[2..7]);
            parse(receipt_lines[1], p);
            human.push(display_lines[1].to_owned());
            exact.push(receipt_lines[1].to_owned());
            assert!(receipt.contains("not measured precision"));
            assert!(receipt.contains("not a visibility threshold"));
            assert_eq!(pair.a, appearance_sampled_cie1931(a_xyz, white, p).unwrap());
            assert_eq!(pair.b, appearance_sampled_cie1931(b_xyz, white, p).unwrap());
        }
        assert!(human.windows(2).all(|w| w[0] == w[1]));
        assert!(exact.windows(2).all(|w| w[0] != w[1]));
        eprintln!("NATIVE SPECTRAL CAM16 DECLARED VIEWING INPUT ROUND-TRIP AND ROUNDED MODEL DISPLAY EXECUTED");
    }

    fn correlates(a: Appearance) -> [f64; 6] {
        [a.j, a.c, a.h.expect("defined hue"), a.q, a.m, a.s]
    }

    // No distributed copy or manufactured observer receipt: this positive
    // test explicitly requires the exact official bytes already recognized
    // by the ordinary importer. An explicit gate, never a silent success.
    #[test]
    #[ignore = "Requires exact external CIE 1931 and D65 CSV inputs; see spectral-pair documentation"]
    fn spectral_appearance_verified_cie1931_d65_and_alternate_spd() {
        let observer =
            Observer::from_csv("CIE 1931 official fixture", &external_fixture("MENRVA_TEST_CIE1931_CSV")).unwrap();
        let d65 = Illuminant::from_csv("D65 official fixture", &external_fixture("MENRVA_TEST_D65_CSV")).unwrap();
        assert_eq!(observer.verified_cie(), Some(Official::Cie1931));
        assert_eq!(d65.receipt().official(), Some(Official::D65));
        let a = rho(std::array::from_fn(|i| 0.15 + 0.6 * (i as f64) / (N - 1) as f64));
        let b = rho(std::array::from_fn(|i| 0.7 - 0.5 * (i as f64) / (N - 1) as f64));
        let alt_values = std::array::from_fn(|i| 1.0 + 3.0 * (i as f64) / (N - 1) as f64);
        let alt = lamp(alt_values);
        let p = ViewingConditions::default();
        let first = compare_appearance(&a, &b, &d65, &observer, p).unwrap();
        let second = compare_appearance(&a, &b, &alt, &observer, p).unwrap();
        let numeric = compare_pair(&a, &b, &d65, &observer).unwrap();
        assert_eq!((first.white, first.a_xyz, first.b_xyz), (numeric.white, numeric.a, numeric.b));
        let numeric = compare_pair(&a, &b, &alt, &observer).unwrap();
        assert_eq!((second.white, second.a_xyz, second.b_xyz), (numeric.white, numeric.a, numeric.b));
        // Independent double-precision CIE integration and CAM16 (published
        // example vectors checked first); original synthetic ramp reflectances.
        close_receipt(&first.white, &[95.042966940215, 100.0, 108.880054702975]);
        close_receipt(&first.a_xyz, &[40.882041951627, 41.516756212653, 28.679895380308]);
        close_receipt(&first.b_xyz, &[44.342079432655, 47.902703156123, 65.926132313031]);
        close_receipt(
            &correlates(first.a),
            &[62.232482644342, 17.102310806251, 74.214180280258, 171.219419493517, 15.553111801720, 30.139228895365],
        );
        close_receipt(
            &correlates(first.b),
            &[66.772548984215, 18.699295379917, 243.205527850303, 177.354999180752, 17.005434818254, 30.965076209761],
        );
        close_receipt(&second.white, &[103.692947014232, 100.0, 66.159334202468]);
        close_receipt(&second.a_xyz, &[47.328992253555, 42.869687699149, 17.554285837717]);
        close_receipt(&second.b_xyz, &[46.105854408779, 46.775260250709, 39.952879185606]);
        close_receipt(
            &correlates(second.a),
            &[63.382570499328, 19.299303240614, 69.011686153504, 172.888683533367, 17.551091451738, 31.861688025115],
        );
        close_receipt(
            &correlates(second.b),
            &[65.852479302855, 17.466664742723, 240.084608981832, 176.225076813176, 15.884461031279, 30.022882565086],
        );
        let scaled = compare_appearance(&a, &b, &lamp(alt_values.map(|v| v * 7.0)), &observer, p).unwrap();
        close_receipt(&scaled.white, &second.white);
        close_receipt(&correlates(scaled.a), &correlates(second.a));
        close_receipt(&correlates(scaled.b), &correlates(second.b));
        assert_eq!(first, compare_appearance(&a, &b, &d65, &observer, p).unwrap());
        // Use the actual hash-verified spectral path, not a fabricated
        // observer. A scaled copy of the original ramp is a non-black
        // admitted synthetic stimulus, however small its response.
        let dark_ramp = rho(std::array::from_fn(|i| (0.15 + 0.6 * i as f64 / (N - 1) as f64) * 1e-300));
        let near_black = compare_appearance(&rho([0.; N]), &dark_ramp, &d65, &observer, p).unwrap();
        assert_eq!(near_black.a, Appearance { j: 0., c: 0., h: None, q: 0., m: 0., s: 0. });
        assert_eq!(near_black.white, first.white);
        for (actual, original) in near_black.b_xyz.into_iter().zip(first.a_xyz) {
            assert!((actual / (original * 1e-300) - 1.).abs() < 1e-12);
        }
        // Independent 250-digit CAM16 of the published fixture's actual
        // D65-white and XYZ, scaled down after spectral integration.
        let want = [
            1.7968844938546443e-166,
            6.291744475034967e-195,
            74.08627466494567,
            2.9094073886858082e-82,
            5.72181188592954e-195,
            4.43470278963792e-55,
        ];
        for (i, (actual, want)) in correlates(near_black.b).into_iter().zip(want).enumerate() {
            assert!(actual > 0. && (actual / want - 1.).abs() < 1e-9, "near-black correlate {i}");
        }
        // Real verified CIE observer and admitted dark ramp: source XYZ
        // and all five nonzero model magnitudes must survive the actual
        // receipt formatting, not only the underlying numeric assertion.
        let text = near_black.description();
        assert!(text.contains("B XYZ:"));
        for (value, precision) in near_black.b_xyz.into_iter().map(|v| (v, 9)).chain(
            [near_black.b.j, near_black.b.c, near_black.b.q, near_black.b.m, near_black.b.s]
                .into_iter()
                .map(|v| (v, 6)),
        ) {
            assert!(text.contains(&format!("{value:.precision$e}")));
        }
        assert!(text.contains("A: J 0.000000; C 0.000000; h undefined"));
        let endpoint = compare_appearance(
            &rho([0.0; N]),
            &rho([1.0; N]),
            &alt,
            &observer,
            ViewingConditions { discount_illuminant: true, ..p },
        )
        .unwrap();
        assert_eq!(endpoint.a, Appearance { j: 0.0, c: 0.0, h: None, q: 0.0, m: 0.0, s: 0.0 });
        close_receipt(&[endpoint.b.j], &[100.0]);
        assert_eq!(
            compare_appearance(&a, &b, &d65, &observer, ViewingConditions { adapting_luminance: 0.0, ..p }),
            Err(SpectralAppearanceError::Conditions)
        );
        let mut narrow = [0.0; N];
        narrow[N - 1] = 1.0;
        let red = lamp(narrow);
        // Zero white Z at this exact last band: sampled XYZ still reports
        // numeric values, but not a valid related-color CAM16 domain.
        assert_eq!(compare_pair(&a, &b, &red, &observer).unwrap().white[2], 0.0);
        assert_eq!(compare_appearance(&a, &b, &red, &observer, p), Err(SpectralAppearanceError::Domain));
        let other = Reflectance::from_csv(
            "Declared scope",
            &scalar("wavelength_nm,reflectance_fraction", [0.5; N]),
            method(),
            Origin::Declared,
            true,
        )
        .unwrap();
        assert_eq!(
            compare_appearance(&a, &other, &alt, &observer, p),
            Err(SpectralAppearanceError::Pair(Error::Origin))
        );
    }

    #[test]
    #[ignore = "Requires exact external CIE 1964 CSV; see spectral-pair documentation"]
    fn spectral_appearance_verified_cie1964_still_refuses() {
        let observer =
            Observer::from_csv("CIE 1964 official fixture", &external_fixture("MENRVA_TEST_CIE1964_CSV")).unwrap();
        assert_eq!(observer.verified_cie(), Some(Official::Cie1964));
        let a = rho([0.5; N]);
        let light = lamp([1.0; N]);
        assert!(compare_pair(&a, &a, &light, &observer).unwrap().cie.is_some());
        assert_eq!(
            compare_appearance(&a, &a, &light, &observer, ViewingConditions::default()),
            Err(SpectralAppearanceError::Observer)
        );
    }

    #[test]
    fn spectral_pair_scaled_rms_preserves_representable_residual_and_explicit_refusal() {
        let a = rho([0.0; N]);
        let observer = toy();
        let light = lamp([1.0; N]);
        let tiny = 1e-200_f64;
        let mut sparse = [0.; N];
        // Two real admitted samples outside the toy observer support.
        // The relative response legitimately matches, but spectral
        // reflectance RMS is 5*tiny/9, not zero.
        sparse[79] = 3. * tiny;
        sparse[80] = 4. * tiny;
        let b = rho(sparse);
        assert_eq!(*b.values(), sparse);
        assert_eq!(sparse[79].powi(2) + sparse[80].powi(2), 0.0, "former mean-square loss");
        let p = compare_pair(&a, &b, &light, &observer).unwrap();
        assert_eq!(p.response_l2, 0.0);
        assert_eq!(p.max_reflectance_delta, 4. * tiny);
        let expected = 5. * tiny / 9.;
        assert!((p.rms_reflectance_delta / expected - 1.).abs() < 2e-15);
        assert!(p.rms_reflectance_delta > 0. && p.cie.is_none());
        let text = p.description();
        assert!(text.contains("Reflectance max absolute difference 4.000000000e-200, RMS 5.555555556e-201"));
        assert!(text.contains("Response L2 0.000000000"));
        assert_eq!(
            compare_pair(&b, &a, &light, &observer).unwrap().rms_reflectance_delta.to_bits(),
            p.rms_reflectance_delta.to_bits()
        );
        assert_eq!(compare_pair(&a, &a, &light, &observer).unwrap().rms_reflectance_delta, 0.);

        // Normal small values with a subnormal mean square also avoid
        // its quantized square root. Dense all-band residuals are direct.
        let near = 1e-155_f64;
        assert!((near * near).is_subnormal());
        for value in [near, tiny] {
            let p = compare_pair(&a, &rho([value; N]), &light, &observer).unwrap();
            assert_eq!(p.rms_reflectance_delta.to_bits(), value.to_bits());
        }
        let min = f64::from_bits(1);
        let dense = rho([min; N]);
        assert_eq!(*dense.values(), [min; N]);
        assert_eq!(compare_pair(&a, &dense, &light, &observer).unwrap().rms_reflectance_delta.to_bits(), 1);
        let mut single = [0.; N];
        single[79] = min;
        let single = rho(single);
        assert_eq!(single.values()[79], min);
        assert_eq!(compare_pair(&a, &single, &light, &observer), Err(Error::RmsPrecision));
        // sqrt(count/81) crosses half of the smallest subnormal at
        // exactly 21 active bands; no arbitrary cutoff or floor.
        for count in [20usize, 21] {
            let mut bands = [0.; N];
            bands[..count].fill(min);
            let result = compare_pair(&a, &rho(bands), &light, &observer);
            if count == 20 {
                assert_eq!(result, Err(Error::RmsPrecision));
            } else {
                assert_eq!(result.unwrap().rms_reflectance_delta.to_bits(), 1);
            }
        }

        // Ordinary path is unchanged at its exact incumbent rounding.
        let mut ordinary = [0.; N];
        ordinary[79] = 0.3;
        ordinary[80] = 0.4;
        let previous = ((0.3_f64 * 0.3 + 0.4_f64 * 0.4) / N as f64).sqrt();
        let ordinary = compare_pair(&a, &rho(ordinary), &light, &observer).unwrap();
        assert_eq!(ordinary.rms_reflectance_delta.to_bits(), previous.to_bits());
        assert_eq!(sampled_metric_text(0., 9), "0.000000000");
        assert_eq!(sampled_metric_text(-0., 9), "0.000000000");
        eprintln!("NATIVE SPECTRAL REPRESENTABLE REFLECTANCE RMS AND TRUE UNDERFLOW REFUSAL EXECUTED");
    }

    #[test]
    fn spectral_holdout_scaled_rms_preserves_actual_phase_rank() {
        use grid_resolution::{SamplingGrid, study};
        let mut values = [0.; N];
        values[21] = 9e-200;
        let source = rho(values);
        let before = source.clone();
        let l = lamp([1.; N]);
        let o = toy();
        let grid = SamplingGrid::new(20, 0).unwrap();
        let result = study(&source, &l, &o, grid).unwrap();
        assert_eq!(result.comparison.response_l2, 0.);
        assert!((result.comparison.rms_reflectance_delta / 1e-200 - 1.).abs() < 2e-15);
        let worst = result.worst_rms().unwrap();
        // The phase retaining the narrow band linearly spreads it to
        // six neighbors. Their relative errors 3/4,1/2,1/4 on each
        // side have sum squares 7/4; all other phases omit one band.
        assert_eq!(worst.grid.phase_nm(), 5);
        assert!((worst.comparison.rms_reflectance_delta / (1e-200 * 1.75_f64.sqrt()) - 1.).abs() < 2e-15);
        assert_eq!(source, before);
        assert_eq!(result.worst_response().unwrap().grid.phase_nm(), 0, "response tie retained");
        eprintln!("NATIVE SPECTRAL HOLDOUT SMALL RMS ACTUAL PHASE RANK EXECUTED");
    }

    #[test]
    fn spectral_pair_signed_direct_response_survives_equal_rounded_absolute_integrals() {
        let a = rho([0.5; N]);
        let bump = 2_f64.powi(-50);
        let b = rho(std::array::from_fn(|i| if i >= 41 { 0.5 + bump } else { 0.5 }));
        let o = Observer::from_csv("Authored uniform weights", &functions([[1.; 3]; N])).unwrap();
        let l = lamp([1.; N]);
        let p = compare_pair(&a, &b, &l, &o).unwrap();
        assert_eq!(p.white, [100.; 3]);
        assert_eq!(p.a, [50.; 3]);
        assert_eq!(p.a, p.b, "absolute integration and its incumbent rounding are unchanged");
        assert_eq!(p.b[0] - p.a[0], 0.);
        let expected = 4.386066270124075e-14_f64;
        assert!(p.delta.iter().all(|v| (*v - expected).abs() <= 8e-30));
        assert!((p.response_l2 - 7.596889625219017e-14_f64).abs() <= 2e-29);
        assert!(p.cie.is_none());
        assert!(p.description().contains("B−A: 4.386066270e-14, 4.386066270e-14, 4.386066270e-14"));
        let reverse = compare_pair(&b, &a, &l, &o).unwrap();
        assert_eq!(reverse.delta, p.delta.map(|v| -v));
        assert_eq!(reverse.response_l2, p.response_l2);
        let equal = compare_pair(&a, &a, &l, &o).unwrap();
        assert_eq!(equal.delta.map(f64::to_bits), [0; 3]);
        assert_eq!(equal.response_l2.to_bits(), 0);
        // Differ only outside an actual admitted nonzero support.
        let dark_tail = lamp(std::array::from_fn(|i| if i < 41 { 1. } else { 0. }));
        let unseen = compare_pair(&a, &b, &dark_tail, &o).unwrap();
        assert_eq!(unseen.delta.map(f64::to_bits), [0; 3]);
        assert_eq!(unseen.response_l2.to_bits(), 0);
        assert!(unseen.rms_reflectance_delta > 0.);
        eprintln!(
            "SPECTRAL DIRECT SIGNED PAIR RESPONSE EXECUTED equal rounded absolutes tiny positive reverse and zero controls"
        );
    }
    #[test]
    fn spectral_pair_original_nullspace_pair_real_alternate_weights_diff_and_scale() {
        let mut rb = [0.5; N];
        rb[0] = 0.75;
        rb[1] = 0.75;
        rb[2] = 0.75;
        rb[3] = 0.25;
        let a = rho([0.5; N]);
        let b = rho(rb);
        assert_ne!(a.values(), b.values());
        let f = toy();
        let l = lamp([1.0; N]);
        let p = compare_pair(&a, &b, &l, &f).unwrap();
        // On this explicit mathematical system R_B−R_A=(1,1,1,−1)/4
        // is in the reference nullspace, NOT proof of physical pigments.
        close(p.white, [100.0; 3]);
        close(p.a, [50.0; 3]);
        close(p.b, [50.0; 3]);
        close(p.delta, [0.0; 3]);
        assert_eq!(p.response_l2, 0.0);
        assert_eq!(p.max_reflectance_delta, 0.25);
        assert!((p.rms_reflectance_delta - 1.0 / 18.0).abs() < 1e-12);
        assert!(p.cie.is_none() && p.description().contains("No standardized CIE Lab"));
        // Alternate SPD alone increases the common lobe weight. Same two
        // exact unchanged spectra, reference observer retained.
        let mut s = [1.0; N];
        s[3] = 2.0;
        let alt = lamp(s);
        let q = compare_pair(&a, &b, &alt, &f).unwrap();
        close(q.white, [100.0; 3]);
        close(q.a, [50.0; 3]);
        close(q.b, [125.0 / 3.0; 3]);
        close(q.delta, [-25.0 / 3.0; 3]);
        assert!((q.response_l2 - (25.0 / 3.0) * 3.0_f64.sqrt()).abs() < 1e-12);
        let scaled = lamp(s.map(|v| v * 7.0));
        let same = compare_pair(&a, &b, &scaled, &f).unwrap();
        close(q.a, same.a);
        close(q.b, same.b);
        // Observer only, reference illumination unchanged, change one lobe.
        let mut f2 = *f.values();
        f2[3][0] = 2.0;
        let changed = Observer::from_csv("Second synthetic weighting", &functions(f2)).unwrap();
        let q = compare_pair(&a, &b, &l, &changed).unwrap();
        close(q.white, [150.0, 100.0, 100.0]);
        close(q.a, [75.0, 50.0, 50.0]);
        close(q.b, [62.5, 50.0, 50.0]);
        assert_eq!(q.delta, [-12.5, 0.0, 0.0]);
        assert!(q.cie.is_none());
        let same = compare_pair(&a, &b, &l, &f).unwrap();
        assert_eq!(same, p);
        let identical = compare_pair(&b, &b, &alt, &changed).unwrap();
        assert_eq!(identical.response_l2, 0.0);
        assert_eq!(identical.rms_reflectance_delta, 0.0);
        // Relative perfect diffuser endpoints and flat neutral scaling.
        close(compare_pair(&rho([0.0; N]), &rho([1.0; N]), &l, &f).unwrap().b, [100.0; 3]);
        close(compare_pair(&rho([0.0; N]), &rho([1.0; N]), &alt, &changed).unwrap().a, [0.0; 3]);
        let neutral = compare_pair(&rho([0.25; N]), &rho([1.0; N]), &alt, &changed).unwrap();
        close(neutral.a, neutral.white.map(|v| v * 0.25));
        close(neutral.b, neutral.white);
        // SPD positive only where toy second channel is zero: fail closed.
        let mut bad = [0.0; N];
        bad[0] = 1.0;
        assert_eq!(compare_pair(&a, &b, &lamp(bad), &f), Err(Error::Normalization));
    }

    #[test]
    fn spectral_csv_refuses_nonzero_samples_lost_on_import() {
        let table = |unit: &str, value: &str| {
            let text = String::from_utf8(scalar(&format!("wavelength_nm,{unit}"), [1.0; N])).unwrap();
            text.replacen("380,1\n", &format!("380,{value}\n"), 1)
        };
        let sample = |unit: &str, value: &str| {
            Reflectance::from_csv("A", table(unit, value).as_bytes(), method(), Origin::Synthetic, true)
        };
        for value in ["1e-400", "-1e-400"] {
            assert_eq!(sample("reflectance_fraction", value), Err(Error::Numeric));
        }
        assert_eq!(sample("reflectance_percent", "5e-324"), Err(Error::Numeric));
        assert_eq!(sample("reflectance_fraction", "5e-324").unwrap().values()[0].to_bits(), 1);
        assert_eq!(sample("reflectance_percent", "5e-322").unwrap().values()[0].to_bits(), 1);
        assert_eq!(sample("reflectance_percent", "-0.0E-400").unwrap().values()[0], 0.);
        let light = table("relative_spd", "1e-400");
        assert_eq!(Illuminant::from_csv("Light", light.as_bytes()), Err(Error::Numeric));
        let functions = String::from_utf8(functions([[1.; 3]; N])).unwrap();
        let bad = functions.replacen("380,1,1,1", "380,1,1,-1e-400", 1);
        assert_eq!(Observer::from_csv("Observer", bad.as_bytes()), Err(Error::Numeric));
    }

    #[test]
    fn spectral_pair_strict_roles_units_original_grid_and_user_claim_not_verified_cie() {
        let fraction = scalar("wavelength_nm,reflectance_fraction", [0.25; N]);
        let percent = scalar("wavelength_nm,reflectance_percent", [25.0; N]);
        let a = Reflectance::from_csv("A fraction", &fraction, method(), Origin::Synthetic, true).unwrap();
        let b = Reflectance::from_csv("A percentage", &percent, method(), Origin::Synthetic, true).unwrap();
        assert_eq!(a.values(), b.values());
        assert_ne!(a.receipt().sha256(), b.receipt().sha256());
        assert_eq!(a.receipt().sha256(), hash(&fraction));
        assert_eq!(b.receipt().unit(), Unit::Percent);
        assert_eq!(a.receipt().original_grid(), [380, 780, 5]);
        assert_eq!(compare_pair(&a, &b, &lamp([1.0; N]), &toy()).unwrap().response_l2, 0.0);
        assert_eq!(Illuminant::from_csv("Wrong role", &fraction), Err(Error::WrongRole));
        assert_eq!(Observer::from_csv("Wrong role", &fraction), Err(Error::WrongRole));
        assert_eq!(
            Reflectance::from_csv("Not confirmed", &fraction, method(), Origin::Synthetic, false),
            Err(Error::Scope)
        );
        for text in [
            String::from_utf8(fraction.clone()).unwrap().replace("385,0.25", "380,0.25"),
            String::from_utf8(fraction.clone()).unwrap().replace("385,0.25\n", ""),
            String::from_utf8(fraction.clone()).unwrap().replace("385,0.25", "386,0.25"),
            String::from_utf8(fraction.clone()).unwrap().replace("385,0.25", "385,NaN"),
            String::from_utf8(fraction.clone()).unwrap().replace("385,0.25", "385,-0.01"),
            String::from_utf8(fraction.clone()).unwrap().replace("385,0.25", "385,1.01"),
            String::from_utf8(fraction.clone()).unwrap().replace("385,0.25", "385,0.25,8"),
            String::from_utf8(fraction.clone()).unwrap().replace("reflectance_fraction", "R"),
        ] {
            assert!(Reflectance::from_csv("Malformed", text.as_bytes(), method(), Origin::Synthetic, true).is_err());
        }
        assert_eq!(Observer::from_csv("Bad UTF8", &[0xff]), Err(Error::Encoding));
        assert_eq!(Illuminant::from_csv("Huge", &vec![b'x'; MAX_BYTES + 1]), Err(Error::Oversize));
        assert!(Illuminant::from_csv("Zero", &scalar("wavelength_nm,relative_spd", [0.0; N])).is_err());
        let mut f = *toy().values();
        f[3][0] = -1.0;
        assert!(Observer::from_csv("negative", &functions(f)).is_err());
        // Names, even a full official name, cannot turn arbitrary functions
        // into the true CIE standard or enable standardized Lab differences.
        let claimed = Observer::from_csv(Official::Cie1931.label(), &functions(*toy().values())).unwrap();
        assert!(
            claimed.verified_cie().is_none()
                && claimed.receipt().description().contains("not an independently verified CIE")
        );
        assert!(compare_pair(&a, &b, &lamp([1.0; N]), &claimed).unwrap().cie.is_none());
        let mut raw = String::from_utf8(functions(*toy().values())).unwrap();
        raw = raw.replace("wavelength_nm,x_bar,y_bar,z_bar\n", "");
        assert_eq!(Observer::from_csv("Unverified headerless original claim", raw.as_bytes()), Err(Error::Header));
        let official = Official::ALL;
        assert_eq!(official.len(), 6);
        assert!(official.iter().all(|o| o.sha256().len() == 64));
        for (i, o) in official.iter().enumerate() {
            assert!(!official[..i].iter().any(|p| p.sha256() == o.sha256()));
        }
    }
    #[test]
    fn spectral_pair_incomplete_method_mismatch_origin_and_actual_bounded_regular_file() {
        let bytes = scalar("wavelength_nm,reflectance_fraction", [0.5; N]);
        let a = rho([0.5; N]);
        let f = toy();
        let l = lamp([1.0; N]);
        let other = Reflectance::from_csv("B other scope", &bytes, method(), Origin::Declared, true).unwrap();
        assert_eq!(compare_pair(&a, &other, &l, &f), Err(Error::Origin));
        let make = |m| Reflectance::from_csv("B", &bytes, m, Origin::Synthetic, true).unwrap();
        let b = make(Method::new(Geometry::Unknown, Backing::Opaque, Uv::Controlled, method().setup()).unwrap());
        assert_eq!(compare_pair(&a, &b, &l, &f), Err(Error::IncompleteMethod));
        let b = make(Method::new(Geometry::FortyFive0, Backing::Black, Uv::Controlled, method().setup()).unwrap());
        assert_eq!(compare_pair(&a, &b, &l, &f), Err(Error::Method));
        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("procraft-spectral-{}-{tick}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("input.csv");
        std::fs::write(&file, &bytes).unwrap();
        let read = read_file(&file).unwrap();
        assert_eq!(read, bytes);
        assert_eq!(read_file(&dir), Err(Error::File));
        std::fs::write(&file, vec![0u8; MAX_BYTES + 1]).unwrap();
        assert_eq!(read_file(&file), Err(Error::Oversize));
        let _ = std::fs::remove_dir_all(dir);
    }
}
