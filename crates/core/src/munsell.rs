//! Source-grounded Munsell renotation atlas. Chromatic rows are locally packaged
//! Colour Developers' BSD-3-Clause numerical dataset (see munsell-data-PROVENANCE.md
//! and munsell-data-LICENSE.txt), not HSV approximations or photographs.
//! A display HEX is an approximate sRGB rendering of a surface-color target.
//! Out-of-gamut entries preserve their notation and carry an explicit flag.
use std::sync::OnceLock;
pub mod estimate;
pub mod hue_paths;
pub mod measurement;
pub mod memory_colour;
pub mod path;
pub mod range;
pub mod shadow;
pub mod solid;
pub mod spectral;
pub mod substitute;
pub mod weave;

pub const HUE_LABELS: [&str; 40] = [
    "2.5R", "5R", "7.5R", "10R", "2.5YR", "5YR", "7.5YR", "10YR", "2.5Y", "5Y", "7.5Y", "10Y", "2.5GY", "5GY", "7.5GY",
    "10GY", "2.5G", "5G", "7.5G", "10G", "2.5BG", "5BG", "7.5BG", "10BG", "2.5B", "5B", "7.5B", "10B", "2.5PB", "5PB",
    "7.5PB", "10PB", "2.5P", "5P", "7.5P", "10P", "2.5RP", "5RP", "7.5RP", "10RP",
];
pub const CHROMATIC_COUNT: usize = 2734;
pub const NEUTRAL_COUNT: usize = 11;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MunsellChip {
    /// None is the neutral axis; 0 through 39 are canonical hue pages.
    pub hue: Option<u8>,
    pub value_tenths: u8,
    pub chroma: u8,
    /// 0xRRGGBB sRGB preview (clipped approximation if !in_gamut).
    pub rgb: u32,
    pub in_gamut: bool,
}
pub fn hue_label(hue: u8) -> &'static str {
    HUE_LABELS.get(hue as usize).copied().unwrap_or("?")
}
pub fn notation(chip: &MunsellChip) -> String {
    let v = if chip.value_tenths.is_multiple_of(10) {
        (chip.value_tenths / 10).to_string()
    } else {
        format!("{}.{}", chip.value_tenths / 10, chip.value_tenths % 10)
    };
    match chip.hue {
        None => format!("N {v}/"),
        Some(h) => format!("{} {v}/{}", hue_label(h), chip.chroma),
    }
}

type Triple = [f64; 3];
type Matrix = [Triple; 3];
// CIE illuminant C (Centore, 2011, Eq. 7/8), and sRGB D65 white.
const C: (f64, f64) = (0.31006, 0.31616);
const D65: (f64, f64) = (0.3127, 0.3290);
const BRADFORD: Matrix = [[0.8951, 0.2664, -0.1614], [-0.7502, 1.7135, 0.0367], [0.0389, -0.0685, 1.0296]];
const BRADFORD_INV: Matrix = [
    [0.9869929055, -0.1470542564, 0.1599626517],
    [0.4323052697, 0.5183602715, 0.0492912282],
    [-0.0085286646, 0.0400428217, 0.9684866958],
];
// W3C CSS Color 4 linear sRGB / XYZ D65 precise matrices.
const XYZ_TO_RGB: Matrix = [
    [3.2409699419, -1.5373831776, -0.4986107603],
    [-0.9692436363, 1.8759675015, 0.0415550574],
    [0.0556300797, -0.2039769589, 1.0569715142],
];
const RGB_TO_XYZ: Matrix = [
    [0.4123907992659595, 0.357584339383878, 0.1804807884018343],
    [0.2126390058715104, 0.715168678767756, 0.0721923153607337],
    [0.0193308187155919, 0.119194779794626, 0.9505321522496607],
];
fn mul(m: Matrix, a: Triple) -> Triple {
    let [x, y, z] = a;
    m.map(|[r, s, t]| r * x + s * y + t * z)
}
fn xyz(x: f64, y: f64, lum: f64) -> Triple {
    [x * lum / y, lum, (1.0 - x - y) * lum / y]
}
fn adapt_c_to_d65(a: Triple) -> Triple {
    let [f1, f2, f3] = mul(BRADFORD, xyz(C.0, C.1, 1.0));
    let [t1, t2, t3] = mul(BRADFORD, xyz(D65.0, D65.1, 1.0));
    let [x, y, z] = mul(BRADFORD, a);
    mul(BRADFORD_INV, [x * t1 / f1, y * t2 / f2, z * t3 / f3])
}
fn encode(c: f64) -> f64 {
    if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}
