//! Detached colour evidence. No reference to a session or paint setter.
use menrva_core::{
    munsell::{self, MunsellChip, SourceMetrics},
    viewing_conditions::{self, Appearance, ViewingConditions},
};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColourError {
    InvalidRgb,
    MissingPalette,
    EmptySwatch,
    InvalidReference,
    InvalidConditions,
    ClippedPreview,
    NoSelection,
    ChangedOwner,
    PaintLayerRequired,
    Busy,
    Unconfirmed,
}

impl fmt::Display for ColourError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidRgb => "RGB must have three finite channels between 0 and 1.",
            Self::MissingPalette => "This palette is unavailable.",
            Self::EmptySwatch => "Choose a populated swatch.",
            Self::InvalidReference => "No matching atlas record.",
            Self::InvalidConditions => "Use 1–1000 cd/m² for LA and 1–100 for Yb.",
            Self::ClippedPreview => "Choose a clipped approximation explicitly or select an in-gamut reference.",
            Self::NoSelection => "Stage a colour first.",
            Self::ChangedOwner => "The artwork, profile, paint or palette changed. Refresh before editing.",
            Self::PaintLayerRequired => "Switch to a paint layer to edit brush colour.",
            Self::Busy => "Finish the current gesture before applying a colour.",
            Self::Unconfirmed => "The applied colour could not be confirmed. Refresh before continuing.",
        })
    }
}
impl std::error::Error for ColourError {}

/// Preserve original component precision. Only the displayed code is quantized.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint([f32; 3]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Red,
    Green,
    Blue,
}

impl Paint {
    pub fn read(rgb: &[f32]) -> Result<Self, ColourError> {
        let &[r, g, b] = rgb else { return Err(ColourError::InvalidRgb) };
        if !rgb.iter().all(|v| (0.0..=1.0).contains(v)) {
            return Err(ColourError::InvalidRgb);
        }
        Ok(Self([r, g, b]))
    }

    pub fn from_code(code: u32) -> Result<Self, ColourError> {
        if code > 0xff_ffff {
            return Err(ColourError::InvalidRgb);
        }
        let [_, r, g, b] = code.to_be_bytes();
        Ok(Self([r, g, b].map(|v| f32::from(v) / 255.0)))
    }

    pub fn components(self) -> [f32; 3] {
        self.0
    }

    pub fn code(self) -> u32 {
        let [r, g, b] = self.0.map(|v| (v * 255.0).round() as u8);
        u32::from_be_bytes([0, r, g, b])
    }

    pub fn with_channel(mut self, channel: Channel, value: u8) -> Self {
        let [r, g, b] = &mut self.0;
        let component = match channel {
            Channel::Red => r,
            Channel::Green => g,
            Channel::Blue => b,
        };
        *component = f32::from(value) / 255.0;
        self
    }
}

/// Source identity remains the row, even for duplicate clipped display codes.
#[derive(Clone, Debug)]
pub struct AtlasChoice {
    pub index: usize,
    pub next: Option<usize>,
    pub chip: MunsellChip,
    pub notation: String,
    pub source: SourceMetrics,
    pub lower_chroma: Option<usize>,
    pub nearest_reference: Option<(usize, f64)>,
}

impl AtlasChoice {
    pub fn read(index: usize) -> Result<Self, ColourError> {
        let chip = *munsell::chips().get(index).ok_or(ColourError::InvalidReference)?;
        let source = munsell::source_metrics(index).ok_or(ColourError::InvalidReference)?;
        let (lower_chroma, nearest_reference) = if chip.in_gamut {
            (None, None)
        } else {
            (munsell::lower_chroma_in_gamut(index), munsell::nearest_in_gamut_reference(index))
        };
        let next = index.checked_add(1).filter(|&i| i < munsell::chips().len());
        Ok(Self { index, next, chip, notation: munsell::notation(&chip), source, lower_chroma, nearest_reference })
    }

    pub fn lookup(text: &str) -> Result<Self, ColourError> {
        Self::read(munsell::lookup_notation(text).ok_or(ColourError::InvalidReference)?)
    }
}

#[derive(Clone, Debug)]
pub enum Selection {
    Channels(Paint),
    Swatch { slot: usize, paint: Paint },
    Atlas(AtlasChoice),
}

impl Selection {
    pub fn swatch(colors: &[Option<u32>], slot: usize) -> Result<Self, ColourError> {
        let code = colors.get(slot).copied().flatten().ok_or(ColourError::EmptySwatch)?;
        Ok(Self::Swatch { slot, paint: Paint::from_code(code)? })
    }

    pub fn paint(&self, clipped: bool) -> Result<Paint, ColourError> {
        match self {
            Self::Channels(p) | Self::Swatch { paint: p, .. } if !clipped => Ok(*p),
            Self::Atlas(atlas) if atlas.chip.in_gamut != clipped => Paint::from_code(atlas.chip.rgb),
            _ => Err(ColourError::ClippedPreview),
        }
    }

    pub fn is_clipped(&self) -> bool {
        matches!(self, Self::Atlas(a) if !a.chip.in_gamut)
    }
}

