//! Exact, immutable topology of the admitted discrete Munsell color solid.
//! No interpolated mesh, measured physical-chip claim, or analytic gamut hull.
//! The neutral spine is independent, never repeated as 40 chromatic points.
use super::{MunsellChip, chips};
use std::sync::OnceLock;

pub const HUE_COUNT: u8 = 40;
pub const VALUE_COUNT: u8 = 11;
pub const MAX_CHROMA: u8 = 38;
const RADIAL_COUNT: usize = 19;
const SIZE: usize = HUE_COUNT as usize * VALUE_COUNT as usize * RADIAL_COUNT;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Displayable,
    Outside,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Missing,
    Neutral(usize),
    InGamut(usize),
    Outside(usize),
}
impl Cell {
    pub fn index(self) -> Option<usize> {
        match self {
            Self::Missing => None,
            Self::Neutral(i) | Self::InGamut(i) | Self::Outside(i) => Some(i),
        }
    }
    pub fn matches(self, filter: Filter) -> bool {
        match (self, filter) {
            (Self::Missing, _) => false,
            (_, Filter::All) => true,
            (Self::Neutral(_) | Self::InGamut(_), Filter::Displayable) => true,
            (Self::Outside(_), Filter::Outside) => true,
            _ => false,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RayBoundary {
    /// Largest admitted source C. Missing coordinates outside this sampled
    /// extent are not an extrapolation of the physiological color limit.
    pub source_max: Option<u8>,
    /// Largest admitted source C whose reference preview fits sRGB.
    /// This does not imply all lower C are in gamut.
    pub display_max: Option<u8>,
    pub source_count: u8,
    pub display_count: u8,
    /// A stored in-gamut sample follows a stored out-of-gamut sample.
    pub display_reentry: bool,
}
pub struct Solid {
    // 0 = absent; canonical atlas ID + 1 fits u16 for the actual packaged data.
    neutral: [u16; VALUE_COUNT as usize],
    chromatic: [u16; SIZE],
}
fn value_slot(v: u8) -> Option<usize> {
    (v <= 100 && v % 10 == 0).then_some(usize::from(v / 10))
}
fn radial_slot(h: u8, v: u8, c: u8) -> Option<usize> {
    let vs = value_slot(v)?;
    if h >= HUE_COUNT || c == 0 || c > MAX_CHROMA || c % 2 != 0 {
        return None;
    }
    Some((usize::from(h) * usize::from(VALUE_COUNT) + vs) * RADIAL_COUNT + usize::from(c / 2 - 1))
}
/// Canonical hue-circle ruler in Munsell H units, not wavelength angle.
/// H=0 is 10RP/0R; 5R=5; positive direction follows the atlas rows.
pub fn hue_units(hue: u8) -> Option<f64> {
    (hue < HUE_COUNT).then_some(((f64::from(hue) + 1.) * 2.5).rem_euclid(100.))
}
fn classify(id: usize, c: &MunsellChip) -> Cell {
    if c.hue.is_none() {
        Cell::Neutral(id)
    } else if c.in_gamut {
        Cell::InGamut(id)
    } else {
        Cell::Outside(id)
    }
}
impl Solid {
    fn build() -> Option<Self> {
        let src = chips();
        if src.len() != super::CHROMATIC_COUNT + super::NEUTRAL_COUNT {
            return None;
        }
        let mut s = Self { neutral: [0; VALUE_COUNT as usize], chromatic: [0; SIZE] };
        for (id, c) in src.iter().enumerate() {
            let slot = match c.hue {
                Some(h) => s.chromatic.get_mut(radial_slot(h, c.value_tenths, c.chroma)?)?,
                None => {
                    if c.chroma != 0 || !c.in_gamut {
                        return None;
                    }
                    s.neutral.get_mut(value_slot(c.value_tenths)?)?
                }
            };
            if *slot != 0 {
                return None;
            }
            *slot = u16::try_from(id.checked_add(1)?).ok()?;
        }
        if s.neutral.contains(&0) {
            return None;
        }
        Some(s)
    }
    /// None means an invalid address (a non-grid coordinate or a neutral
    /// with a hue). Missing means valid coordinate but no source record.
    pub fn cell(&self, hue: Option<u8>, value_tenths: u8, chroma: u8) -> Option<Cell> {
        let encoded = match hue {
            None => {
                if chroma != 0 {
                    return None;
                }
                self.neutral[value_slot(value_tenths)?]
            }
            Some(h) => self.chromatic[radial_slot(h, value_tenths, chroma)?],
        };
        if encoded == 0 {
            return Some(Cell::Missing);
        }
        let id = usize::from(encoded - 1);
        Some(classify(id, chips().get(id)?))
    }
    /// Neutral exactly once, then H and C ascending at the one value.
    pub fn slice(&self, value_tenths: u8, filter: Filter) -> Vec<usize> {
        if value_slot(value_tenths).is_none() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut add = |cell: Option<Cell>| {
            if let Some(c) = cell.filter(|c| c.matches(filter)) {
                if let Some(i) = c.index() {
                    out.push(i)
                }
            }
        };
        add(self.cell(None, value_tenths, 0));
        for h in 0..HUE_COUNT {
            for c in (2..=MAX_CHROMA).step_by(2) {
                add(self.cell(Some(h), value_tenths, c))
            }
        }
        out
    }
    /// Neutral spine once (ascending V) then one hue's V,C ascending.
    pub fn leaf(&self, hue: u8, filter: Filter) -> Vec<usize> {
        if hue >= HUE_COUNT {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut add = |cell: Option<Cell>| {
            if let Some(c) = cell.filter(|c| c.matches(filter)) {
                if let Some(i) = c.index() {
                    out.push(i)
                }
            }
        };
        for v in (0..=100).step_by(10) {
            add(self.cell(None, v, 0))
        }
        for v in (0..=100).step_by(10) {
            for c in (2..=MAX_CHROMA).step_by(2) {
                add(self.cell(Some(hue), v, c))
            }
        }
        out
    }
    /// Opposed leaves form a vertical meridian: neutral spine appears once.
    /// Opposite hue is a notation relationship, not additive or pigment mixing.
    pub fn meridian(&self, hue: u8, filter: Filter) -> Vec<usize> {
        if hue >= HUE_COUNT {
            return Vec::new();
        }
        let other = (hue + 20) % HUE_COUNT;
        let mut out = self.leaf(hue, filter);
        out.extend(self.leaf(other, filter).into_iter().filter(|&i| chips()[i].hue.is_some()));
        out
    }
    /// Unwrapped H×V sampled maximum-C field. Hue-major, value-minor.
    /// Values at V0/10 preserve empty chromatic rays.
    pub fn landscape(&self) -> Vec<(u8, u8, RayBoundary)> {
        let mut out = Vec::with_capacity((HUE_COUNT as usize) * (VALUE_COUNT as usize));
        for h in 0..HUE_COUNT {
            for v in (0..=100).step_by(10) {
                if let Some(r) = self.ray(h, v) {
                    out.push((h, v, r))
                }
            }
        }
        out
    }
    /// Actual opposite at exact selected V/C; no nearest, no neutral hue.
    pub fn opposite(&self, index: usize, filter: Filter) -> Option<usize> {
        let c = chips().get(index)?;
        let cell = self.cell(Some((c.hue? + 20) % HUE_COUNT), c.value_tenths, c.chroma)?;
        if cell.matches(filter) { cell.index() } else { None }
    }
    /// Actual stored radial occupancy, including exact sRGB flag transitions.
    /// V=0/10 has an empty chromatic ray, not a claimed analytic gamut.
    pub fn ray(&self, hue: u8, value_tenths: u8) -> Option<RayBoundary> {
        if hue >= HUE_COUNT || value_slot(value_tenths).is_none() {
            return None;
        }
        let mut r = RayBoundary::default();
        let mut outside = false;
        for c in (2..=MAX_CHROMA).step_by(2) {
            match self.cell(Some(hue), value_tenths, c)? {
                Cell::InGamut(_) => {
                    r.source_max = Some(c);
                    r.display_max = Some(c);
                    r.source_count += 1;
                    r.display_count += 1;
                    r.display_reentry |= outside;
                }
                Cell::Outside(_) => {
                    r.source_max = Some(c);
                    r.source_count += 1;
                    outside = true;
                }
                Cell::Missing => {}
                Cell::Neutral(_) => return None,
            }
        }
        Some(r)
    }
}
/// Never publishes partially built topology. Shares existing source IDs and
/// immutable sRGB status; no duplicate color science calculation.
pub fn solid() -> Option<&'static Solid> {
    static TOPOLOGY: OnceLock<Option<Solid>> = OnceLock::new();
    TOPOLOGY.get_or_init(Solid::build).as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::munsell::{lookup_notation, source_metrics};
    #[test]
    fn native_discrete_solid_partitions_every_source_and_ideal_neutral() {
        let s = solid().unwrap();
        let expected = [1, 197, 275, 332, 374, 391, 371, 343, 284, 176, 1];
        let mut seen = vec![0u8; chips().len()];
        let mut total_gamut = 0;
        let mut total_outside = 0;
        for (v, count) in (0u8..=100).step_by(10).zip(expected) {
            let all = s.slice(v, Filter::All);
            let good = s.slice(v, Filter::Displayable);
            let bad = s.slice(v, Filter::Outside);
            assert_eq!(all.len(), count);
            assert_eq!(all.len(), good.len() + bad.len());
            assert!(all.windows(2).all(|w| w[0] < w[1]));
            assert!(good.iter().all(|&i| chips()[i].in_gamut));
            assert!(bad.iter().all(|&i| !chips()[i].in_gamut));
            total_gamut += good.len();
            total_outside += bad.len();
            for i in all {
                let c = &chips()[i];
                assert_eq!(c.value_tenths, v);
                assert_eq!(s.cell(c.hue, v, c.chroma).unwrap().index(), Some(i));
                assert_eq!(source_metrics(i).unwrap().raw_y_percent_mgo.is_none(), c.hue.is_none());
                seen[i] += 1;
            }
        }
        assert!(seen.iter().all(|&n| n == 1));
        assert_eq!((total_gamut, total_outside), (1537, 1208));
        let mut rays = 0;
        let mut chromatic = 0;
        for h in 0..HUE_COUNT {
            let leaf = s.leaf(h, Filter::All);
            assert!(leaf.windows(2).all(|w| w[0] < w[1]));
            assert_eq!(leaf.iter().filter(|&&i| chips()[i].hue.is_none()).count(), 11);
            assert!(leaf.iter().all(|&i| chips()[i].hue.is_none() || chips()[i].hue == Some(h)));
            for v in (0..=100).step_by(10) {
                let r = s.ray(h, v).unwrap();
                // Independent direct source scan, not the topology's lookup.
                let direct: Vec<_> = chips().iter().filter(|c| c.hue == Some(h) && c.value_tenths == v).collect();
                assert_eq!(usize::from(r.source_count), direct.len());
                assert_eq!(r.source_max, direct.iter().map(|c| c.chroma).max());
                assert_eq!(r.display_max, direct.iter().filter(|c| c.in_gamut).map(|c| c.chroma).max());
                assert_eq!(usize::from(r.display_count), direct.iter().filter(|c| c.in_gamut).count());
                let mut outside = false;
                let mut reentry = false;
                for c in direct {
                    if c.in_gamut { reentry |= outside } else { outside = true }
                }
                assert_eq!(r.display_reentry, reentry);
                rays += usize::from(r.source_count > 0);
                chromatic += usize::from(r.source_count);
            }
        }
        assert_eq!((rays, chromatic), (360, 2734));
        let land = s.landscape();
        assert_eq!(land.len(), 440);
        assert_eq!(land.first().unwrap().0, 0);
        assert_eq!((land.last().unwrap().0, land.last().unwrap().1), (39, 100));
        assert_eq!(land.iter().map(|r| usize::from(r.2.source_count)).sum::<usize>(), 2734);
        assert_eq!(land.iter().map(|r| usize::from(r.2.display_count)).sum::<usize>(), total_gamut - 11);
        let mer = s.meridian(39, Filter::All);
        let unique: std::collections::HashSet<_> = mer.iter().copied().collect();
        assert_eq!(unique.len(), mer.len());
        assert_eq!(mer.iter().filter(|&&i| chips()[i].hue.is_none()).count(), 11);
        assert_eq!(mer.len(), s.leaf(39, Filter::All).len() + s.leaf(19, Filter::All).len() - 11);
        let anchor = lookup_notation("5R 5/4").unwrap();
        assert_eq!(s.opposite(anchor, Filter::All), lookup_notation("5BG 5/4"));
        assert_eq!(s.opposite(lookup_notation("N 5/").unwrap(), Filter::All), None);
        for (i, c) in chips().iter().enumerate() {
            if let Some(h) = c.hue {
                let expected = chips().iter().position(|p| {
                    p.hue == Some((h + 20) % 40) && p.value_tenths == c.value_tenths && p.chroma == c.chroma
                });
                assert_eq!(s.opposite(i, Filter::All), expected);
                assert_eq!(s.opposite(i, Filter::Displayable), expected.filter(|&j| chips()[j].in_gamut));
            }
        }
    }
    #[test]
    fn native_discrete_solid_rejects_fake_cells_preserves_asymmetric_extent_and_hue_wrap() {
        let s = solid().unwrap();
        assert_eq!(hue_units(39), Some(0.));
        assert_eq!(hue_units(1), Some(5.));
        assert_eq!(hue_units(40), None);
        assert_eq!(s.ray(30, 10).unwrap().source_max, Some(38));
        assert_eq!(s.ray(30, 20).unwrap().source_max, Some(38));
        assert!(s.ray(1, 10).unwrap().source_max.unwrap() < 38);
        assert_eq!(s.cell(Some(30), 0, 2), Some(Cell::Missing));
        assert_eq!(s.cell(Some(30), 100, 2), Some(Cell::Missing));
        assert_eq!(s.cell(None, 50, 0).unwrap().index(), lookup_notation("N 5/"));
        assert_eq!(s.cell(Some(1), 50, 4).unwrap().index(), lookup_notation("5R 5/4"));
        for (h, v, c) in
            [(Some(40), 50, 2), (Some(1), 55, 2), (Some(1), 50, 3), (Some(1), 50, 40), (Some(1), 50, 0), (None, 50, 2)]
        {
            assert_eq!(s.cell(h, v, c), None);
        }
        assert!(s.slice(55, Filter::All).is_empty());
        assert!(s.leaf(40, Filter::All).is_empty());
    }
}