fn decode(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}
fn linear_rgb(a: Triple) -> Triple {
    mul(XYZ_TO_RGB, adapt_c_to_d65(a))
}
fn preview(lin: Triple) -> (u32, bool) {
    // Numerical white-point noise is not proof of gamut loss. All other
    // out-of-range linear components are explicitly marked before clipping.
    let in_gamut = lin.iter().all(|&c| c.is_finite() && (-1e-8..=1.0 + 1e-8).contains(&c));
    let [r, g, b] = lin.map(|c| (255.0 * encode(c.clamp(0.0, 1.0))).round() as u32);
    ((r << 16) | (g << 8) | b, in_gamut)
}
fn source_preview(x: f64, y: f64, lum_raw: f64) -> (u32, bool) {
    // Renotation Y is raw percentage relative to MgO white, apply exactly once.
    preview(linear_rgb(xyz(x, y, lum_raw * 0.975 / 100.0)))
}
fn neutral_y(v: f64) -> f64 {
    // Centore 2011 Eq. 12: corrected ASTM quintic, percentage divided by 100.
    // Already diffuser-relative; never apply the MgO correction again.
    v * (1.1914 + v * (-0.22533 + v * (0.23352 + v * (-0.020484 + v * 0.00081939)))) / 100.0
}
fn display_lab(rgb: u32) -> Triple {
    let e = [((rgb >> 16) & 255) as f64 / 255.0, ((rgb >> 8) & 255) as f64 / 255.0, (rgb & 255) as f64 / 255.0];
    xyz_lab(mul(RGB_TO_XYZ, e.map(decode)))
}
fn xyz_lab(a: Triple) -> Triple {
    let w = xyz(D65.0, D65.1, 1.0);
    let d: f64 = 6.0 / 29.0;
    let f = |t: f64| if t > d.powi(3) { t.cbrt() } else { t / (3.0 * d * d) + 4.0 / 29.0 };
    let [a1, a2, a3] = a;
    let [w1, w2, w3] = w;
    let [x, y, z] = [f(a1 / w1), f(a2 / w2), f(a3 / w3)];
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

// Sharma/Wu/Dalal (2005), CIEDE2000, kL=kC=kH=1.
// D65 is the fixed Lab reference for both 8-bit display colors.
fn delta_e00([l1, a1, b1]: Triple, [l2, a2, b2]: Triple) -> f64 {
    let c1 = a1.hypot(b1);
    let c2 = a2.hypot(b2);
    let cbar = (c1 + c2) * 0.5;
    let p = cbar.powi(7);
    let g = 0.5 * (1.0 - (p / (p + 25f64.powi(7))).sqrt());
    let ap1 = (1.0 + g) * a1;
    let ap2 = (1.0 + g) * a2;
    let cp1 = ap1.hypot(b1);
    let cp2 = ap2.hypot(b2);
    let hue = |a: f64, b: f64| if a == 0.0 && b == 0.0 { 0.0 } else { b.atan2(a).to_degrees().rem_euclid(360.0) };
    let h1 = hue(ap1, b1);
    let h2 = hue(ap2, b2);
    let dl = l2 - l1;
    let dc = cp2 - cp1;
    let diff = h2 - h1;
    // Only a truly zero chroma is neutral; the product can underflow
    // even if both chromatic directions remain defined.
    let neutral = cp1 == 0.0 || cp2 == 0.0;
    let product = cp1 * cp2;
    let geom_chroma = if product.is_normal() { product.sqrt() } else { cp1.sqrt() * cp2.sqrt() };
    let dh = if neutral {
        0.0
    } else if diff.abs() <= 180.0 {
        diff
    } else if diff > 180.0 {
        diff - 360.0
    } else {
        diff + 360.0
    };
    let big_h = 2.0 * geom_chroma * (dh * 0.5).to_radians().sin();
    let lbar = (l1 + l2) * 0.5;
    let cpbar = (cp1 + cp2) * 0.5;
    let sum = h1 + h2;
    let hbar = if neutral {
        sum
    } else if diff.abs() <= 180.0 {
        sum * 0.5
    } else if sum < 360.0 {
        (sum + 360.0) * 0.5
    } else {
        (sum - 360.0) * 0.5
    };
    let cos = |d: f64| d.to_radians().cos();
    let t = 1.0 - 0.17 * cos(hbar - 30.0) + 0.24 * cos(2.0 * hbar) + 0.32 * cos(3.0 * hbar + 6.0)
        - 0.20 * cos(4.0 * hbar - 63.0);
    let ld = (lbar - 50.0).powi(2);
    let sl = 1.0 + 0.015 * ld / (20.0 + ld).sqrt();
    let sc = 1.0 + 0.045 * cpbar;
    let sh = 1.0 + 0.015 * cpbar * t;
    let theta = 30.0 * (-((hbar - 275.0) / 25.0).powi(2)).exp();
    let p = cpbar.powi(7);
    let rt = -2.0 * (p / (p + 25f64.powi(7))).sqrt() * (2.0 * theta).to_radians().sin();
    let x = dl / sl;
    let y = dc / sc;
    let z = big_h / sh;
    let q = x * x + y * y + z * z + rt * y * z;
    if q > 0.0 && q.is_normal() {
        // Keep the published/ordinary path and its original rounding.
        return q.sqrt();
    }
    if !q.is_finite() {
        // A finite weighted vector can have an overflowing square. An
        // unsupported nonfinite model term must never masquerade as zero.
        return ciede00_scaled_norm([x, y, z], rt);
    }
    // A nonzero representable difference may have an unrepresentable
    // square (or the separately rounded chroma/hue increments may vanish).
    // Scale the raw coordinate increments before any additional rounding.
    let da = a2 - a1;
    let db = b2 - b1;
    let scale = dl.abs().max(da.abs()).max(db.abs());
    if scale == 0.0 {
        return 0.0;
    }
    if !scale.is_finite() {
        return f64::NAN;
    }
    let x = (dl / scale) / sl;
    let da = (1.0 + g) * (da / scale);
    let db = db / scale;
    if sc == 1.0 && sh == 1.0 && rt == 0.0 {
        // With these actual rounded weights, ΔC'² + ΔH'² is exactly
        // the adjusted chromatic chord squared. Neither chroma products
        // nor subnormal intermediate norms need be formed.
        return scale * x.hypot(da.hypot(db));
    }
    let sum = cp1 + cp2;
    if !(sum > 0.0 && sum.is_finite()) {
        return f64::NAN;
    }
    // Difference of squared radii divided by their sum: dot the adjusted
    // increment with (p1+p2)/(C1'+C2'). Do not subtract rounded radii.
    let y = (ap1 / sum + ap2 / sum).mul_add(da, (b1 / sum + b2 / sum) * db) / sc;
    let z = if neutral {
        0.0
    } else {
        // Let u1, u2 be unit chromatic directions. Cross the increment
        // with their normalized sum, then multiply by 2√(C1'C2')/(C1'+C2').
        // This gives the signed ΔH' without subtracting rounded angles,
        // including differences at 0/360°. Exact antipodes retain the
        // published hue branch (the unit vector sum has no direction).
        let ux = ap1 / cp1 + ap2 / cp2;
        let uy = b1 / cp1 + b2 / cp2;
        let length = ux.hypot(uy);
        if length > 0.0 {
            let tangent = (ux / length).mul_add(db, -(uy / length) * da);
            (2.0 * (geom_chroma / sum) * tangent) / sh
        } else {
            (big_h / scale) / sh
        }
    };
    scale * ciede00_scaled_norm([x, y, z], rt)
}

// The same correlated quadratic norm, scaled before squaring. This does
// not extend the color difference formula's psychophysical applicability.
fn ciede00_scaled_norm([x, y, z]: Triple, rt: f64) -> f64 {
    if ![x, y, z, rt].into_iter().all(f64::is_finite) {
        return f64::NAN;
    }
    let scale = x.abs().max(y.abs()).max(z.abs());
    if scale == 0.0 {
        return 0.0;
    }
    let [x, y, z] = [x / scale, y / scale, z / scale];
    let q = x * x + y * y + z * z + rt * y * z;
    if q >= 0.0 && q.is_finite() { scale * q.sqrt() } else { f64::NAN }
}

/// Inspect the actual unquantized reference data, separate from its
/// clipped/quantized display preview and hypothetical appearance model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceMetrics {
    /// Original Illuminant C source coordinates. For calculated ideal
    /// neutrals these are the reference-white xy, including N0.
    /// Use `Self::illuminant_c_sample_xy` for stimulus chromaticity.
    pub illuminant_c_xy: [f64; 2],
    /// Raw percentage Y from the historical MgO-normalized chromatic table.
    /// None for our separately calculated ideal neutrals.
    pub raw_y_percent_mgo: Option<f64>,
    pub normalized_y_percent: f64,
    /// Bradford-adapted D65 reference XYZ on the Yw=100 scale.
    pub d65_xyz: [f64; 3],
    pub d65_lab: [f64; 3],
}
impl SourceMetrics {
    /// CIE chromaticity is undefined at a zero tristimulus sum. The
    /// ideal N0 reference still retains Illuminant C's white coordinates
    /// for the neutral construction, not a measured sample chromaticity.
    pub fn illuminant_c_sample_xy(&self) -> Option<[f64; 2]> {
        (self.normalized_y_percent > 0.0).then_some(self.illuminant_c_xy)
    }
}
fn metrics(x: f64, y: f64, raw: Option<f64>, y_fraction: f64) -> SourceMetrics {
    let adapted = adapt_c_to_d65(xyz(x, y, y_fraction));
    SourceMetrics {
        illuminant_c_xy: [x, y],
        raw_y_percent_mgo: raw,
        normalized_y_percent: y_fraction * 100.0,
        d65_xyz: adapted.map(|v| v * 100.0),
        d65_lab: xyz_lab(adapted),
    }
}
struct Atlas {
    chips: Vec<MunsellChip>,
    // Exact 8-bit displayed color's Lab, not incomparable unclipped target Lab.
    lab: Vec<Triple>,
    // Unquantized Bradford-adapted target Lab, including targets outside sRGB.
    target_lab: Vec<Triple>,
    source_metrics: Vec<SourceMetrics>,
}
static ATLAS: OnceLock<Option<Atlas>> = OnceLock::new();
fn parse_atlas(table: &str) -> Option<Atlas> {
    let mut chips = Vec::with_capacity(CHROMATIC_COUNT + NEUTRAL_COUNT);
    let mut target_lab = Vec::with_capacity(CHROMATIC_COUNT + NEUTRAL_COUNT);
    let mut source_metrics = Vec::with_capacity(CHROMATIC_COUNT + NEUTRAL_COUNT);
    // Neutrals sort first for stable tie preference, but no partial atlas is
    // published if the packaged chromatic data fail validation.
    for v in 0..=10u8 {
        let lum = neutral_y(f64::from(v)).clamp(0.0, 1.0);
        let (rgb, in_gamut) = preview(linear_rgb(xyz(C.0, C.1, lum)));
        let data = metrics(C.0, C.1, None, lum);
        target_lab.push(data.d65_lab);
        source_metrics.push(data);
        chips.push(MunsellChip { hue: None, value_tenths: 10 * v, chroma: 0, rgb, in_gamut });
    }
    let mut last = None;
    let mut seen_hues = 0u64;
    for line in table.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if chips.len() >= CHROMATIC_COUNT + NEUTRAL_COUNT {
            return None;
        }
        let mut f = line.split_ascii_whitespace();
        let h: u8 = f.next()?.parse().ok()?;
        let v: u8 = f.next()?.parse().ok()?;
        let c: u8 = f.next()?.parse().ok()?;
        let x: f64 = f.next()?.parse().ok()?;
        let y: f64 = f.next()?.parse().ok()?;
        let lum: f64 = f.next()?.parse().ok()?;
        if f.next().is_some()
            || h >= 40
            || !(10..=90).contains(&v)
            || !v.is_multiple_of(10)
            || !(2..=38).contains(&c)
            || !c.is_multiple_of(2)
        {
            return None;
        }
        if !x.is_finite()
            || !y.is_finite()
            || !lum.is_finite()
            || x < 0.0
            || y <= 0.0
            || x + y > 1.0001
            || lum <= 0.0
            || lum > 100.0
        {
            return None;
        }
        let key = (h, v, c);
        if last.is_some_and(|p| p >= key) {
            return None;
        }
        last = Some(key);
        seen_hues |= 1u64 << h;
        let (rgb, in_gamut) = source_preview(x, y, lum);
        let data = metrics(x, y, Some(lum), lum * 0.975 / 100.0);
        target_lab.push(data.d65_lab);
        source_metrics.push(data);
        chips.push(MunsellChip { hue: Some(h), value_tenths: v, chroma: c, rgb, in_gamut });
    }
    if chips.len() != CHROMATIC_COUNT + NEUTRAL_COUNT || seen_hues != (1u64 << 40) - 1 {
        return None;
    }
    let lab = chips.iter().map(|c| display_lab(c.rgb)).collect();
    Some(Atlas { chips, lab, target_lab, source_metrics })
}
fn atlas() -> Option<&'static Atlas> {
    ATLAS.get_or_init(|| parse_atlas(include_str!("munsell-real.tsv"))).as_ref()
}
/// Empty only if the embedded chromatic table failed validation.
pub fn chips() -> &'static [MunsellChip] {
    atlas().map_or(&[], |a| a.chips.as_slice())
}

