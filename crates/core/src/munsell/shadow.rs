//! Two deliberately different reference-planning routes. Neither predicts
//! actual paint, an illuminant spectrum, reflected light or observer appearance.
//!
//! Centore, Consistent Shadow Values for Painters (2013), pp. 9–10:
//! common scalar on the same illuminant SPD and matte reflectance gives
//! Y_shadow = k Y_lit. The relative source normalization stays fixed.
//! Centore, Shadow Colours for Painters (2013), pp. 5–6: approximate V/C line
//! toward a virtual neutral at V=-1. Shadow Series in the Munsell System
//! (2011/2013) reports intercept variation and slight hue shifts; the artist
//! rule below is fixed and same-hue by choice, not a continuous inversion.
//! References: https://munsellcolorscienceforpainters.com/ConsistentShadowValuesForPaintersLowRes.pdf
//! https://www.munsellcolorscienceforpainters.com/ShadowColoursForPainters.pdf
//! https://www.munsellcolorscienceforpainters.com/ColourSciencePapers/ShadowSeriesInTheMunsellSystem.pdf
//! Existing corrected value scale: Centore, Open-Source Inversion (2011), Eq 12;
//! Newhall/Nickerson/Judd, JOSA 33 (1943), pp. 385–418, MgO normalization.
//! https://www.munsellcolorscienceforpainters.com/ColourSciencePapers/OpenSourceInverseRenotationArticle.pdf
//! https://doi.org/10.1364/JOSA.33.000385
use super::{XYZ_TO_RGB, atlas, chips, delta_e00, mul, neutral_y, preview, source_metrics, xyz_lab};

