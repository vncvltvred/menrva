//! Detached, explicitly sRGB reference pair, as in the desktop View Study.
//! No document, brush, ICC catalogue, file, renderer or authoring authority.
use menrva_core::{ViewStudy, munsell::display_difference};

pub const REFERENCE_PAIR_BASIS: &str = "Independent sRGB reference pair. Descriptive Display ΔE00, not a legibility or pass threshold.      Generic model only, not an individual's perception or a calibrated measurement.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferencePairError {
    FirstHex,
    SecondHex,
    Unavailable,
}

impl std::fmt::Display for ReferencePairError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::FirstHex => "A: enter exactly six ASCII sRGB HEX digits.",
            Self::SecondHex => "B: enter exactly six ASCII sRGB HEX digits.",
            Self::Unavailable => "Reference display difference is unavailable.",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReferencePair {
    pub mode: ViewStudy,
    /// Input codes interpreted explicitly as sRGB, not canvas/profile RGB.
    pub original_srgb: [u32; 2],
    /// The actual core reference swatch transform (nominal sRGB).
    pub model_srgb: [u32; 2],
    pub before_delta_e00: f64,
    pub after_delta_e00: f64,
}

fn parse_hex(text: &str) -> Option<u32> {
    if text.len() != 6 || !text.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(text, 16).ok()
}

impl ReferencePair {
    /// Accept the existing closed core mode. Recompute only on a valid
    /// explicit input pair/mode change. Invalid text must not inherit a
    /// previous result or silently become a default color.
    pub fn parse(mode: ViewStudy, first: &str, second: &str) -> Result<Self, ReferencePairError> {
        let a = parse_hex(first).ok_or(ReferencePairError::FirstHex)?;
        let b = parse_hex(second).ok_or(ReferencePairError::SecondHex)?;
        let original_srgb = [a, b];
        let model_srgb = original_srgb.map(|code| {
            let [_, r, g, b] = code.to_be_bytes();
            let [r, g, b] = mode.swatch([r, g, b]);
            u32::from_be_bytes([0, r, g, b])
        });
        let [x, y] = model_srgb;
        let before_delta_e00 = display_difference(a, b);
        let after_delta_e00 = display_difference(x, y);
        if !before_delta_e00.is_finite()
            || !after_delta_e00.is_finite()
            || before_delta_e00 < 0.
            || after_delta_e00 < 0.
        {
            return Err(ReferencePairError::Unavailable);
        }
        Ok(Self {
            mode,
            original_srgb,
            model_srgb,
            before_delta_e00,
            after_delta_e00,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_ascii_inputs_keep_codes_and_normal_is_identity() -> Result<(), ReferencePairError> {
        let pair = ReferencePair::parse(ViewStudy::Off, "0e47E9", "F0Aa01")?;
        assert_eq!(pair.original_srgb, [0x0e47e9, 0xf0aa01]);
        assert_eq!(pair.model_srgb, pair.original_srgb);
        assert_eq!(pair.before_delta_e00, display_difference(0x0e47e9, 0xf0aa01));
        assert!(pair.before_delta_e00 > 0.);
        assert_eq!(pair.after_delta_e00, pair.before_delta_e00);
        for value in ["", "fff", "0000000", "#ff0000", " 00000", "00000\n", "１２３", "00000G"] {
            assert_eq!(
                ReferencePair::parse(ViewStudy::Off, value, "000000"),
                Err(ReferencePairError::FirstHex)
            );
            assert_eq!(
                ReferencePair::parse(ViewStudy::Off, "000000", value),
                Err(ReferencePairError::SecondHex)
            );
        }
        Ok(())
    }

    #[test]
    fn actual_published_machado_and_munsell_swatch_oracles() -> Result<(), ReferencePairError> {
        // Saturated primaries from the existing shipped independent published-
        // matrix goldens, discriminating encoded-vs-linear transform, wrong
        // mode and wrong channel routing without reconstructing the transform.
        let cases = [
            (ViewStudy::Protan50, [0xb45600, 0xd7ed00]),
            (ViewStudy::Protan100, [0x6d5f00, 0xffe500]),
            (ViewStudy::Deutan50, [0xc37600, 0xcde52e]),
            (ViewStudy::Deutan100, [0xa39000, 0xefd63a]),
            (ViewStudy::Tritan50, [0xff0013, 0x2efa89]),
            (ViewStudy::Tritan100, [0xff000f, 0x00f7d9]),
        ];
        for (mode, expected) in cases {
            let pair = ReferencePair::parse(mode, "FF0000", "00FF00")?;
            assert_eq!(pair.mode, mode);
            assert_eq!(pair.original_srgb, [0xff0000, 0x00ff00]);
            assert_eq!(pair.model_srgb, expected);
            let [a, b] = expected;
            assert_eq!(pair.before_delta_e00, display_difference(0xff0000, 0x00ff00));
            assert_eq!(pair.after_delta_e00, display_difference(a, b));
        }
        let band = ReferencePair::parse(ViewStudy::Value5, "3C3C3C", "BBBBBB")?;
        // Shipped Value5.reference(1)/(3): N2.5 and N7.5 -> codes 60/187.
        assert_eq!(band.model_srgb, [0x3c3c3c, 0xbbbbbb]);
        Ok(())
    }

    #[test]
    fn pair_order_and_coincident_colors_use_actual_closed_mode() -> Result<(), ReferencePairError> {
        for mode in ViewStudy::ALL {
            let original = ReferencePair::parse(mode, "B83F31", "31D0AA")?;
            let inverse = ReferencePair::parse(mode, "31D0AA", "B83F31")?;
            let [a, b] = original.model_srgb;
            assert_eq!(inverse.model_srgb, [b, a]);
            // CIEDE2000 is symmetric; compare against the actual opposite
            // argument order, not an assumed exact floating symmetry.
            assert_eq!(inverse.after_delta_e00, display_difference(b, a));
            let same = ReferencePair::parse(mode, "A05BCD", "A05BCD")?;
            assert_eq!(same.before_delta_e00, 0.);
            assert_eq!(same.after_delta_e00, 0.);
        }
        Ok(())
    }
}