/// Exact source metrics for a tabulated chip or computed neutral. No
/// values are synthesized for missing coordinates or an absent atlas.
pub fn source_metrics(index: usize) -> Option<SourceMetrics> {
    atlas()?.source_metrics.get(index).copied()
}

/// Closest in-gamut tabulated/neutral *display* color by CIEDE2000. The
/// returned distance refers to its displayed 8-bit HEX, not physical pigment.
/// Ties retain the first canonical atlas ID (neutral, then H/V/C ascending).
/// O(2745) only when the caller's RGB changes, immutable precomputed Lab.
pub fn nearest(rgb: u32) -> Option<(usize, f64)> {
    let a = atlas()?;
    let q = display_lab(rgb & 0xFF_FF_FF);
    let mut best: Option<(usize, f64)> = None;
    for (i, (c, lab)) in a.chips.iter().zip(a.lab.iter()).enumerate() {
        if !c.in_gamut {
            continue;
        }
        let d = delta_e00(q, *lab);
        if d.is_finite() && best.is_none_or(|(_, old)| d < old) {
            best = Some((i, d));
        }
    }
    best
}
/// Valid atlas always contains in-gamut neutral black. None means unavailable.
pub fn nearest_index(rgb: u32) -> Option<usize> {
    nearest(rgb).map(|(i, _)| i)
}

