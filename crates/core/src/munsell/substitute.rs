//! Constraint-aware alternatives to an exact Munsell source reference.
//! The colorimetric score uses the existing unquantized adapted source Lab
//! owner, never the clipped preview HEX of an outside-sRGB target. Axis
//! priority is a user ordering, not a perceptual distance or pigment recipe.
use super::{MunsellChip, chips, delta_e00, display_difference, range::Key, source_metrics};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Locks {
    pub hue: bool,
    pub value: bool,
    pub chroma: bool,
}
impl Locks {
    pub fn admits(self, a: &MunsellChip, b: &MunsellChip) -> bool {
        (!self.hue || a.hue == b.hue)
            && (!self.value || a.value_tenths == b.value_tenths)
            && (!self.chroma || a.chroma == b.chroma)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rank {
    #[default]
    Source,
    ValueFirst,
    ChromaFirst,
    HueFirst,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    pub anchor: usize,
    pub key: Key,
    pub locks: Locks,
    pub rank: Rank,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Alternative {
    pub index: usize,
    /// Signed Munsell hue-page change in 2.5H intervals; positive follows
    /// canonical circular order. Exact antipode uses +20 by convention.
    /// Undefined, not zero, if either source is neutral.
    pub hue_steps: Option<i8>,
    /// Signed nominal value difference in tenths of a Munsell value.
    pub value_tenths: i16,
    /// Signed nominal chroma difference.
    pub chroma: i16,
    /// Model CIEDE2000 on unquantized Bradford-adapted D65 source Lab.
    pub source_delta: f64,
    /// Actual 8-bit display preview difference ONLY if the anchor itself
    /// is in sRGB. Never show the difference from a clipped OOG anchor as
    /// if it described the source match.
    pub display_delta: Option<f64>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub spec: Spec,
    pub anchor_inside_key: bool,
    pub anchor_displayable: bool,
    /// All actual displayable source IDs satisfying the key, including
    /// the anchor if it qualifies, before locks and distinct exclusion.
    pub key_displayable: usize,
    /// Ranked actual distinct alternatives; no truncation and no relaxation.
    pub alternatives: Vec<Alternative>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    UnknownAnchor,
    InvalidKey,
    UndefinedHuePriority,
    UnavailableSource,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::UnknownAnchor => "Unknown exact atlas reference",
            Self::InvalidKey => "Invalid working key",
            Self::UndefinedHuePriority => "Hue priority is undefined for a neutral target",
            Self::UnavailableSource => "Unquantized source data unavailable",
        })
    }
}
impl std::error::Error for Error {}

