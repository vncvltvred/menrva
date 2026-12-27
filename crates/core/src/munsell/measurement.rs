//! Bounded, user-declared object colorimetry. This module never infers
//! a measurement, illuminant, observer, pigment or spectrum from a screen
//! pixel. Its Munsell comparisons are explicitly on the renotation's
//! original illuminant C / CIE 1931 2° white, before Bradford or clipping.

use super::{C, chips, delta_e00, source_metrics, xyz};
use std::sync::OnceLock;

pub mod repeatability;
pub mod uncertainty;
pub mod y_uncertainty;

pub type Triple = [f64; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observer {
    Cie1931,
    Cie1964,
}
impl Observer {
    pub const ALL: [Self; 2] = [Self::Cie1931, Self::Cie1964];
    pub fn label(self) -> &'static str {
        match self {
            Self::Cie1931 => "CIE 1931 2°",
            Self::Cie1964 => "CIE 1964 10°",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Illuminant {
    C,
    D50,
    D65,
    A,
    Other,
}
impl Illuminant {
    pub const ALL: [Self; 5] = [Self::C, Self::D50, Self::D65, Self::A, Self::Other];
    pub fn label(self) -> &'static str {
        match self {
            Self::C => "C",
            Self::D50 => "D50",
            Self::D65 => "D65",
            Self::A => "A",
            Self::Other => "Other / declared",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Basis {
    AtlasC2,
    DeclaredWhite,
}

/// A relative white and explicitly stated tristimulus conditions; no implicit
/// CCT→SPD conversion and no C↔D or 2°↔10° adaptation. Generic XYZ/Lab
/// declared whites require Xn and Zn from the SAME reported output condition,
/// with Yn=100. This is not validation of an instrument or light source.
#[derive(Clone, Debug, PartialEq)]
pub struct Condition {
    basis: Basis,
    illuminant: Illuminant,
    observer: Observer,
    white: Triple,
    other: String,
}
impl Condition {
    pub fn atlas_c2() -> Self {
        Self {
            basis: Basis::AtlasC2,
            illuminant: Illuminant::C,
            observer: Observer::Cie1931,
            white: xyz(C.0, C.1, 100.0),
            other: String::new(),
        }
    }

    pub fn declared(illuminant: Illuminant, observer: Observer, xn: f64, zn: f64, other: &str) -> Result<Self, Error> {
        // Numerical pilot bounds, not a claim that all real illuminants are bounded here.
        if ![xn, zn].into_iter().all(|v| v.is_finite() && (1.0..=500.0).contains(&v)) {
            return Err(Error::White);
        }
        let other = if illuminant == Illuminant::Other {
            label(other, 64, true)?
        } else {
            if !other.trim().is_empty() {
                return Err(Error::Metadata);
            }
            String::new()
        };
        Ok(Self { basis: Basis::DeclaredWhite, illuminant, observer, white: [xn, 100.0, zn], other })
    }

    pub fn white(&self) -> Triple {
        self.white
    }
    pub fn observer(&self) -> Observer {
        self.observer
    }
    pub fn illuminant(&self) -> Illuminant {
        self.illuminant
    }
    pub fn basis(&self) -> Basis {
        self.basis
    }
    pub fn description(&self) -> String {
        let title = if self.illuminant == Illuminant::Other { self.other.as_str() } else { self.illuminant.label() };
        format!(
            "{title}; {}; Yn=100; Xn={}; Zn={}; {}",
            self.observer.label(),
            self.white[0],
            self.white[2],
            if self.basis == Basis::AtlasC2 { "atlas C/2 reference basis" } else { "user-declared relative white" }
        )
    }
    pub fn is_atlas_basis(&self) -> bool {
        self.basis == Basis::AtlasC2
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Geometry {
    Unknown,
    Zero45,
    FortyFive0,
    D8Sci,
    D8Sce,
    Other,
}
impl Geometry {
    pub const ALL: [Self; 6] = [Self::Unknown, Self::Zero45, Self::FortyFive0, Self::D8Sci, Self::D8Sce, Self::Other];
    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Unreported",
            Self::Zero45 => "0:45",
            Self::FortyFive0 => "45:0",
            Self::D8Sci => "d:8 SCI",
            Self::D8Sce => "d:8 SCE",
            Self::Other => "Other (in setup ID)",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backing {
    Unknown,
    Opaque,
    Black,
    White,
    Other,
}
impl Backing {
    pub const ALL: [Self; 5] = [Self::Unknown, Self::Opaque, Self::Black, Self::White, Self::Other];
    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Unreported",
            Self::Opaque => "Opaque backing-independent (declared)",
            Self::Black => "Black",
            Self::White => "White",
            Self::Other => "Other (in setup ID)",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Uv {
    Unknown,
    Included,
    Excluded,
    Controlled,
}
impl Uv {
    pub const ALL: [Self; 4] = [Self::Unknown, Self::Included, Self::Excluded, Self::Controlled];
    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Unreported",
            Self::Included => "Included",
            Self::Excluded => "Excluded",
            Self::Controlled => "Controlled (in setup ID)",
        }
    }
}

/// Setup ID is supplied by the artist for the specific instrument, geometry
/// details, calibration/white reference, aperture, finish and same protocol.
/// It is neither a verified instrument serial nor a sensor token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Method {
    pub geometry: Geometry,
    pub backing: Backing,
    pub uv: Uv,
    setup: String,
}
impl Method {
    pub fn new(geometry: Geometry, backing: Backing, uv: Uv, setup: &str) -> Result<Self, Error> {
        Ok(Self { geometry, backing, uv, setup: label(setup, 96, false)? })
    }
    pub fn setup(&self) -> &str {
        &self.setup
    }
    pub fn complete(&self) -> bool {
        self.geometry != Geometry::Unknown
            && self.backing != Backing::Unknown
            && self.uv != Uv::Unknown
            && !self.setup.is_empty()
    }
    pub fn description(&self) -> String {
        format!(
            "geometry {}; backing {}; UV {}; setup {}",
            self.geometry.label(),
            self.backing.label(),
            self.uv.label(),
            if self.setup.is_empty() { "unreported" } else { self.setup.as_str() }
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Xyz(Triple),
    Lab(Triple),
}
impl Input {
    pub fn description(self) -> String {
        let (tag, v) = match self {
            Self::Xyz(v) => ("XYZ", v),
            Self::Lab(v) => ("CIELAB", v),
        };
        format!("{tag} {} {} {}", v[0], v[1], v[2])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Declared,
    Synthetic,
}
impl Origin {
    pub fn label(self) -> &'static str {
        match self {
            Self::Declared => "User-declared instrument values (not independently verified)",
            Self::Synthetic => "Synthetic numerical exercise (not measured)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Scope,
    Metadata,
    White,
    Input,
    IncompatibleCondition,
    IncompleteMethod,
    IncompatibleMethod,
    MixedOrigin,
    AtlasCondition,
    MissingAtlas,
}
impl Error {
    pub fn message(self) -> &'static str {
        match self {
            Self::Scope => {
                "Confirm this bounded pilot's opaque, nonfluorescent, non-emissive surface and diffuser-relative colorimetry. A screen RGB, unknown scale or fluorescence is not admitted."
            }
            Self::Metadata => {
                "Supply a nonempty bounded sample label / other illuminant name as applicable; no control characters in labels."
            }
            Self::White => {
                "Reference white requires finite Xn and Zn in 1..500 with Yn=100 (pilot bounds); use the reported white, not guessed coordinates."
            }
            Self::Input => {
                "Enter finite values within this passive bounded numerical domain (XYZ between 0 and stated white, L* 0..100). Not a universal instrument-validity test."
            }
            Self::IncompatibleCondition => {
                "A/B illuminant, observer, white or white basis do not agree exactly. No implicit adaptation or spectral relighting."
            }
            Self::IncompleteMethod => {
                "A/B comparison requires both declared geometry, backing, UV and a common specific setup ID."
            }
            Self::IncompatibleMethod => {
                "A/B setup/geometry/backing/UV differ. Do not call this a same-protocol comparison."
            }
            Self::MixedOrigin => "Keep synthetic exercises separate from user-declared sample measurements.",
            Self::AtlasCondition => {
                "Original atlas comparison requires the explicit CIE 1931 2° illuminant-C reference basis. No Bradford-adapted or RGB-derived substitution."
            }
            Self::MissingAtlas => "No exact source reference available.",
        }
    }
}
fn label(s: &str, most: usize, required: bool) -> Result<String, Error> {
    if s.chars().any(char::is_control) {
        return Err(Error::Metadata);
    }
    let s = s.trim();
    if s.len() > most * 4 || s.chars().count() > most || (required && s.is_empty()) {
        return Err(Error::Metadata);
    }
    Ok(s.to_owned())
}

/// Keep the ordinary fixed display precision for legibility. If a
/// genuinely nonzero numerical value would otherwise look exactly zero,
/// switch only that value to scientific notation. Only actual signed
/// zero is canonicalized; declared inputs and all derived f64s are kept.
fn displayed_rounded(value: f64, precision: usize, signed: bool) -> String {
    let value = if value == 0.0 { 0.0 } else { value };
    let fixed = if signed { format!("{value:+.precision$}") } else { format!("{value:.precision$}") };
    if value != 0.0 && fixed.trim_start_matches(['+', '-']).bytes().all(|b| b == b'0' || b == b'.') {
        if signed { format!("{value:+.precision$e}") } else { format!("{value:.precision$e}") }
    } else {
        fixed
    }
}

/// A source-declared identity plus numerical coordinates under the supplied
/// white; no default reading is minted. Its fields can only be admitted via
/// the scoped constructor. An ordinary XYZ input is on the Y=100 scale.
#[derive(Clone, Debug, PartialEq)]
pub struct Measurement {
    name: String,
    method: Method,
    condition: Condition,
    origin: Origin,
    input: Input,
    xyz: Triple,
    lab: Triple,
}
const D: f64 = 6.0 / 29.0;
fn lab_xyz(lab: Triple, white: Triple) -> Triple {
    let [l, a, b] = lab;
    let y = (l + 16.0) / 116.0;
    let f = |t: f64| if t > D { t.powi(3) } else { 3.0 * D.powi(2) * (t - 4.0 / 29.0) };
    [f(y + a / 500.0) * white[0], f(y) * white[1], f(y - b / 200.0) * white[2]]
}
pub(super) fn xyz_lab(values: Triple, white: Triple) -> Triple {
    let f = |t: f64| if t > D.powi(3) { t.cbrt() } else { t / (3.0 * D.powi(2)) + 4.0 / 29.0 };
    let [x, y, z] = std::array::from_fn(|i| f(values[i] / white[i]));
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}
fn bounded_xyz(mut v: Triple, w: Triple, arithmetic: bool) -> Result<Triple, Error> {
    // Only a Lab inversion may incur roundoff at the mathematical bounds.
    // Direct entered XYZ outside the pilot bounds is refused, never clipped.
    let eps = if arithmetic { 1e-9 } else { 0.0 };
    for i in 0..3 {
        if !v[i].is_finite() || v[i] < -eps || v[i] > w[i] + eps {
            return Err(Error::Input);
        }
        if arithmetic {
            v[i] = v[i].clamp(0.0, w[i]);
        }
    }
    // In this ordinary object-color model Y=0 is black, not a zero-light
    // measurement with arbitrary chromatic components.
    if v[1] == 0.0 && (v[0] != 0.0 || v[2] != 0.0) {
        return Err(Error::Input);
    }
    Ok(v)
}
impl Measurement {
    pub fn new(
        name: &str,
        condition: Condition,
        method: Method,
        input: Input,
        origin: Origin,
        scope_confirmed: bool,
    ) -> Result<Self, Error> {
        if !scope_confirmed {
            return Err(Error::Scope);
        }
        let name = label(name, 64, true)?;
        let white = condition.white();
        let xyz = match input {
            Input::Xyz(x) => bounded_xyz(x, white, false)?,
            Input::Lab(l) => {
                if !l.into_iter().all(f64::is_finite)
                    || !(0.0..=100.0).contains(&l[0])
                    || l[1].abs() > 500.0
                    || l[2].abs() > 500.0
                {
                    return Err(Error::Input);
                }
                bounded_xyz(lab_xyz(l, white), white, true)?
            }
        };
        let lab = xyz_lab(xyz, white);
        if !lab.iter().all(|v| v.is_finite()) {
            return Err(Error::Input);
        }
        Ok(Self { name, method, condition, origin, input, xyz, lab })
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn condition(&self) -> &Condition {
        &self.condition
    }
    pub fn method(&self) -> &Method {
        &self.method
    }
    pub fn origin(&self) -> Origin {
        self.origin
    }
    pub fn input(&self) -> Input {
        self.input
    }
    pub fn xyz(&self) -> Triple {
        self.xyz
    }
    pub fn lab(&self) -> Triple {
        self.lab
    }
    pub fn chromaticity(&self) -> Option<[f64; 2]> {
        let [x, y, z] = self.xyz;
        let sum = x + y + z;
        (sum > 0.0).then(|| [x / sum, y / sum])
    }
    pub fn receipt(&self) -> String {
        let number = |v| displayed_rounded(v, 9, false);
        let xyz = self.xyz.map(number);
        let lab = self.lab.map(number);
        let xy =
            self.chromaticity().map_or("undefined (black)".into(), |v| format!("{} {}", number(v[0]), number(v[1])));
        format!(
            "{}\n{}\n{}\n{}\nDeclared input: {}\nRelative XYZ (Yw=100): {} {} {}\nCIELAB (same white): {} {} {}\nxy: {}\nDerived numbers rounded for display; nonzero values that would display as zero use scientific notation. Tiny residuals may reflect arithmetic roundoff. Instrument uncertainty is not assessed. No RGB, spectrum, pigment, appearance/calibration or mixing inference.",
            self.name,
            self.origin.label(),
            self.condition.description(),
            self.method.description(),
            self.input.description(),
            xyz[0],
            xyz[1],
            xyz[2],
            lab[0],
            lab[1],
            lab[2],
            xy
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Difference {
    pub de00: f64,
    pub de76: f64,
    /// Signed B-A CIELAB coordinate differences (not H/V/C steps).
    pub dl: f64,
    pub da: f64,
    pub db: f64,
    pub dc: f64,
    /// Shortest signed CIELAB hue-angle difference, degrees; None at the
    /// achromatic axis (numerical noise <=1e-9 C*) or if either hue undefined.
    pub hue: Option<f64>,
}
impl Difference {
    pub fn receipt(self) -> String {
        let hue = self.hue.map_or("undefined achromatic hue".into(), |h| format!("{}°", displayed_rounded(h, 3, true)));
        let [dl, da, db, dc] = [self.dl, self.da, self.db, self.dc].map(|v| displayed_rounded(v, 6, true));
        let [de00, de76] = [self.de00, self.de76].map(|v| displayed_rounded(v, 6, false));
        format!(
            "ΔE00 {de00}; ΔE76 {de76}\nB-A: ΔL* {dl}, Δa* {da}, Δb* {db}, ΔC* {dc}; Δh_ab angle {hue}.\nNumerical values rounded for display; nonzero values that would display as zero use scientific notation. Tiny residuals may reflect arithmetic roundoff. Instrument uncertainty is not assessed. No universal visibility or pass/fail tolerance."
        )
    }
}
fn difference(a: Triple, b: Triple) -> Difference {
    let [dl, da, db] = std::array::from_fn(|i| b[i] - a[i]);
    let ca = a[1].hypot(a[2]);
    let cb = b[1].hypot(b[2]);
    let hue = if ca <= 1e-9 || cb <= 1e-9 {
        None
    } else {
        let ah = a[2].atan2(a[1]).to_degrees();
        let bh = b[2].atan2(b[1]).to_degrees();
        Some((bh - ah + 180.0).rem_euclid(360.0) - 180.0)
    };
    Difference { de00: delta_e00(a, b), de76: dl.hypot(da.hypot(db)), dl, da, db, dc: cb - ca, hue }
}
pub fn compare(a: &Measurement, b: &Measurement) -> Result<Difference, Error> {
    if a.origin != b.origin {
        return Err(Error::MixedOrigin);
    }
    if a.condition != b.condition {
        return Err(Error::IncompatibleCondition);
    }
    if !a.method.complete() || !b.method.complete() {
        return Err(Error::IncompleteMethod);
    }
    if a.method != b.method {
        return Err(Error::IncompatibleMethod);
    }
    Ok(difference(a.lab, b.lab))
}

/// An exact numerical atlas target's unadapted coordinates. It remains an
/// estimated historical renotation target (or a separate ideal neutral),
/// not a field measurement of a current manufactured card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceReference {
    pub index: usize,
    pub xyz: Triple,
    pub lab: Triple,
    pub raw_y_mgo: Option<f64>,
}
impl SourceReference {
    /// Numerical source coordinates for the matching displayed/copied atlas
    /// report. The same precision policy applies to derived model residuals.
    pub fn coordinate_receipt(&self) -> String {
        let raw = self.raw_y_mgo.map_or("n/a (ideal neutral)".to_owned(), |v| displayed_rounded(v, 7, false));
        let [x, y, z] = self.xyz.map(|v| displayed_rounded(v, 9, false));
        let [l, a, b] = self.lab.map(|v| displayed_rounded(v, 9, false));
        format!("Raw MgO Y% {raw}; normalized relative XYZ {x} {y} {z}\nUnadapted Lab {l} {a} {b}")
    }
}
fn source_c(index: usize) -> Option<SourceReference> {
    let m = source_metrics(index)?;
    // The stored normalized Y has already applied the one MgO correction
    // to chromatic rows and no further correction to the computed neutrals.
    let v = xyz(m.illuminant_c_xy[0], m.illuminant_c_xy[1], m.normalized_y_percent);
    Some(SourceReference {
        index,
        xyz: v,
        lab: xyz_lab(v, Condition::atlas_c2().white()),
        raw_y_mgo: m.raw_y_percent_mgo,
    })
}
pub fn reference(index: usize) -> Option<SourceReference> {
    source_c(index)
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AtlasMatch {
    pub reference: SourceReference,
    pub difference: Difference,
}
/// Compare measurement A (baseline) to the exact selected source reference B.
pub fn compare_reference(sample: &Measurement, index: usize) -> Result<AtlasMatch, Error> {
    if !sample.condition.is_atlas_basis() {
        return Err(Error::AtlasCondition);
    }
    let reference = source_c(index).ok_or(Error::MissingAtlas)?;
    Ok(AtlasMatch { reference, difference: difference(sample.lab, reference.lab) })
}
static REFERENCES: OnceLock<Option<Vec<SourceReference>>> = OnceLock::new();
fn references() -> Option<&'static [SourceReference]> {
    REFERENCES
        .get_or_init(|| {
            if chips().is_empty() {
                return None;
            }
            (0..chips().len()).map(source_c).collect()
        })
        .as_deref()
}
/// Search ALL 2,734 chromatic source targets + 11 ideal neutral references,
/// including outside-sRGB targets. Tie order is the existing canonical IDs.
/// This is nearest discrete numerical colorimetry only, not a continuous
/// Munsell conversion, a physical measurement or a screen-gamut choice.
pub fn nearest_reference(sample: &Measurement) -> Result<AtlasMatch, Error> {
    if !sample.condition.is_atlas_basis() {
        return Err(Error::AtlasCondition);
    }
    let mut best: Option<AtlasMatch> = None;
    for &reference in references().ok_or(Error::MissingAtlas)? {
        let candidate = AtlasMatch { reference, difference: difference(sample.lab, reference.lab) };
        if candidate.difference.de00.is_finite() && best.is_none_or(|b| candidate.difference.de00 < b.difference.de00) {
            best = Some(candidate);
        }
    }
    best.ok_or(Error::MissingAtlas)
}

#[cfg(test)]
mod tests {
    use super::super::{CHROMATIC_COUNT, NEUTRAL_COUNT, lookup_notation};
    use super::*;

    fn method() -> Method {
        Method::new(Geometry::FortyFive0, Backing::Opaque, Uv::Controlled, "synthetic control rig").unwrap()
    }
    fn sample(v: Input) -> Measurement {
        Measurement::new("Numerical fixture", Condition::atlas_c2(), method(), v, Origin::Synthetic, true).unwrap()
    }
    fn near(a: Triple, b: Triple, eps: f64) {
        for (a, b) in a.into_iter().zip(b) {
            assert!((a - b).abs() < eps, "{a:.12} != {b:.12}");
        }
    }
    #[test]
    fn measurement_receipt_canonical_rounded_zero_without_changing_source_or_circular_hue() {
        let a = sample(Input::Lab([50., 20., 0.]));
        let b = sample(Input::Lab([50., 20., -1e-7]));
        let d = compare(&a, &b).unwrap();
        // Real admitted XYZ/Lab roundtrip, not a synthetic Difference
        // struct. Both negative values remain nonzero at full precision.
        assert!(d.db < 0. && d.hue.unwrap() < 0.);
        assert_eq!(format!("{:+.6}", d.db), "-0.000000");
        assert_eq!(format!("{:+.3}", d.hue.unwrap()), "-0.000");
        assert!(d.de00 > 0. && d.de00 < 0.0000005 && d.de76 > 0. && d.de76 < 0.0000005);
        let receipt = d.receipt();
        assert!(receipt.contains(&format!("Δb* {:+.6e}", d.db)));
        assert!(receipt.contains(&format!("Δh_ab angle {:+.3e}°", d.hue.unwrap())));
        assert!(receipt.contains(&format!("ΔE00 {:.6e}; ΔE76 {:.6e}", d.de00, d.de76)));
        assert!(receipt.contains("Instrument uncertainty is not assessed"));
        let reversed = compare(&b, &a).unwrap();
        assert!(reversed.db > 0. && reversed.hue.unwrap() > 0.);
        assert!(reversed.receipt().contains(&format!("Δb* {:+.6e}", reversed.db)));
        assert!(reversed.receipt().contains(&format!("Δh_ab angle {:+.3e}°", reversed.hue.unwrap())));
        assert_eq!(compare(&a, &b).unwrap(), d);
        assert_eq!(b.input(), Input::Lab([50., 20., -1e-7]));

        let derived = sample(Input::Lab([50., 0., -1e-11]));
        assert!(derived.lab()[2] < 0.);
        assert_eq!(format!("{:.9}", derived.lab()[2]), "-0.000000000");
        let receipt = derived.receipt();
        assert!(receipt.contains(&format!("Declared input: {}", derived.input().description())));
        assert!(receipt.contains(&format!(" {:.9e}\nxy:", derived.lab()[2])));
        assert_eq!(derived.input(), Input::Lab([50., 0., -1e-11]));
        // Actual very small user-declared relative XYZ remains nonzero in
        // both the raw input and the formatted, same-white numeric receipt.
        let tiny_xyz = sample(Input::Xyz([1e-12, 2e-12, 3e-12]));
        let receipt = tiny_xyz.receipt();
        assert_eq!(tiny_xyz.xyz(), [1e-12, 2e-12, 3e-12]);
        assert!(receipt.contains(&format!("Declared input: {}", tiny_xyz.input().description())));
        assert!(receipt.contains("Relative XYZ (Yw=100): 1.000000000e-12 2.000000000e-12 3.000000000e-12"));
        assert!(receipt.contains("xy: 0.166666667 0.333333333"));
        let exact_negative_zero = sample(Input::Lab([50., -0.0, 0.]));
        assert!(
            exact_negative_zero
                .receipt()
                .contains(&format!("Declared input: {}", exact_negative_zero.input().description()))
        );

        assert_eq!(displayed_rounded(-0.0, 9, false), "0.000000000");
        assert_eq!(displayed_rounded(-0.0, 6, true), "+0.000000");
        assert_eq!(displayed_rounded(0.0, 3, true), "+0.000");
        let identical = compare(&a, &a).unwrap();
        assert_eq!(identical.de00, 0.);
        assert_eq!(identical.de76, 0.);
        assert_eq!(identical.hue, Some(0.));
        assert!(identical.receipt().contains("ΔE00 0.000000; ΔE76 0.000000"));
        assert!(identical.receipt().contains("Δb* +0.000000"));
        assert!(identical.receipt().contains("Δh_ab angle +0.000°"));
        let nonzero = compare(&a, &sample(Input::Lab([50., 20., -0.000001]))).unwrap();
        assert!(nonzero.receipt().contains("Δb* -0.000001"));
        let hue = |h: f64| {
            let r = h.to_radians();
            sample(Input::Lab([50., 20. * r.cos(), 20. * r.sin()]))
        };
        for (requested, shown) in
            [(-0.0004, "-4.000e-4°"), (0.0004, "+4.000e-4°"), (-0.0006, "-0.001°"), (0.0006, "+0.001°")]
        {
            let d = compare(&hue(0.), &hue(requested)).unwrap();
            assert!((d.hue.unwrap() - requested).abs() < 1e-9);
            assert!(d.receipt().contains(&format!("Δh_ab angle {shown}")));
        }
        let turn = compare(&hue(359.), &hue(1.)).unwrap();
        assert!((turn.hue.unwrap() - 2.).abs() < 1e-9);
        assert!(turn.receipt().contains("Δh_ab angle +2.000°"));
        // The mathematical antipodal tie has the existing -180 convention.
        // A Lab→XYZ→Lab roundtrip can put a near-tie on either side.
        let antipodal = difference([50., 20., 0.], [50., -20., 0.]);
        assert_eq!(antipodal.hue, Some(-180.));
        assert!(antipodal.receipt().contains("Δh_ab angle -180.000°"));
        assert!((compare(&hue(0.), &hue(180.)).unwrap().hue.unwrap().abs() - 180.).abs() < 1e-9);
        let gray = sample(Input::Lab([50., 0., 0.]));
        let neutral = compare(&gray, &derived).unwrap();
        assert_eq!(neutral.hue, None);
        assert!(neutral.receipt().contains("undefined achromatic hue"));
        assert!(sample(Input::Lab([0.; 3])).receipt().contains("xy: undefined (black)"));
        let black = reference(lookup_notation("N0").unwrap()).unwrap();
        assert!(
            black.coordinate_receipt().contains(
                "Raw MgO Y% n/a (ideal neutral); normalized relative XYZ 0.000000000 0.000000000 0.000000000"
            )
        );
        let source = reference(lookup_notation("5R 4/6").unwrap()).unwrap();
        assert!(source.coordinate_receipt().contains(&format!(
            "normalized relative XYZ {:.9} {:.9} {:.9}",
            source.xyz[0], source.xyz[1], source.xyz[2]
        )));
        // Actual nearly equal selected source target; the source values
        // and nearest reference continue using the original f64s.
        let mut xyz = source.xyz;
        xyz[0] += 1e-8;
        let near = sample(Input::Xyz(xyz));
        let atlas = compare_reference(&near, source.index).unwrap();
        assert!(atlas.difference.de00 > 0. && atlas.difference.de00 < 0.0000005);
        assert!(atlas.difference.de76 > 0. && atlas.difference.de76 < 0.0000005);
        assert!(atlas.difference.receipt().contains(&format!("ΔE00 {:.6e}", atlas.difference.de00)));
        assert_eq!(atlas.reference, source);
        assert_eq!(nearest_reference(&near).unwrap().reference, source);
        eprintln!("NATIVE MEASUREMENT SIGNED ZERO RECEIPT AND CIRCULAR HUE EXECUTED");
        eprintln!("NATIVE MEASUREMENT SUBPRECISION NONZERO RECEIPT EXECUTED");
    }

    #[test]
    fn measurement_xyz_lab_same_white_piecewise_and_sharma_reference_pair() {
        near(Condition::atlas_c2().white(), [98.070597165991, 100.0, 118.224949392713], 1e-9);
        let black = sample(Input::Lab([0.0; 3]));
        assert_eq!(black.xyz(), [0.0; 3]);
        assert_eq!(black.chromaticity(), None);
        let white = sample(Input::Lab([100.0, 0.0, 0.0]));
        near(white.xyz(), Condition::atlas_c2().white(), 1e-10);
        near(white.lab(), [100.0, 0.0, 0.0], 1e-10);
        // Independent piecewise inverse for L*=5 (low branch), L*=8
        // (join), L*=50/100 (upper branch). Both representations same.
        for l in [0.0, 5.0, 8.0, 10.0, 50.0, 100.0] {
            let a = sample(Input::Lab([l, 0.0, 0.0]));
            let y = if l <= 8.0 { l * 27.0 / 24389.0 } else { ((l + 16.0) / 116.0_f64).powi(3) };
            near(a.xyz(), Condition::atlas_c2().white().map(|v| v * y), 1e-9);
            let b = sample(Input::Xyz(a.xyz()));
            near(a.lab(), b.lab(), 1e-10);
            near(a.lab(), [l, 0.0, 0.0], 1e-9);
            assert!(compare(&a, &b).unwrap().de00 < 1e-10);
            assert_eq!(compare(&a, &b).unwrap().hue, None);
        }
        // Published CIEDE2000 supplementary numerical vector, Sharma Wu Dalal
        // 2005; here represented explicitly as synthetic Lab inputs.
        let a = sample(Input::Lab([50.0, 2.6772, -79.7751]));
        let b = sample(Input::Lab([50.0, 0.0, -82.7485]));
        let pair = compare(&a, &b).unwrap();
        assert!((pair.de00 - 2.0425).abs() < 0.00005);
        let reversed = compare(&b, &a).unwrap();
        assert!((pair.de00 - reversed.de00).abs() < 1e-12);
        assert!((pair.dc + reversed.dc).abs() < 1e-12);
        assert!((pair.da + reversed.da).abs() < 1e-12);
        let a = sample(Input::Lab([50.0, 20.0, -1.0]));
        let b = sample(Input::Lab([53.0, 20.0, 1.0]));
        let d = compare(&a, &b).unwrap();
        assert!((d.dl - 3.0).abs() < 1e-9 && d.hue.is_some_and(|h| (5.0..6.0).contains(&h)));
    }

    #[test]
    fn measurement_admission_refuses_unreported_or_mismatched_scope_white_geometry_and_origin() {
        let c = Condition::atlas_c2();
        let m = method();
        let v = Input::Lab([50.0, 12.0, -2.0]);
        let make = |cond: Condition, method: Method, origin: Origin| {
            Measurement::new("Valid label", cond, method, v, origin, true).unwrap()
        };
        let a = make(c.clone(), m.clone(), Origin::Declared);
        for (name, input, scope) in [
            ("", v, true),
            ("A\nB", v, true),
            ("A", v, false),
            ("A", Input::Xyz([0.0, f64::NAN, 0.0]), true),
            ("A", Input::Xyz([-0.01, 15.0, 10.0]), true),
            ("A", Input::Xyz([1.0, 0.0, 0.0]), true),
            ("A", Input::Xyz([20.0, 100.001, 10.0]), true),
            ("A", Input::Xyz([500.0, 5.0, 2.0]), true),
            ("A", Input::Lab([101.0, 0.0, 0.0]), true),
            ("A", Input::Lab([0.0, 520.0, 0.0]), true),
            ("A", Input::Lab([40.0, -500.0, 20.0]), true),
        ] {
            assert!(Measurement::new(name, c.clone(), m.clone(), input, Origin::Declared, scope).is_err());
        }
        assert!(Condition::declared(Illuminant::Other, Observer::Cie1931, 98.0, 110.0, "").is_err());
        assert!(Condition::declared(Illuminant::D50, Observer::Cie1931, 0.0, 110.0, "").is_err());
        assert!(Condition::declared(Illuminant::D65, Observer::Cie1931, 98.0, f64::INFINITY, "").is_err());
        let c_declared = Condition::declared(Illuminant::C, Observer::Cie1931, c.white()[0], c.white()[2], "").unwrap();
        let d50 = Condition::declared(Illuminant::D50, Observer::Cie1931, 96.42, 82.52, "").unwrap();
        let d50_ten = Condition::declared(Illuminant::D50, Observer::Cie1964, 96.42, 82.52, "").unwrap();
        let d50_wrong_white = Condition::declared(Illuminant::D50, Observer::Cie1931, 96.41, 82.52, "").unwrap();
        for cond in [c_declared, d50.clone(), d50_ten.clone()] {
            let b = make(cond, m.clone(), Origin::Declared);
            assert_eq!(compare(&a, &b), Err(Error::IncompatibleCondition));
            assert_eq!(nearest_reference(&b), Err(Error::AtlasCondition));
            assert_eq!(compare_reference(&b, 1), Err(Error::AtlasCondition));
        }
        let d = make(d50.clone(), m.clone(), Origin::Declared);
        for cond in [d50_ten, d50_wrong_white] {
            assert_eq!(compare(&d, &make(cond, m.clone(), Origin::Declared)), Err(Error::IncompatibleCondition));
        }
        for other in [
            Method::new(Geometry::Unknown, Backing::Opaque, Uv::Controlled, m.setup()).unwrap(),
            Method::new(Geometry::FortyFive0, Backing::Unknown, Uv::Controlled, m.setup()).unwrap(),
            Method::new(Geometry::FortyFive0, Backing::Opaque, Uv::Unknown, m.setup()).unwrap(),
            Method::new(Geometry::FortyFive0, Backing::Opaque, Uv::Controlled, "").unwrap(),
        ] {
            let b = make(c.clone(), other, Origin::Declared);
            assert_eq!(compare(&a, &b), Err(Error::IncompleteMethod));
            // Renotation is a numerical target, not a physical repeatability certificate.
            assert!(compare_reference(&b, lookup_notation("N 5/").unwrap()).is_ok());
        }
        for other in [
            Method::new(Geometry::D8Sci, Backing::Opaque, Uv::Controlled, m.setup()).unwrap(),
            Method::new(Geometry::FortyFive0, Backing::Black, Uv::Controlled, m.setup()).unwrap(),
            Method::new(Geometry::FortyFive0, Backing::Opaque, Uv::Included, m.setup()).unwrap(),
            Method::new(Geometry::FortyFive0, Backing::Opaque, Uv::Controlled, "different declared setup").unwrap(),
        ] {
            assert_eq!(compare(&a, &make(c.clone(), other, Origin::Declared)), Err(Error::IncompatibleMethod));
        }
        assert_eq!(compare(&a, &make(c, m, Origin::Synthetic)), Err(Error::MixedOrigin));
        assert!(a.receipt().contains("not independently verified"));
    }

    #[test]
    fn measurement_atlas_all_original_c_source_values_and_gamut_independent_nearest() {
        assert_eq!(chips().len(), CHROMATIC_COUNT + NEUTRAL_COUNT);
        let index = lookup_notation("10RP 1/2").unwrap();
        let t = reference(index).unwrap();
        assert_eq!(t.raw_y_mgo, Some(1.21));
        // Independent direct xyY calculation; once, not twice, corrected 0.975.
        near(t.xyz, [1.57982020, 1.17975, 1.59375083], 1e-8);
        near(t.lab, [10.40713696, 12.45372400, -2.06973804], 1e-8);
        assert!(t.lab.into_iter().zip(source_metrics(index).unwrap().d65_lab).any(|(a, b)| (a - b).abs() > 0.1));
        for i in 0..chips().len() {
            let t = reference(i).unwrap();
            let s = sample(Input::Xyz(t.xyz));
            let d = compare_reference(&s, i).unwrap();
            assert_eq!(d.reference, t);
            assert!(d.difference.de00 < 1e-10, "exact C source {}", i);
            assert_eq!(t.raw_y_mgo.is_none(), chips()[i].hue.is_none());
        }
        // Independently known exact chromatic, neutral and extreme out-of-sRGB
        // references across different hue families. None are substituted for
        // displayable candidates and no missing continuous color is invented.
        for q in ["10RP 1/2", "N 0/", "N 5/", "N 10/", "5R 4/6", "5BG 4/6", "7.5PB 1/38", "2.5Y 8/6", "5G 5/4"] {
            let i = lookup_notation(q).unwrap_or_else(|| panic!("fixture {q} not admitted"));
            let t = reference(i).unwrap();
            let found = nearest_reference(&sample(Input::Xyz(t.xyz))).unwrap();
            assert_eq!(found.reference.index, i, "{q}");
            assert!(found.difference.de00 < 1e-10);
        }
        // Independent NumPy vectorized C/2 XYZ/Lab and CIEDE2000 oracle:
        // exact source rows (not the 8-bit display comparisons).
        for (lab, id, de) in [
            ([51.0, 18.0, -24.0], 2121, 1.789978525396),
            ([35.0, -19.0, 24.0], 776, 4.417951486797),
            ([72.0, 15.0, 47.0], 401, 1.042247082079),
            ([8.0, 5.0, -6.0], 1963, 3.916350710144),
            ([81.0, -35.0, -9.0], 1487, 1.215594743828),
            ([50.0, 0.0, 0.0], 5, 1.002903125030),
            ([60.0, 44.0, -36.0], 2230, 2.653405794981),
        ] {
            let found = nearest_reference(&sample(Input::Lab(lab))).unwrap();
            assert_eq!(found.reference.index, id);
            assert!((found.difference.de00 - de).abs() < 5e-8, "{lab:?}");
        }
        let i = lookup_notation("7.5PB 1/38").unwrap();
        assert!(!chips()[i].in_gamut);
        assert_eq!(compare_reference(&sample(Input::Lab([50.0, 0.0, 0.0])), usize::MAX), Err(Error::MissingAtlas));
    }
}