/// Difference between actual 8-bit sRGB displayed colors, independent of alpha.
/// This is not a measurement of physical pigment.
pub fn display_difference(rgb1: u32, rgb2: u32) -> f64 {
    delta_e00(display_lab(rgb1 & 0xFF_FF_FF), display_lab(rgb2 & 0xFF_FF_FF))
}

/// Parse a finite decimal in exact tenths, accepting only redundant trailing
/// fractional zeroes. Reject signs, exponent, non-ASCII digits, and rounding.
fn tenths(s: &str) -> Option<u16> {
    let mut pieces = s.split('.');
    let whole = pieces.next()?;
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut n = whole.parse::<u16>().ok()?.checked_mul(10)?;
    if let Some(frac) = pieces.next() {
        let mut digits = frac.bytes();
        let first = digits.next()?;
        if !first.is_ascii_digit() || !digits.all(|d| d == b'0') {
            return None;
        }
        n = n.checked_add(u16::from(first - b'0'))?;
    }
    if pieces.next().is_some() {
        return None;
    }
    Some(n)
}
fn numeric_prefix(s: &str) -> Option<(&str, &str)> {
    let end = s.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(s.len());
    if end == 0 {
        return None;
    }
    Some((s.get(..end)?, s.get(end..)?))
}
/// Maximum complete exact-notation input in bytes, shared with native editors.
pub const NOTATION_MAX_BYTES: usize = 64;