pub const MAX_LIGHTS: usize = 12;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    UnknownReference,
    InvalidRatio,
    BlackAnchor,
    BrighterShadow,
    InvalidValue,
    TooManyLights,
    MissingCandidate,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::UnknownReference => "Use an exact admitted Munsell reference.",
            Self::InvalidRatio => "Relative neutral intensity ratio must be finite and between 0 and 1.",
            Self::BlackAnchor => "Zero-Y light reference cannot define a ratio.",
            Self::BrighterShadow => "Shadow anchor cannot exceed light anchor Y.",
            Self::InvalidValue => {
                "Use finite target V between 1 and lit V for chromatic studies, or 0 and lit V for neutral studies."
            }
            Self::TooManyLights => "Choose one to twelve distinct actual light references.",
            Self::MissingCandidate => "No eligible actual reference in the atlas.",
        })
    }
}
impl std::error::Error for Error {}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RatioAnchor {
    pub light: usize,
    pub shadow: usize,
    pub ratio: f64,
}
/// Calculate common neutral intensity factor from two actual source Y_C
/// values under unchanged white normalization. No display RGB averaging.
pub fn anchor_ratio(light: usize, shadow: usize) -> Result<RatioAnchor, Error> {
    let a = source_metrics(light).ok_or(Error::UnknownReference)?.normalized_y_percent;
    let b = source_metrics(shadow).ok_or(Error::UnknownReference)?.normalized_y_percent;
    if a <= 0. {
        return Err(Error::BlackAnchor);
    }
    if b > a {
        return Err(Error::BrighterShadow);
    }
    Ok(RatioAnchor { light, shadow, ratio: b / a })
}
/// Existing corrected ASTM polynomial, not an invented neutral table or
/// uncorrected MgO reference. Continuous *equivalent V number* only.
pub fn neutral_equivalent_value(y_percent: f64) -> Option<f64> {
    if !y_percent.is_finite() || !(0.0..=100.0).contains(&y_percent) {
        return None;
    }
    if y_percent == 0. {
        return Some(0.);
    }
    if y_percent == 100. {
        return Some(10.);
    }
    let (mut lo, mut hi) = (0., 10.);
    let goal = y_percent / 100.;
    for _ in 0..64 {
        let mid = (lo + hi) * 0.5;
        if neutral_y(mid) < goal {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some((lo + hi) * 0.5)
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Match {
    pub index: usize,
    /// CIEDE2000 between ideal stimulus and actual unquantized D65 target.
    /// Not ΔE of two displayed RGBs or physical paint measurement.
    pub source_delta_e00: f64,
    pub normalized_y_percent: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RatioRow {
    pub light: usize,
    pub ratio: f64,
    pub light_normalized_y_percent: f64,
    pub shadow_normalized_y_percent: f64,
    /// Illuminant C xy unchanged by a nonzero uniform intensity factor.
    /// Undefined for zero XYZ; no fabricated chromatic black.
    pub illuminant_c_xy: Option<[f64; 2]>,
    pub neutral_equivalent_value: f64,
    pub d65_xyz: [f64; 3],
    pub d65_lab: [f64; 3],
    /// Optional synthetic *stimulus display preview*, never an atlas chip.
    /// None when not in sRGB; no silently clipped approximation.
    pub ideal_srgb: Option<u32>,
    pub closest: Match,
    pub closest_in_gamut: Match,
}
fn best_matches(target: [f64; 3]) -> Result<(Match, Match), Error> {
    let a = atlas().ok_or(Error::MissingCandidate)?;
    let (mut all, mut gamut): (Option<Match>, Option<Match>) = (None, None);
    for (i, (c, &lab)) in a.chips.iter().zip(&a.target_lab).enumerate() {
        let d = delta_e00(target, lab);
        if !d.is_finite() {
            continue;
        }
        let m = Match {
            index: i,
            source_delta_e00: d,
            normalized_y_percent: a.source_metrics.get(i).ok_or(Error::MissingCandidate)?.normalized_y_percent,
        };
        if all.is_none_or(|v| d < v.source_delta_e00) {
            all = Some(m);
        }
        if c.in_gamut && gamut.is_none_or(|v| d < v.source_delta_e00) {
            gamut = Some(m);
        }
    }
    Ok((all.ok_or(Error::MissingCandidate)?, gamut.ok_or(Error::MissingCandidate)?))
}
pub fn ratio_row(light: usize, ratio: f64) -> Result<RatioRow, Error> {
    if !ratio.is_finite() || !(0.0..=1.0).contains(&ratio) {
        return Err(Error::InvalidRatio);
    }
    let src = source_metrics(light).ok_or(Error::UnknownReference)?;
    let ys = src.normalized_y_percent * ratio;
    let (d65_xyz, d65_lab, ideal_srgb) = if ratio == 1. {
        // Unity is the exact admitted source, including its original
        // unquantized Lab and its actual gamut admission. Multiplying
        // the original normalized XYZ by 100 and then dividing back
        // can perturb the Lab bits; do not re-derive a competing source.
        let chip = chips().get(light).ok_or(Error::UnknownReference)?;
        (src.d65_xyz, src.d65_lab, chip.in_gamut.then_some(chip.rgb))
    } else {
        let d65_xyz = src.d65_xyz.map(|v| v * ratio);
        // Already Bradford-adapted: no duplicate chromatic adaptation
        // or MgO correction, and no nonlinear 8-bit code multiplication.
        let xyz = d65_xyz.map(|v| v / 100.);
        let d65_lab = xyz_lab(xyz);
        let (ideal, gamut) = preview(mul(XYZ_TO_RGB, xyz));
        (d65_xyz, d65_lab, gamut.then_some(ideal))
    };
    let (mut closest, mut closest_in_gamut) = best_matches(d65_lab)?;
    // Unity is exactly the actual selected source, not a competing tie.
    if ratio == 1. {
        closest = Match { index: light, source_delta_e00: 0., normalized_y_percent: src.normalized_y_percent };
        if chips().get(light).is_some_and(|c| c.in_gamut) {
            closest_in_gamut = closest;
        }
    }
    let neutral_equivalent_value = neutral_equivalent_value(ys).ok_or(Error::MissingCandidate)?;
    Ok(RatioRow {
        light,
        ratio,
        light_normalized_y_percent: src.normalized_y_percent,
        shadow_normalized_y_percent: ys,
        illuminant_c_xy: (ys > 0.).then_some(src.illuminant_c_xy),
        neutral_equivalent_value,
        d65_xyz,
        d65_lab,
        ideal_srgb,
        closest,
        closest_in_gamut,
    })
}
/// Same exact ratio applied to a bounded set of distinct actual lit refs.
/// Returns no partial result on malformed input.
pub fn ratio_plan(lights: &[usize], ratio: f64) -> Result<Vec<RatioRow>, Error> {
    if lights.is_empty()
        || lights.len() > MAX_LIGHTS
        || lights.iter().enumerate().any(|(i, l)| lights.iter().take(i).any(|v| v == l))
    {
        return Err(Error::TooManyLights);
    }
    if lights.iter().any(|&i| chips().get(i).is_none()) {
        return Err(Error::UnknownReference);
    }
    lights.iter().map(|&i| ratio_row(i, ratio)).collect()
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeuristicMatch {
    pub index: usize,
    /// Actual chip minus nominal target; signed V/C axis errors, not ΔE.
    pub value_error: f64,
    pub chroma_error: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeuristicRow {
    pub light: usize,
    pub hue: Option<u8>,
    pub target_value: f64,
    pub target_chroma: f64,
    pub closest: HeuristicMatch,
    pub closest_in_gamut: HeuristicMatch,
}
/// A paper-inspired artist gesture: V/C line towards virtual (V=-1,C=0).
/// No actual sample at -1, and no chromatic value below 1 in this atlas.
/// Nominal coordinates are targets, not physical stimulus/spectral claims.
/// Reference search prioritizes V error, then C error, then darker/lower C
/// and canonical ID. Same hue or neutral only; no lighter/more chromatic
/// actual choice than the lit reference. This metric is not perceptual ΔE.
pub fn heuristic_row(light: usize, target_value: f64) -> Result<HeuristicRow, Error> {
    let lit = chips().get(light).ok_or(Error::UnknownReference)?;
    let lv = f64::from(lit.value_tenths) / 10.;
    let minimum = if lit.hue.is_some() { 1. } else { 0. };
    if !target_value.is_finite() || target_value < minimum || target_value > lv {
        return Err(Error::InvalidValue);
    }
    let target_chroma = f64::from(lit.chroma) * (target_value + 1.) / (lv + 1.);
    type HeuristicKey = (f64, f64, u8, u8, usize);
    type RankedHeuristicMatch = (HeuristicKey, HeuristicMatch);
    let mut any: Option<RankedHeuristicMatch> = None;
    let mut gamut: Option<RankedHeuristicMatch> = None;
    for (i, c) in chips().iter().enumerate() {
        if (c.hue.is_some() && c.hue != lit.hue) || c.value_tenths > lit.value_tenths || c.chroma > lit.chroma {
            continue;
        }
        let value_error = f64::from(c.value_tenths) / 10. - target_value;
        let chroma_error = f64::from(c.chroma) - target_chroma;
        let key = (value_error.abs(), chroma_error.abs(), c.value_tenths, c.chroma, i);
        let better = |old: &RankedHeuristicMatch| key < old.0;
        let item = (key, HeuristicMatch { index: i, value_error, chroma_error });
        if any.as_ref().is_none_or(better) {
            any = Some(item);
        }
        if c.in_gamut && gamut.as_ref().is_none_or(better) {
            gamut = Some(item);
        }
    }
    Ok(HeuristicRow {
        light,
        hue: lit.hue,
        target_value,
        target_chroma,
        closest: any.ok_or(Error::MissingCandidate)?.1,
        closest_in_gamut: gamut.ok_or(Error::MissingCandidate)?.1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::munsell::lookup_notation;
    fn i(s: &str) -> usize {
        lookup_notation(s).unwrap()
    }
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}")
    }
    #[test]
    fn munsell_shadow_common_source_y_ratio_and_exact_neutral_equivalent() {
        let receipt = anchor_ratio(i("N8"), i("N5")).unwrap();
        near(receipt.ratio, 0.33446664929082826);
        let source = [i("N8"), i("5R 6/8"), i("5GY 5/4")];
        let rows = ratio_plan(&source, receipt.ratio).unwrap();
        for r in &rows {
            let original = source_metrics(r.light).unwrap();
            near(r.shadow_normalized_y_percent / original.normalized_y_percent, receipt.ratio);
            for (x, y) in r.d65_xyz.iter().zip(original.d65_xyz) {
                near(*x, receipt.ratio * y);
            }
            assert_eq!(r.illuminant_c_xy, Some(original.illuminant_c_xy));
            near(neutral_y(r.neutral_equivalent_value) * 100., r.shadow_normalized_y_percent);
            assert!(chips()[r.closest_in_gamut.index].in_gamut);
            assert!(r.closest.source_delta_e00 <= r.closest_in_gamut.source_delta_e00);
        }
        near(rows[0].neutral_equivalent_value, 5.);
        assert_eq!(rows[0].closest.index, i("N5"));
        assert!(rows[0].closest.source_delta_e00 < 1e-8);
        assert!(rows[1].closest.index != source[1]);
        let half = ratio_row(i("N8"), 0.5).unwrap().ideal_srgb.unwrap() & 255;
        assert!(half > (chips()[i("N8")].rgb & 255) / 2, "never multiply nonlinear 8-bit codes");
    }
    #[test]
    fn munsell_shadow_zero_unity_outside_and_exact_unclipped_match() {
        let bad = chips().iter().position(|c| !c.in_gamut).unwrap();
        let source = source_metrics(bad).unwrap();
        let one = ratio_row(bad, 1.).unwrap();
        assert_eq!(one.closest.index, bad);
        assert_eq!(one.closest.source_delta_e00, 0.);
        assert_eq!(one.ideal_srgb, None);
        assert_eq!(one.d65_xyz, source.d65_xyz);
        let zero = ratio_row(bad, 0.).unwrap();
        assert_eq!(zero.d65_xyz, [0.; 3]);
        assert_eq!(zero.illuminant_c_xy, None);
        assert_eq!(zero.ideal_srgb, Some(0));
        assert_eq!(zero.closest.index, i("N0"));
        let partial = ratio_row(bad, 0.37).unwrap();
        let a = atlas().unwrap();
        for (idx, &lab) in a.target_lab.iter().enumerate() {
            let d = delta_e00(partial.d65_lab, lab);
            assert!(partial.closest.source_delta_e00 <= d + 1e-12);
            if a.chips[idx].in_gamut {
                assert!(partial.closest_in_gamut.source_delta_e00 <= d + 1e-12);
            }
        }
        for ratio in [f64::NAN, f64::INFINITY, -0.001, 1.0001] {
            assert_eq!(ratio_row(bad, ratio), Err(Error::InvalidRatio));
        }
        assert_eq!(anchor_ratio(i("N0"), i("N0")), Err(Error::BlackAnchor));
        assert_eq!(anchor_ratio(i("N5"), i("N8")), Err(Error::BrighterShadow));
        assert_eq!(ratio_plan(&[bad, bad], 0.5), Err(Error::TooManyLights));
        assert_eq!(ratio_plan(&[bad, usize::MAX], 0.5), Err(Error::UnknownReference));
    }

    #[test]
    fn munsell_shadow_unity_exact_source_bits_and_genuine_gamut_transition() {
        // Find a genuine admitted source for which the former XYZ100
        // round-trip changes a Lab bit. Discovery uses the actual atlas
        // and pinned platform arithmetic, not a fabricated target or
        // assumptions about a particular libm rounding implementation.
        let witness = chips()
            .iter()
            .enumerate()
            .find_map(|(index, _)| {
                let src = source_metrics(index).unwrap();
                let former = xyz_lab(src.d65_xyz.map(|v| v / 100.));
                (former.map(f64::to_bits) != src.d65_lab.map(f64::to_bits)).then_some(index)
            })
            .expect("original XYZ100 to XYZ1 round-trip must distinguish a real source");
        let edge = i("7.5G 9/10");
        for index in [witness, i("2.5R 1/2"), i("N0"), i("N5"), i("N10"), edge] {
            let src = source_metrics(index).unwrap();
            let chip = chips()[index];
            let row = ratio_row(index, 1.).unwrap();
            assert_eq!(row.d65_xyz.map(f64::to_bits), src.d65_xyz.map(f64::to_bits));
            assert_eq!(row.d65_lab.map(f64::to_bits), src.d65_lab.map(f64::to_bits));
            assert_eq!(row.light_normalized_y_percent.to_bits(), src.normalized_y_percent.to_bits());
            assert_eq!(row.shadow_normalized_y_percent.to_bits(), src.normalized_y_percent.to_bits());
            assert_eq!(row.illuminant_c_xy, src.illuminant_c_sample_xy());
            assert_eq!(row.closest.index, index);
            assert_eq!(row.closest.source_delta_e00.to_bits(), 0_f64.to_bits());
            assert_eq!(row.ideal_srgb, chip.in_gamut.then_some(chip.rgb));
            assert!(chips()[row.closest_in_gamut.index].in_gamut);
            if chip.in_gamut {
                assert_eq!(row.closest_in_gamut, row.closest);
            }
        }
        let src = source_metrics(edge).unwrap();
        assert_eq!(src.illuminant_c_xy, [0.2545, 0.3855]);
        assert_eq!(src.raw_y_percent_mgo, Some(78.66));
        assert!(!chips()[edge].in_gamut);
        assert_eq!(chips()[edge].rgb, 0x49ffc7); // clipped atlas source, not an ideal preview.
        // Independent Bradford/linear-sRGB calculation from the literal
        // source row: unity green > 1, while 99% is genuinely in range.
        let lin = mul(XYZ_TO_RGB, src.d65_xyz.map(|v| v / 100.));
        near(lin[1], 1.000293863158271);
        let below = ratio_row(edge, 0.99).unwrap();
        let unity = ratio_row(edge, 1.).unwrap();
        near(mul(XYZ_TO_RGB, below.d65_xyz.map(|v| v / 100.))[1], 0.9902909245266883);
        assert_eq!(below.ideal_srgb, Some(0x48fec6));
        assert_eq!(unity.ideal_srgb, None);
        assert_eq!(below.d65_xyz.map(f64::to_bits), src.d65_xyz.map(|v| (v * 0.99).to_bits()));
        assert_eq!(below.d65_lab.map(f64::to_bits), xyz_lab(below.d65_xyz.map(|v| v / 100.)).map(f64::to_bits));
        assert_eq!(ratio_row(edge, 0.99).unwrap(), below);
        // The existing admitted signed-zero input and original arithmetic
        // keep their own IEEE identity; unity is the only special route.
        for factor in [0.0_f64, -0.0_f64] {
            let row = ratio_row(edge, factor).unwrap();
            let expected_xyz = src.d65_xyz.map(|v| v * factor);
            assert_eq!(row.ratio.to_bits(), factor.to_bits());
            assert_eq!(row.shadow_normalized_y_percent.to_bits(), (src.normalized_y_percent * factor).to_bits());
            assert_eq!(row.d65_xyz.map(f64::to_bits), expected_xyz.map(f64::to_bits));
            assert_eq!(row.d65_lab.map(f64::to_bits), xyz_lab(expected_xyz.map(|v| v / 100.)).map(f64::to_bits));
            assert!(row.illuminant_c_xy.is_none());
            assert_eq!(row.ideal_srgb, Some(0));
            assert_eq!(row.closest.index, i("N0"));
        }
        eprintln!(
            "NATIVE MUNSELL SHADOW EXACT UNITY SOURCE, GENUINE OUTSIDE GAMUT TRANSITION AND SIGNED ZERO EXECUTED"
        );
    }

    #[test]
    fn munsell_shadow_artist_line_is_different_from_scaled_xyz() {
        let light = i("10B 7/12");
        let r = heuristic_row(light, 4.).unwrap();
        near(r.target_chroma, 7.5);
        assert_eq!(r.hue, chips()[light].hue);
        let actual = chips()[r.closest.index];
        assert_eq!(r.closest.index, i("10B 4/8"));
        near(source_metrics(light).unwrap().normalized_y_percent, 41.9835);
        assert_eq!(actual.value_tenths, 40);
        assert!(actual.chroma <= 12);
        assert!(actual.hue == r.hue || actual.hue.is_none());
        let one = heuristic_row(light, 7.).unwrap();
        assert_eq!(one.closest.index, light);
        assert_eq!(heuristic_row(light, 0.), Err(Error::InvalidValue));
        assert_eq!(heuristic_row(light, 7.1), Err(Error::InvalidValue));
        let neutral = heuristic_row(i("N7"), 0.).unwrap();
        assert_eq!(neutral.target_chroma, 0.);
        assert_eq!(neutral.closest.index, i("N0"));
        let ideal = anchor_ratio(i("N7"), i("N4")).unwrap();
        let physical = ratio_row(light, ideal.ratio).unwrap();
        // One is a normalized stimulus target; the other an independent HVC
        // target. Their numeric outputs aren't asserted to identify a pigment.
        assert!(physical.neutral_equivalent_value > 3.99 && physical.neutral_equivalent_value < 4.01);
        assert!(r.closest_in_gamut.index != usize::MAX && chips()[r.closest_in_gamut.index].in_gamut);
        // Independent vectorized colorimetric oracle: these two routes really
        // diverge at the same nominal dark value on an admitted yellow-green.
        let green = i("5GY 5/4");
        let factor = anchor_ratio(i("N5"), i("N3")).unwrap().ratio;
        let physical = ratio_row(green, factor).unwrap();
        let artist = heuristic_row(green, 3.).unwrap();
        assert_eq!(physical.closest.index, i("5GY 3/4"));
        assert_eq!(artist.closest.index, i("5GY 3/2"));
        assert!((physical.closest.source_delta_e00 - 3.365851606).abs() < 1e-5);
    }
}