pub fn hue_change(a: Option<u8>, b: Option<u8>) -> Option<i8> {
    let (a, b) = (a?, b?);
    if a >= 40 || b >= 40 {
        return None;
    }
    let steps = (b + 40 - a) % 40;
    Some(if steps > 20 { steps as i8 - 40 } else { steps as i8 })
}
fn first(rank: Rank, a: &Alternative) -> u16 {
    match rank {
        Rank::Source => 0,
        Rank::ValueFirst => a.value_tenths.unsigned_abs(),
        Rank::ChromaFirst => a.chroma.unsigned_abs(),
        // A neutral alternative has no hue displacement. It is not a
        // zero-hue match to a chromatic target. Rank it after defined
        // chromatic distances only under explicit hue-first ordering.
        Rank::HueFirst => a.hue_steps.map_or(21, |h| u16::from(h.unsigned_abs())),
    }
}
pub fn find(spec: Spec) -> Result<Report, Error> {
    if !spec.key.valid() {
        return Err(Error::InvalidKey);
    }
    let a = chips().get(spec.anchor).ok_or(Error::UnknownAnchor)?;
    if spec.rank == Rank::HueFirst && a.hue.is_none() {
        return Err(Error::UndefinedHuePriority);
    }
    let target = source_metrics(spec.anchor).ok_or(Error::UnavailableSource)?.d65_lab;
    let mut report = Report {
        spec,
        anchor_inside_key: spec.key.admits(a),
        anchor_displayable: a.in_gamut,
        key_displayable: 0,
        alternatives: Vec::new(),
    };
    for (i, b) in chips().iter().enumerate() {
        if !b.in_gamut || !spec.key.admits(b) {
            continue;
        }
        report.key_displayable += 1;
        if i == spec.anchor || !spec.locks.admits(a, b) {
            continue;
        }
        let q = source_metrics(i).ok_or(Error::UnavailableSource)?.d65_lab;
        let source_delta = delta_e00(target, q);
        let display_delta = a.in_gamut.then(|| display_difference(a.rgb, b.rgb));
        if !source_delta.is_finite() || display_delta.is_some_and(|d| !d.is_finite()) {
            return Err(Error::UnavailableSource);
        }
        report.alternatives.push(Alternative {
            index: i,
            hue_steps: hue_change(a.hue, b.hue),
            value_tenths: i16::from(b.value_tenths) - i16::from(a.value_tenths),
            chroma: i16::from(b.chroma) - i16::from(a.chroma),
            source_delta,
            display_delta,
        });
    }
    report.alternatives.sort_by(|a, b| {
        first(spec.rank, a)
            .cmp(&first(spec.rank, b))
            .then_with(|| a.source_delta.total_cmp(&b.source_delta))
            .then_with(|| a.index.cmp(&b.index))
    });
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::munsell::{lookup_notation, nearest_in_gamut_reference};
    fn spec(anchor: usize) -> Spec {
        Spec { anchor, key: Key::default(), locks: Locks::default(), rank: Rank::Source }
    }
    #[test]
    fn munsell_substitute_uses_source_not_clipped_target_and_discriminates_priorities() {
        let anchor = lookup_notation("7.5PB 1/38").unwrap();
        let s = spec(anchor);
        assert!(!chips()[anchor].in_gamut);
        let report = find(s).unwrap();
        assert!(!report.anchor_displayable);
        assert_eq!(report.key_displayable, 1537);
        assert_eq!(report.alternatives.len(), 1537);
        let actual = report.alternatives.first().unwrap();
        let oracle = nearest_in_gamut_reference(anchor).unwrap();
        assert_eq!(actual.index, oracle.0);
        assert!((actual.source_delta - oracle.1).abs() < 1e-9);
        assert!(report.alternatives.iter().all(|a| a.display_delta.is_none() && chips()[a.index].in_gamut));
        // Actual source corpus discrimination: maximal in-sRGB C at V1
        // is 12, while overall maximal displayable C is 26 at V3/4.
        let v = find(Spec { rank: Rank::ValueFirst, ..s }).unwrap().alternatives[0];
        let c = find(Spec { rank: Rank::ChromaFirst, ..s }).unwrap().alternatives[0];
        assert_eq!(v.value_tenths, 0);
        assert_eq!(chips()[c.index].chroma, 26);
        assert!(matches!(chips()[c.index].value_tenths, 30 | 40));
        assert_ne!(v.index, c.index);
        let h = find(Spec { rank: Rank::HueFirst, ..s }).unwrap();
        assert_eq!(h.alternatives[0].hue_steps, Some(0));
        assert_eq!(h.alternatives.last().unwrap().hue_steps, None);
        assert_eq!(find(s).unwrap(), report, "deterministic full real ranking");
    }
    #[test]
    fn munsell_substitute_exact_locks_key_and_no_fallback() {
        let a = lookup_notation("5R 5/2").unwrap();
        let b = lookup_notation("5R 5/4").unwrap();
        let k = Key {
            min_value: 50,
            max_value: 50,
            min_chroma: 2,
            max_chroma: 4,
            hue_center: Some(1),
            hue_radius: 0,
            include_neutral: false,
        };
        let s = Spec { key: k, locks: Locks { hue: true, value: true, chroma: false }, ..spec(a) };
        let report = find(s).unwrap();
        assert!(report.anchor_inside_key && report.anchor_displayable);
        assert_eq!(report.key_displayable, 2);
        assert_eq!(report.alternatives.len(), 1);
        let alt = report.alternatives[0];
        assert_eq!((alt.index, alt.hue_steps, alt.value_tenths, alt.chroma), (b, Some(0), 0, 2));
        assert_eq!(alt.display_delta, Some(display_difference(chips()[a].rgb, chips()[b].rgb)));
        assert!(find(Spec { locks: Locks { chroma: true, ..s.locks }, ..s }).unwrap().alternatives.is_empty());
        let outside_key = Key { max_chroma: 2, ..k };
        assert!(
            find(Spec { key: outside_key, ..s }).unwrap().alternatives.is_empty(),
            "same target excluded, no relaxation"
        );
        assert_eq!(find(Spec { key: Key { min_value: 60, max_value: 50, ..k }, ..s }), Err(Error::InvalidKey));
        assert_eq!(find(spec(usize::MAX)), Err(Error::UnknownAnchor));
    }
    #[test]
    fn munsell_substitute_hue_wrap_and_neutral_not_zero() {
        assert_eq!(hue_change(Some(39), Some(0)), Some(1));
        assert_eq!(hue_change(Some(0), Some(39)), Some(-1));
        assert_eq!(hue_change(Some(0), Some(20)), Some(20));
        assert_eq!(hue_change(None, Some(0)), None);
        assert_eq!(hue_change(None, None), None);
        let a = lookup_notation("N 5/").unwrap();
        assert_eq!(find(Spec { rank: Rank::HueFirst, ..spec(a) }), Err(Error::UndefinedHuePriority));
        let report = find(Spec { locks: Locks { hue: true, ..Default::default() }, ..spec(a) }).unwrap();
        assert_eq!(report.alternatives.len(), 10);
        assert!(report.alternatives.iter().all(|a| a.hue_steps.is_none() && chips()[a.index].hue.is_none()));
    }
}