/// Exact atlas lookup; not a general continuous Munsell converter.
/// H V/C, N V[/0], compact N5, case and spacing variants, and 0BG=10G
/// boundary aliases. Valid but untabulated notations intentionally return None.
pub fn lookup_notation(input: &str) -> Option<usize> {
    // Match the single-line Find and Shadow editors before trim can
    // silently discard a line break or turn it into a token separator.
    if input.len() > NOTATION_MAX_BYTES
        || !input.is_ascii()
        || input.bytes().any(|b| b.is_ascii_control() && b != b'\t')
    {
        return None;
    }
    let upper = input.trim().to_ascii_uppercase();
    let (h, rest) = if let Some(rest) = upper.strip_prefix('N') {
        (None, rest.trim())
    } else {
        let (number, rest) = numeric_prefix(&upper)?;
        let hue = tenths(number)?;
        let rest = rest.trim_start();
        let end = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
        let family = rest.get(..end)?;
        let rest = rest.get(end..)?.trim();
        const FAMILIES: [&str; 10] = ["R", "YR", "Y", "GY", "G", "BG", "B", "PB", "P", "RP"];
        let base = FAMILIES.iter().position(|&f| f == family)? * 4;
        let page = match hue {
            0 => (base + 39) % 40,
            25 => base,
            50 => base + 1,
            75 => base + 2,
            100 => base + 3,
            _ => return None,
        };
        (Some(u8::try_from(page).ok()?), rest)
    };
    let (value, chroma) = match rest.split_once('/') {
        Some((v, c)) => (v.trim(), c.trim()),
        None if h.is_none() => (rest, ""),
        None => return None,
    };
    let v = u8::try_from(tenths(value)?).ok()?;
    let c = if h.is_none() && chroma.is_empty() {
        0
    } else {
        let n = tenths(chroma)?;
        if n % 10 != 0 {
            return None;
        }
        u8::try_from(n / 10).ok()?
    };
    if (h.is_none() && c != 0) || (h.is_some() && c == 0) {
        return None;
    }
    chips().iter().position(|chip| chip.hue == h && chip.value_tenths == v && chip.chroma == c)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reference {
    Chroma,
    Value,
    Hue,
    AdjacentHueLower,
    AdjacentHueHigher,
    OppositeHue,
    NeutralAtValue,
}

/// Real discrete atlas records only. Chroma and Value include the selected
/// anchor where applicable, sorted increasing C or V. Neutral Chroma has no
/// ladder (no hue); NeutralAtValue explicitly provides its value anchor.
/// Adjacent/opposite are hue-circle page relationships, not mixing formulas.
pub fn reference_indices(index: usize, kind: Reference) -> Vec<usize> {
    let Some(source) = chips().get(index) else {
        return Vec::new();
    };
    chips()
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let yes = match kind {
                Reference::Chroma => {
                    source.hue.is_some() && c.hue == source.hue && c.value_tenths == source.value_tenths
                }
                Reference::Value => c.hue == source.hue && c.chroma == source.chroma,
                Reference::NeutralAtValue => c.hue.is_none() && c.value_tenths == source.value_tenths,
                Reference::Hue => {
                    source.hue.is_some()
                        && c.hue.is_some()
                        && c.value_tenths == source.value_tenths
                        && c.chroma == source.chroma
                }
                Reference::AdjacentHueLower => {
                    source.hue.is_some_and(|h| c.hue == Some((h + 39) % 40))
                        && c.value_tenths == source.value_tenths
                        && c.chroma == source.chroma
                }
                Reference::AdjacentHueHigher => {
                    source.hue.is_some_and(|h| c.hue == Some((h + 1) % 40))
                        && c.value_tenths == source.value_tenths
                        && c.chroma == source.chroma
                }
                Reference::OppositeHue => {
                    source.hue.is_some_and(|h| c.hue == Some((h + 20) % 40))
                        && c.value_tenths == source.value_tenths
                        && c.chroma == source.chroma
                }
            };
            yes.then_some(i)
        })
        .collect()
}

/// Highest *strictly lower* admitted in-gamut chroma on the exact same H/V
/// leaf; None rather than silently shifting hue, value, or inventing a chip.
pub fn lower_chroma_in_gamut(index: usize) -> Option<usize> {
    let source = chips().get(index)?;
    reference_indices(index, Reference::Chroma)
        .into_iter()
        .rev()
        .find(|&i| chips().get(i).is_some_and(|c| c.in_gamut && c.chroma < source.chroma))
}

