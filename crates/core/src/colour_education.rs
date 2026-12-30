//! Read-only color-reference education. The Munsell part uses the
//! exact sparse packaged atlas, not rotated display RGB. The layer
//! part compares two explicitly different source-over calculations
//! for opaque sRGB display backgrounds, not real paint chemistry or
//! the document's own blend/compositing implementation.
use crate::munsell::{chips, hue_label};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HarmonyPattern {
    Complementary,
    SplitComplementary,
    Analogous,
    Triadic,
    Tetradic,
}
impl HarmonyPattern {
    /// Forty ordered Munsell pages, not a claim that a page equals
    /// an actual angle in a perceptual or HSB color space. Angles are
    /// the geometric pattern's nominal divisions rounded to a page:
    /// 30° -> 3, 150°/210° -> 17/23, 120°/240° -> 13/27.
    /// Opposite and four-way choices are exact integer page divisions.
    pub fn page_offsets(self) -> &'static [i8] {
        match self {
            Self::Complementary => &[20],
            Self::SplitComplementary => &[17, 23],
            Self::Analogous => &[-3, 3],
            Self::Triadic => &[13, 27],
            Self::Tetradic => &[10, 20, 30],
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HarmonyTarget {
    pub page_offset: i8,
    pub hue: u8,
    pub value_tenths: u8,
    pub chroma: u8,
    /// Exact same-V/C sample at the target page. None represents a
    /// real hole in the atlas, NOT a lower-chroma or RGB substitute.
    pub sample: Option<usize>,
}
impl HarmonyTarget {
    pub fn target_notation(self) -> String {
        let v = if self.value_tenths.is_multiple_of(10) {
            (self.value_tenths / 10).to_string()
        } else {
            format!("{}.{}", self.value_tenths / 10, self.value_tenths % 10)
        };
        format!("{} {v}/{}", hue_label(self.hue), self.chroma)
    }
}
/// The anchor is a real atlas ID, possibly outside sRGB. A neutral or
/// invalid anchor has no hue family at all and returns None. Each
/// distinct requested page is represented even when the sample is
/// missing. No changes to the canonical atlas, display gamut or RGB.
pub fn harmony_targets(anchor: usize, pattern: HarmonyPattern) -> Option<Vec<HarmonyTarget>> {
    let source = chips().get(anchor)?;
    let h = source.hue?;
    Some(
        pattern
            .page_offsets()
            .iter()
            .map(|&page_offset| {
                let hue = (i16::from(h) + i16::from(page_offset)).rem_euclid(40) as u8;
                let key = (Some(hue), source.value_tenths, source.chroma);
                // The immutable atlas validates ascending canonical H/V/C
                // coordinates, with the sorted neutral spine first.
                let sample = chips().binary_search_by_key(&key, |c| (c.hue, c.value_tenths, c.chroma)).ok();
                HarmonyTarget { page_offset, hue, value_tenths: source.value_tenths, chroma: source.chroma, sample }
            })
            .collect(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerComparison {
    pub foreground: u32,
    pub background: u32,
    pub opacity_percent: u8,
    pub encoded: u32,
    pub linear: u32,
}
pub(crate) fn decode(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}
pub(crate) fn encode(c: f64) -> f64 {
    if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}
fn byte(rgb: u32, shift: u32) -> u32 {
    (rgb >> shift) & 255
}
fn pack([r, g, b]: [u32; 3]) -> u32 {
    (r << 16) | (g << 8) | b
}
/// Source-over of one uniform selected display color with alpha
/// opacity_percent/100 on an explicitly opaque sRGB background.
///
/// Encoded: interpolate encoded sRGB channel codes, round to nearest.
/// Linear: decode the standard sRGB transfer function, source-over in
/// linear light, encode back and round. Output alpha is 1 in both cases
/// because background alpha is 1. This is not an engine pixel result,
/// an ICC proof, real physical layer measurement or pigment mixture.
pub fn compare_over(foreground: u32, background: u32, opacity_percent: u8) -> Option<LayerComparison> {
    if foreground > 0xff_ffff || background > 0xff_ffff || opacity_percent > 100 {
        return None;
    }
    let n = u32::from(opacity_percent);
    let a = f64::from(n) / 100.;
    let encoded = pack([16, 8, 0].map(|s| (byte(foreground, s) * n + byte(background, s) * (100 - n) + 50) / 100));
    let linear = pack([16, 8, 0].map(|s| {
        if n == 0 {
            return byte(background, s);
        }
        if n == 100 {
            return byte(foreground, s);
        }
        let f = decode(f64::from(byte(foreground, s)) / 255.);
        let b = decode(f64::from(byte(background, s)) / 255.);
        (255. * encode((f * a + b * (1. - a)).clamp(0., 1.)).clamp(0., 1.)).round() as u32
    }));
    Some(LayerComparison { foreground, background, opacity_percent, encoded, linear })
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::munsell::{CHROMATIC_COUNT, NEUTRAL_COUNT, lookup_notation, notation};
    const PATTERNS: [HarmonyPattern; 5] = [
        HarmonyPattern::Complementary,
        HarmonyPattern::SplitComplementary,
        HarmonyPattern::Analogous,
        HarmonyPattern::Triadic,
        HarmonyPattern::Tetradic,
    ];
    #[test]
    fn colour_education_harmony_sparse_all_actual_sources_no_interpolation() {
        let mut missing = 0;
        let mut outside = 0;
        let mut inside = 0;
        assert_eq!(chips().len(), CHROMATIC_COUNT + NEUTRAL_COUNT);
        assert!(harmony_targets(chips().len(), HarmonyPattern::Analogous).is_none());
        for (index, source) in chips().iter().enumerate() {
            for kind in PATTERNS {
                let Some(h) = source.hue else {
                    assert!(harmony_targets(index, kind).is_none());
                    continue;
                };
                let result = harmony_targets(index, kind).unwrap();
                assert_eq!(result.len(), kind.page_offsets().len());
                let mut seen = std::collections::BTreeSet::new();
                for (row, offset) in result.iter().zip(kind.page_offsets()) {
                    let hue = (i16::from(h) + i16::from(*offset)).rem_euclid(40) as u8;
                    assert_eq!(
                        (row.hue, row.value_tenths, row.chroma, row.page_offset),
                        (hue, source.value_tenths, source.chroma, *offset)
                    );
                    assert_ne!(row.hue, h);
                    assert!(seen.insert(hue));
                    let independently_found = chips()
                        .iter()
                        .enumerate()
                        .find(|(_, c)| {
                            c.hue == Some(hue) && c.value_tenths == source.value_tenths && c.chroma == source.chroma
                        })
                        .map(|(i, _)| i);
                    assert_eq!(row.sample, independently_found);
                    assert_eq!(lookup_notation(&row.target_notation()), independently_found);
                    if let Some(i) = row.sample {
                        let c = &chips()[i];
                        assert_eq!(row.target_notation(), notation(c));
                        if c.in_gamut {
                            inside += 1;
                        } else {
                            outside += 1;
                        }
                    } else {
                        missing += 1;
                    }
                }
            }
        }
        assert!(missing > 0 && outside > 0 && inside > 0);
        println!("Actual harmony rows: present in sRGB {inside}, outside sRGB {outside}, missing {missing}");
    }
    #[test]
    fn colour_education_harmony_page_offsets_and_wrapping() {
        assert_eq!(HarmonyPattern::Complementary.page_offsets(), &[20]);
        assert_eq!(HarmonyPattern::SplitComplementary.page_offsets(), &[17, 23]);
        assert_eq!(HarmonyPattern::Analogous.page_offsets(), &[-3, 3]);
        assert_eq!(HarmonyPattern::Triadic.page_offsets(), &[13, 27]);
        assert_eq!(HarmonyPattern::Tetradic.page_offsets(), &[10, 20, 30]);
        let anchor = lookup_notation("10RP 5/2").unwrap();
        let rows = harmony_targets(anchor, HarmonyPattern::Analogous).unwrap();
        assert_eq!(rows.iter().map(|x| x.hue).collect::<Vec<_>>(), vec![36, 2]);
        assert!(rows.iter().all(|x| x.value_tenths == 50 && x.chroma == 2));
    }
    #[test]
    fn colour_education_layer_endpoints_and_distinct_analytic_midpoints() {
        assert!(compare_over(0x100_0000, 0, 50).is_none());
        assert!(compare_over(0, 0x100_0000, 50).is_none());
        assert!(compare_over(0, 0, 101).is_none());
        let gray = compare_over(0xffffff, 0, 50).unwrap();
        assert_eq!((gray.encoded, gray.linear), (0x808080, 0xbcbcbc));
        let purple = compare_over(0xff0000, 0x0000ff, 50).unwrap();
        assert_eq!((purple.encoded, purple.linear), (0x800080, 0xbc00bc));
        for f in [0, 0xffffff, 0x123456, 0xff0000, 0x000aff] {
            for b in [0, 0xffffff, 0x12ab34, 0xff00ff, 0xffaaaa] {
                let low = compare_over(f, b, 0).unwrap();
                let high = compare_over(f, b, 100).unwrap();
                assert_eq!((low.encoded, low.linear), (b, b));
                assert_eq!((high.encoded, high.linear), (f, f));
                let mut previous = low;
                for n in 1..=100 {
                    let now = compare_over(f, b, n).unwrap();
                    assert_eq!((now.foreground, now.background, now.opacity_percent), (f, b, n));
                    for s in [16, 8, 0] {
                        for (code, last) in [(now.encoded, previous.encoded), (now.linear, previous.linear)] {
                            let c = byte(code, s);
                            let was = byte(last, s);
                            let start = byte(b, s);
                            let end = byte(f, s);
                            assert!((start.min(end)..=start.max(end)).contains(&c));
                            assert!(if end >= start { c >= was } else { c <= was });
                        }
                    }
                    previous = now;
                }
            }
            for n in 0..=100 {
                let p = compare_over(f, f, n).unwrap();
                assert_eq!((p.encoded, p.linear), (f, f));
            }
        }
    }
}