pub fn study(srgb: Option<u32>, conditions: ViewingConditions) -> Result<Option<Appearance>, ColourError> {
    if !conditions.valid() {
        return Err(ColourError::InvalidConditions);
    }
    Ok(srgb.and_then(|code| viewing_conditions::appearance(code, conditions)))
}

/// Keep the exact optional hue. Wrap only a value displayed as a whole turn.
pub fn hue_label(h: Option<f64>) -> String {
    let Some(degrees) = h else { return "undefined".into() };
    let shown = format!("{degrees:.2}");
    if shown == "360.00" { "0.00°".into() } else { format!("{shown}°") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hue_is_circular_only_after_formatting() {
        assert_eq!(hue_label(None), "undefined");
        assert_eq!(hue_label(Some(0.)), "0.00°");
        assert_eq!(hue_label(Some(359.9999)), "0.00°");
        assert_eq!(hue_label(Some(359.99)), "359.99°");
    }

    #[test]
    fn every_index_routes_to_its_exact_source_and_next_record() -> Result<(), ColourError> {
        for (index, chip) in munsell::chips().iter().enumerate() {
            let choice = AtlasChoice::read(index)?;
            assert_eq!(choice.chip, *chip);
            assert_eq!(munsell::lookup_notation(&choice.notation), Some(index));
            assert_eq!(Some(choice.source), munsell::source_metrics(index));
            assert_eq!(choice.next, munsell::chips().get(index + 1).map(|_| index + 1));
            let selection = Selection::Atlas(choice);
            assert_eq!(selection.paint(!chip.in_gamut)?.code(), chip.rgb);
            assert!(selection.paint(chip.in_gamut).is_err());
        }
        Ok(())
    }

    #[test]
    fn source_precision_and_pack_roundtrips() -> Result<(), ColourError> {
        for c in 0..=255u32 {
            let rgb = (c << 16) | ((255 - c) << 8) | c;
            assert_eq!(Paint::from_code(rgb)?.code(), rgb);
        }
        for rgb in [&[0.0, 1.0][..], &[0.0, 1.0, f32::NAN], &[1.1, 0.0, 0.0], &[0.0, 0.0, f32::INFINITY]] {
            assert_eq!(Paint::read(rgb), Err(ColourError::InvalidRgb));
        }
        assert!(Paint::from_code(0x100_0000).is_err());
        let original = Paint::read(&[0.1234567, 0.3, 0.756432])?;
        let changed = original.with_channel(Channel::Green, 255);
        assert_eq!(changed.components(), [0.1234567, 1., 0.756432]);
        assert_eq!(original.components(), [0.1234567, 0.3, 0.756432]);
        Ok(())
    }

    #[test]
    fn sparse_and_out_of_range_are_not_black() -> Result<(), ColourError> {
        let row = [None, Some(0), Some(0x123456)];
        assert!(Selection::swatch(&row, 0).is_err());
        assert!(Selection::swatch(&row, usize::MAX).is_err());
        assert_eq!(Selection::swatch(&row, 1)?.paint(false)?.code(), 0);
        assert_eq!(Selection::swatch(&row, 2)?.paint(false)?.code(), 0x123456);
        assert!(Selection::swatch(&row, 2)?.paint(true).is_err());
        Ok(())
    }

    #[test]
    fn exact_atlas_identity_and_clipped_consent() -> Result<(), ColourError> {
        let index = munsell::chips().iter().position(|c| !c.in_gamut).ok_or(ColourError::InvalidReference)?;
        let a = AtlasChoice::read(index)?;
        assert_eq!(AtlasChoice::lookup(&a.notation)?.index, index);
        let expected = a.chip.rgb;
        assert_eq!(a.nearest_reference, munsell::nearest_in_gamut_reference(index));
        assert_eq!(a.lower_chroma, munsell::lower_chroma_in_gamut(index));
        let staged = Selection::Atlas(a);
        assert_eq!(staged.paint(false), Err(ColourError::ClippedPreview));
        assert_eq!(staged.paint(true)?.code(), expected);
        assert!(AtlasChoice::read(usize::MAX).is_err());
        assert!(AtlasChoice::lookup("5R 7/unknown").is_err());
        let n = AtlasChoice::lookup("N 0/")?;
        assert!(n.chip.hue.is_none() && n.source.illuminant_c_sample_xy().is_none());
        assert!(Selection::Atlas(n).paint(true).is_err());
        Ok(())
    }

    #[test]
    fn appearance_uses_only_admitted_display_codes() -> Result<(), ColourError> {
        let c = ViewingConditions::default();
        assert!(study(None, c)?.is_none());
        assert_eq!(study(Some(0), c)?.and_then(|a| a.h), None);
        for la in [1., 1000.] {
            for yb in [1., 100.] {
                let condition = ViewingConditions { adapting_luminance: la, background_luminance: yb, ..c };
                assert_eq!(study(Some(0x35547b), condition)?, viewing_conditions::appearance(0x35547b, condition));
            }
        }
        assert_eq!(
            study(Some(0), ViewingConditions { adapting_luminance: f64::NAN, ..c }),
            Err(ColourError::InvalidConditions)
        );
        assert_eq!(
            study(None, ViewingConditions { background_luminance: 0., ..c }),
            Err(ColourError::InvalidConditions)
        );
        Ok(())
    }
}