/// Closest in-gamut actual reference to the selected unquantized source
/// target. ΔE00 in Bradford-adapted D65 Lab, NOT clipped/rounded display HEX.
/// An in-gamut selected chip matches itself; out-of-gamut search may shift H/V.
/// No physical pigment, spectral, actual monitor or ink identity claim.
pub fn nearest_in_gamut_reference(index: usize) -> Option<(usize, f64)> {
    let a = atlas()?;
    let q = *a.target_lab.get(index)?;
    if a.chips.get(index)?.in_gamut {
        return Some((index, 0.0));
    }
    let mut best: Option<(usize, f64)> = None;
    for (i, (c, lab)) in a.chips.iter().zip(a.target_lab.iter()).enumerate() {
        if !c.in_gamut {
            continue;
        }
        let d = delta_e00(q, *lab);
        if d.is_finite() && best.is_none_or(|(_, old)| d < old) {
            best = Some((i, d));
        }
    }
    best
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_notation_obeys_single_line_editor_boundaries() {
        let known = lookup_notation("5R 4/6").unwrap();
        assert_eq!(lookup_notation("\t5R\t4 /\t6 "), Some(known));
        for input in ["5R\n4/6", "5R 4/6\r\n", "N\r5/", "N 5/\u{c}"] {
            assert_eq!(lookup_notation(input), None, "{input:?}");
        }
    }

    #[test]
    fn exact_notation_variants_and_all_discrete_roundtrips() {
        for (i, c) in chips().iter().enumerate() {
            assert_eq!(lookup_notation(&notation(c)), Some(i));
        }
        let known = lookup_notation("5R 4/6").unwrap();
        for q in [" 5r 4 / 6 ", "5 R 4.0/6.00", "5.00R4/6"] {
            assert_eq!(lookup_notation(q), Some(known));
        }
        for q in ["N5", "n 5/0", "N 5.00 /", "N 5/0.0"] {
            assert_eq!(lookup_notation(q), lookup_notation("N 5/"));
        }
        assert_eq!(lookup_notation("0R 4/6"), lookup_notation("10RP 4/6"));
        assert_eq!(lookup_notation("0BG 4/6"), lookup_notation("10G 4/6"));
        for q in [
            "5R 4.5/6",
            "5R 4/7",
            "6R 4/6",
            "5R 4/0",
            "N 3/2",
            "N 3.5/",
            "N 3/0x",
            "5R 4",
            "5R 4/6/2",
            "+5R 4/6",
            "5R 4e0/6",
            "5R 4/6.01",
            "5R 4/6 trailing",
            "Ｎ5",
            "7.5Y 1/38",
        ] {
            assert_eq!(lookup_notation(q), None, "{q}");
        }
    }
    #[test]
    fn source_metrics_keep_raw_and_normalized_luminance_separate() {
        let chip = source_metrics(lookup_notation("10RP 1/2").unwrap()).unwrap();
        assert_eq!(chip.illuminant_c_xy, [0.3629, 0.2710]);
        assert_eq!(chip.raw_y_percent_mgo, Some(1.2100));
        assert!((chip.normalized_y_percent - 1.17975).abs() < 1e-12);
        assert!(chip.d65_xyz.iter().all(|x| x.is_finite() && *x >= 0.0));
        assert_eq!(chip.d65_lab, atlas().unwrap().target_lab[lookup_notation("10RP 1/2").unwrap()]);
        let neutral = source_metrics(lookup_notation("N 5/").unwrap()).unwrap();
        assert_eq!(neutral.illuminant_c_xy, [C.0, C.1]);
        assert_eq!(neutral.raw_y_percent_mgo, None);
        assert!((neutral.normalized_y_percent - neutral_y(5.0) * 100.0).abs() < 1e-12);
        assert_eq!(neutral.illuminant_c_sample_xy(), Some(neutral.illuminant_c_xy));
        assert_eq!(chip.illuminant_c_sample_xy(), Some(chip.illuminant_c_xy));
        let black = source_metrics(lookup_notation("N 0/").unwrap()).unwrap();
        assert_eq!(black.illuminant_c_xy, [C.0, C.1]);
        assert_eq!(black.raw_y_percent_mgo, None);
        assert_eq!(black.normalized_y_percent, 0.0);
        assert_eq!(black.d65_xyz, [0.0; 3]);
        assert_eq!(black.illuminant_c_sample_xy(), None);
        assert!(source_metrics(usize::MAX).is_none());
    }

    #[test]
    fn actual_reference_ladders_and_missing_opposite() {
        let known = lookup_notation("5R 4/6").unwrap();
        let chroma = reference_indices(known, Reference::Chroma);
        let values = reference_indices(known, Reference::Value);
        assert!(chroma.contains(&known) && values.contains(&known));
        assert!(chroma.iter().all(|&i| chips()[i].hue == Some(1) && chips()[i].value_tenths == 40));
        assert!(values.iter().all(|&i| chips()[i].hue == Some(1) && chips()[i].chroma == 6));
        assert!(chroma.windows(2).all(|w| chips()[w[0]].chroma < chips()[w[1]].chroma));
        assert!(values.windows(2).all(|w| chips()[w[0]].value_tenths < chips()[w[1]].value_tenths));
        for (kind, q) in [
            (Reference::AdjacentHueLower, "2.5R 4/6"),
            (Reference::AdjacentHueHigher, "7.5R 4/6"),
            (Reference::OppositeHue, "5BG 4/6"),
            (Reference::NeutralAtValue, "N 4/"),
        ] {
            assert_eq!(reference_indices(known, kind), vec![lookup_notation(q).unwrap()]);
        }
        let extreme = lookup_notation("7.5PB 1/38").unwrap();
        let strip = reference_indices(extreme, Reference::Hue);
        assert!(strip.contains(&extreme));
        assert!(strip.len() < 40);
        assert!(
            strip.iter().all(|&i| chips()[i].hue.is_some() && chips()[i].value_tenths == 10 && chips()[i].chroma == 38)
        );
        assert!(strip.windows(2).all(|w| chips()[w[0]].hue < chips()[w[1]].hue));
        assert!(reference_indices(extreme, Reference::OppositeHue).is_empty());
        let neutral = lookup_notation("N 4/").unwrap();
        assert!(reference_indices(neutral, Reference::Hue).is_empty());
        assert!(reference_indices(neutral, Reference::Chroma).is_empty());
        assert!(reference_indices(neutral, Reference::OppositeHue).is_empty());
        assert_eq!(reference_indices(neutral, Reference::Value).len(), 11);
        assert!(reference_indices(usize::MAX, Reference::Value).is_empty());
    }
    #[test]
    fn target_reference_retains_unclipped_color_and_global_minimum() {
        let a = atlas().unwrap();
        let selected = lookup_notation("10RP 1/12").unwrap();
        let c = chips()[selected];
        assert!(!c.in_gamut);
        assert!(delta_e00(a.target_lab[selected], display_lab(c.rgb)) > 1.0);
        let (i, d) = nearest_in_gamut_reference(selected).unwrap();
        assert!(chips()[i].in_gamut && d > 0.0);
        for (candidate, lab) in chips().iter().zip(&a.target_lab) {
            if candidate.in_gamut {
                assert!(delta_e00(a.target_lab[selected], *lab) + 1e-10 >= d);
            }
        }
        let lower = lower_chroma_in_gamut(selected).unwrap();
        assert!(chips()[lower].in_gamut && chips()[lower].chroma < c.chroma);
        assert_eq!((chips()[lower].hue, chips()[lower].value_tenths), (c.hue, c.value_tenths));
        assert!(
            !reference_indices(selected, Reference::Chroma).into_iter().any(|j| chips()[j].in_gamut
                && chips()[j].chroma > chips()[lower].chroma
                && chips()[j].chroma < c.chroma)
        );
        assert_eq!(nearest_in_gamut_reference(i), Some((i, 0.0)));
        assert_eq!(nearest_in_gamut_reference(usize::MAX), None);
        assert_eq!(display_difference(0xFF_52002F, 0x52002F), 0.0);
        assert!(display_difference(0x52002F, 0xFF_FFFF) > 0.0);
    }
    #[test]
    fn exact_table_all_40_pages_and_neutral_axis() {
        let a = chips();
        assert_eq!(a.len(), 2745);
        let mut counts = [0; 40];
        let mut seen = std::collections::BTreeSet::new();
        for c in a {
            assert!(seen.insert((c.hue, c.value_tenths, c.chroma)));
            if let Some(h) = c.hue {
                counts[h as usize] += 1;
            }
        }
        assert!(counts.iter().all(|&n| n > 0));
        assert_eq!(counts.iter().sum::<usize>(), 2734);
        assert_eq!(hue_label(0), "2.5R");
        assert_eq!(hue_label(39), "10RP");
        assert_eq!(hue_label(40), "?");
        let n = [
            0x000000, 0x1C1C1C, 0x313131, 0x484848, 0x606060, 0x797979, 0x939393, 0xADADAD, 0xC8C8C8, 0xE3E3E3,
            0xFFFFFF,
        ];
        for (v, c) in a[..11].iter().enumerate() {
            assert_eq!(c.hue, None);
            assert_eq!(c.value_tenths, v as u8 * 10);
            assert_eq!(c.chroma, 0);
            assert_eq!(c.rgb, n[v]);
            assert!(c.in_gamut);
            assert_eq!(notation(c), format!("N {v}/"));
        }
        assert!(std::ptr::eq(a, chips()));
    }
    #[test]
    fn actual_sample_oracles_gamut_before_clip_and_no_fake_entry() {
        let find = |h, v, c| chips().iter().find(|x| x.hue == Some(h) && x.value_tenths == v && x.chroma == c).unwrap();
        let a = find(39, 10, 2);
        assert_eq!(notation(a), "10RP 1/2");
        assert_eq!(a.rgb, 0x2B151F);
        assert!(a.in_gamut);
        let b = find(39, 10, 12);
        assert_eq!(b.rgb, 0x52002F);
        assert!(!b.in_gamut);
        let c = find(13, 10, 4);
        assert_eq!(c.rgb, 0x102100);
        assert!(!c.in_gamut);
        let d = find(16, 10, 8);
        assert_eq!(d.rgb, 0x002906);
        assert!(!d.in_gamut);
        assert!(!chips().iter().any(|x| x.hue == Some(0) && x.value_tenths == 0 && x.chroma == 2));
        assert_eq!(source_preview(0.3629, 0.2710, 1.210), (0x2B151F, true));
        assert_eq!(source_preview(0.4668, 0.1514, 1.210), (0x52002F, false));
    }
    #[test]
    fn ciede2000_published_reference_pairs() {
        // Sharma, Wu, Dalal (2005) supplementary numerical controls.
        for (a, b, want) in [
            ([50.0, 2.6772, -79.7751], [50.0, 0.0, -82.7485], 2.0425),
            ([50.0, 3.1571, -77.2803], [50.0, 0.0, -82.7485], 2.8615),
            ([50.0, 2.8361, -74.0200], [50.0, 0.0, -82.7485], 3.4412),
            ([50.0, -1.3802, -84.2814], [50.0, 0.0, -82.7485], 1.0000),
            ([50.0, -1.1848, -84.8006], [50.0, 0.0, -82.7485], 1.0),
            ([50.0, -0.9009, -85.5211], [50.0, 0.0, -82.7485], 1.0),
            ([50.0, 0.0, 0.0], [50.0, -1.0, 2.0], 2.3669),
            ([50.0, -1.0, 2.0], [50.0, 0.0, 0.0], 2.3669),
            ([50.0, 2.49, -0.001], [50.0, -2.49, 0.0009], 7.1792),
            ([50.0, 2.49, -0.001], [50.0, -2.49, 0.001], 7.1792),
            ([50.0, 2.49, -0.001], [50.0, -2.49, 0.0011], 7.2195),
            ([50.0, 2.49, -0.001], [50.0, -2.49, 0.0012], 7.2195),
            ([50.0, -0.001, 2.49], [50.0, 0.0009, -2.49], 4.8045),
            ([50.0, -0.001, 2.49], [50.0, 0.001, -2.49], 4.8045),
            ([50.0, -0.001, 2.49], [50.0, 0.0011, -2.49], 4.7461),
            ([50.0, 2.5, 0.0], [50.0, 0.0, -2.5], 4.3065),
            ([50.0, 2.5, 0.0], [73.0, 25.0, -18.0], 27.1492),
            ([50.0, 2.5, 0.0], [61.0, -5.0, 29.0], 22.8977),
            ([50.0, 2.5, 0.0], [56.0, -27.0, -3.0], 31.903),
            ([50.0, 2.5, 0.0], [58.0, 24.0, 15.0], 19.4535),
            ([50.0, 2.5, 0.0], [50.0, 3.1736, 0.5854], 1.0),
            ([50.0, 2.5, 0.0], [50.0, 3.2972, 0.0], 1.0),
            ([50.0, 2.5, 0.0], [50.0, 1.8634, 0.5757], 1.0),
            ([50.0, 2.5, 0.0], [50.0, 3.2592, 0.335], 1.0),
            ([60.2574, -34.0099, 36.2677], [60.4626, -34.1751, 39.4387], 1.2644),
            ([63.0109, -31.0961, -5.8663], [62.8187, -29.7946, -4.0864], 1.263),
            ([61.2901, 3.7196, -5.3901], [61.4292, 2.248, -4.962], 1.8731),
            ([35.0831, -44.1164, 3.7933], [35.0232, -40.0716, 1.5901], 1.8645),
            ([22.7233, 20.0904, -46.694], [23.0331, 14.973, -42.5619], 2.0373),
            ([36.4612, 47.858, 18.3852], [36.2715, 50.5065, 21.2231], 1.4146),
            ([90.8027, -2.0831, 1.441], [91.1528, -1.6435, 0.0447], 1.4441),
            ([90.9257, -0.5406, -0.9208], [88.6381, -0.8985, -0.7239], 1.5381),
            ([6.7747, -0.2908, -2.4247], [5.8714, -0.0985, -2.2286], 0.6377),
            ([2.0776, 0.0795, -1.135], [0.9033, -0.0636, -0.5514], 0.9082),
        ] {
            let x = delta_e00(a, b);
            assert!((x - want).abs() < 0.0001, "{x} != {want}");
            assert!((delta_e00(b, a) - x).abs() < 1e-9);
            assert_eq!(delta_e00(a, a), 0.0);
        }
    }
    #[test]
    fn ciede2000_nonzero_tiny_norm_chroma_and_hue_seam() {
        // Independent 450-digit Sharma/Wu/Dalal arithmetic; these tiny
        // numerical values are not a visibility or instrument claim.
        for (a, b, expected) in [
            ([50., 0., 0.], [50., 0., 1e-200], 1e-200),
            ([50., 1e-200, 0.], [50., -1e-200, 0.], 3e-200),
            ([50., 1e-200, 0.], [50., 0., 1.5e-200], 2.1213203435596425e-200),
            ([50., 20., 0.], [50., 20., -1e-200], 6.615301385183898e-201),
            ([50., 20., 0.], [50., 20., 1e-200], 6.615301385183898e-201),
            ([50., 0., 20.], [50., 1e-200, 20.], 1.0898700896916e-200),
            ([0.; 3], [1e-300, 0., 0.], 5.724039867998474e-301),
            ([50., 0., 0.], [50., 1e-300, 1e-300], 1.8027756377319947e-300),
        ] {
            for (a, b) in [(a, b), (b, a)] {
                let actual = delta_e00(a, b);
                assert!(actual.is_finite() && actual > 0., "{a:?}, {b:?}");
                assert!((actual / expected - 1.0).abs() < 2e-13, "{actual:e} != {expected:e}");
                assert_eq!(delta_e00(a, a), 0.);
            }
        }
        // Near the squared-norm normal/subnormal boundary, there must be
        // neither a zero plateau nor a new application tolerance.
        for scale in [1e-150, 1e-154, 1e-160, 1e-162, 1e-200, 1e-300] {
            let actual = delta_e00([50., 0., scale], [50., 0., -scale]);
            assert!((actual / (2. * scale) - 1.).abs() < 2e-13, "{scale:e}");
        }
        let tiny = f64::from_bits(1);
        // True representable subnormals, compared in exact binary64 units.
        // Avoid half-unit ties in the oracle: the weights themselves are
        // rounded binary64, not a claim of all-real exact precision.
        for (b, bits) in [
            ([0., 0., tiny], 1),
            ([0., 2. * tiny, 0.], 3),
            ([0., tiny, tiny], 2),
            ([0., 3. * tiny, 4. * tiny], 6),
            ([tiny, 0., 0.], 1),
            ([2. * tiny, 2. * tiny, 2. * tiny], 4),
        ] {
            assert_eq!(delta_e00([0.; 3], b).to_bits(), bits);
            assert_eq!(delta_e00(b, [0.; 3]).to_bits(), bits);
        }
        assert_eq!(delta_e00([0., -0., 0.], [-0., 0., -0.]).to_bits(), 0);
    }

    #[test]
    fn ciede2000_scaled_norm_overflow_and_unsupported_inputs_not_zero() {
        // The exact correlated quadratic is 2e600: its root is representable.
        let result = ciede00_scaled_norm([1e300; 3], -1.);
        assert!((result / 1e300 - 2f64.sqrt()).abs() < 1e-14);
        assert!(ciede00_scaled_norm([f64::MAX, f64::MAX, 0.], 0.).is_infinite());
        assert!(ciede00_scaled_norm([f64::NAN, 0., 0.], 0.).is_nan());
        // Giant values outside all admitted object/display inputs can
        // overflow other model terms; do not misreport an exact match.
        assert!(delta_e00([50., 1e100, 0.], [50., 2e100, 0.]).is_nan());
        assert!(delta_e00([50., f64::NAN, 0.], [50., 0., 0.]).is_nan());
    }
    #[test]
    fn malformed_packaged_atlas_rejected_entirely() {
        let good = include_str!("munsell-real.tsv");
        assert!(parse_atlas(good).is_some());
        assert!(parse_atlas("").is_none());
        let first = good.lines().find(|line| !line.trim().is_empty() && !line.starts_with('#')).unwrap();
        // Truncate, duplicate, malformed field, non-finite, extra data, invalid H/V/C,
        // and impossible chromaticity. Each refusal concerns the complete table.
        assert!(parse_atlas(&good.replacen(first, "", 1)).is_none());
        assert!(parse_atlas(&good.replacen(first, &format!("{first}\n{first}"), 1)).is_none());
        for bad in [
            "x 10 2 .3 .3 1.2",
            "0 10 2 .3 .3 NaN",
            "0 10 2 .3 .3 1.2 extra",
            "40 10 2 .3 .3 1.2",
            "0 15 2 .3 .3 1.2",
            "0 10 40 .3 .3 1.2",
            "0 10 2 .8 .8 1.2",
        ] {
            assert!(parse_atlas(&good.replacen(first, bad, 1)).is_none());
        }
    }
    #[test]
    fn nearest_display_exact_identity_gamut_filter_and_repeat() {
        for rgb in [0x000000, 0xFFFFFF, 0x797979, 0x2B151F] {
            let (i, d) = nearest(rgb).unwrap();
            assert_eq!(chips()[i].rgb, rgb);
            assert!(chips()[i].in_gamut);
            assert!(d < 1e-10);
            assert_eq!(nearest_index(rgb), Some(i));
            assert_eq!(nearest(rgb), Some((i, d)));
        }
        for rgb in [0xFF0000, 0x00FF00, 0x0000FF, 0x52002F, 0x09281C, 0x808080] {
            let (i, d) = nearest(rgb).unwrap();
            assert!(chips()[i].in_gamut);
            assert!(d.is_finite() && d >= 0.0);
            // Independent full scan verifies global nearest, not coarse RGB buckets.
            let q = display_lab(rgb);
            for c in chips().iter().filter(|c| c.in_gamut) {
                assert!(delta_e00(q, display_lab(c.rgb)) + 1e-10 >= d);
            }
        }
    }
}
