//! Discrete Munsell range audit and artist-selected color key. The extent
//! is the supplied renotation dataset, not a physical pigment limit or an
//! analytic display gamut. A color key is a user constraint, not an
//! aesthetic law, color-vision assessment or simulated material recipe.
use super::{
    MunsellChip, chips, hue_label, notation,
    solid::{self, Cell, Filter, MAX_CHROMA, RayBoundary},
};
pub const PIN_LIMIT: usize = 12;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub min_value: u8,
    pub max_value: u8,
    pub min_chroma: u8,
    pub max_chroma: u8,
    /// None = all H. Some index = centered arc of +/- hue_radius actual 2.5H steps.
    pub hue_center: Option<u8>,
    pub hue_radius: u8,
    pub include_neutral: bool,
}
impl Default for Key {
    fn default() -> Self {
        Self {
            min_value: 0,
            max_value: 100,
            min_chroma: 0,
            max_chroma: MAX_CHROMA,
            hue_center: None,
            hue_radius: 20,
            include_neutral: true,
        }
    }
}
impl Key {
    pub fn valid(self) -> bool {
        self.min_value <= self.max_value
            && self.max_value <= 100
            && self.min_value.is_multiple_of(10)
            && self.max_value.is_multiple_of(10)
            && self.min_chroma <= self.max_chroma
            && self.max_chroma <= MAX_CHROMA
            && self.min_chroma.is_multiple_of(2)
            && self.max_chroma.is_multiple_of(2)
            && self.hue_radius <= 20
            && self.hue_center.map_or(self.hue_radius == 20, |h| h < 40)
    }
    pub fn admits(self, c: &MunsellChip) -> bool {
        if !self.valid()
            || !(self.min_value..=self.max_value).contains(&c.value_tenths)
            || !(self.min_chroma..=self.max_chroma).contains(&c.chroma)
        {
            return false;
        }
        match c.hue {
            None => self.include_neutral,
            Some(h) => {
                h < 40
                    && self.hue_center.is_none_or(|center| {
                        let d = h.abs_diff(center);
                        d.min(40 - d) <= self.hue_radius
                    })
            }
        }
    }
    pub fn describe(self) -> String {
        let hue = self
            .hue_center
            .map_or_else(|| "all H".to_owned(), |h| format!("{} ±{} hue steps", hue_label(h), self.hue_radius));
        format!(
            "V{}–{} · C{}–{} · {} · neutral {}",
            self.min_value / 10,
            self.max_value / 10,
            self.min_chroma,
            self.max_chroma,
            hue,
            if self.include_neutral { "included if within V/C limits" } else { "excluded" }
        )
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Qualified {
    pub max_chroma: Option<u8>,
    pub display_max: Option<u8>,
    pub count: u8,
    pub display_count: u8,
    pub display_reentry: bool,
}
impl Qualified {
    pub fn outside_count(self) -> u8 {
        self.count.saturating_sub(self.display_count)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ray {
    pub hue: u8,
    pub value_tenths: u8,
    pub source: RayBoundary,
    pub key: Qualified,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub chroma: u8,
    pub cell: Cell,
    pub admitted: bool,
}
impl Entry {
    pub fn selectable(self, filter: Filter) -> Option<usize> {
        (self.admitted && self.cell.matches(filter)).then(|| self.cell.index()).flatten()
    }
}
/// Every valid discrete C coordinate, including C0 neutral and absent cells.
/// Missing records remain missing. A ray's neutral is not counted as a
/// chromatic sample in its range summary.
pub fn entries(hue: u8, value_tenths: u8, key: Key) -> Option<Vec<Entry>> {
    let source = solid::solid()?;
    if !key.valid() || source.ray(hue, value_tenths).is_none() {
        return None;
    }
    (0..=MAX_CHROMA)
        .step_by(2)
        .map(|c| {
            let cell = source.cell((c > 0).then_some(hue), value_tenths, c)?;
            let admitted = cell.index().and_then(|i| chips().get(i)).is_some_and(|c| key.admits(c));
            Some(Entry { chroma: c, cell, admitted })
        })
        .collect()
}
pub fn ray(hue: u8, value_tenths: u8, key: Key) -> Option<Ray> {
    if !key.valid() {
        return None;
    }
    let source = solid::solid()?.ray(hue, value_tenths)?;
    let mut q = Qualified::default();
    let mut outside = false;
    for e in entries(hue, value_tenths, key)?.into_iter().filter(|e| e.chroma > 0 && e.admitted) {
        match e.cell {
            Cell::InGamut(_) => {
                q.max_chroma = Some(e.chroma);
                q.display_max = Some(e.chroma);
                q.count += 1;
                q.display_count += 1;
                q.display_reentry |= outside;
            }
            Cell::Outside(_) => {
                q.max_chroma = Some(e.chroma);
                q.count += 1;
                outside = true;
            }
            _ => return None,
        }
    }
    Some(Ray { hue, value_tenths, source, key: q })
}
/// Immutable H-major, V-minor exact 40×11 grid, endpoints explicitly empty
/// of chromatic records. The key filters samples, never shrinks source data.
pub fn landscape(key: Key) -> Option<Vec<Ray>> {
    if !key.valid() {
        return None;
    }
    (0..40).flat_map(|h| (0..=100).step_by(10).map(move |v| ray(h, v, key))).collect()
}
/// Validate an explicitly pinned ordered palette and retain exact notation.
/// All references must be actual source IDs, unique, inside the currently
/// accepted key, and sRGB-displayable. No implicit clipping/dropping.
pub fn selection_receipt(key: Key, ids: &[usize]) -> Option<String> {
    if !key.valid() || ids.is_empty() || ids.len() > PIN_LIMIT {
        return None;
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut note =
        format!("Munsell working key\n{}\nReference previews in sRGB, not pigment formulas.\n", key.describe());
    for &id in ids {
        let c = chips().get(id)?;
        if !seen.insert(id) || !c.in_gamut || !key.admits(c) {
            return None;
        }
        note.push_str(&format!("{} · #{:06X}\n", notation(c), c.rgb));
    }
    Some(note)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::munsell::lookup_notation;
    #[test]
    fn munsell_range_all_actual_rays_and_key_boundaries() {
        let full = landscape(Key::default()).unwrap();
        assert_eq!(full.len(), 440);
        assert_eq!(
            full.iter().map(|r| usize::from(r.source.source_count)).sum::<usize>(),
            crate::munsell::CHROMATIC_COUNT
        );
        for r in &full {
            assert_eq!(r.source.source_max, r.key.max_chroma);
            assert_eq!(r.source.display_max, r.key.display_max);
            assert_eq!(r.source.source_count, r.key.count);
            assert_eq!(r.source.display_count, r.key.display_count);
            assert_eq!(r.source.display_reentry, r.key.display_reentry);
            if r.value_tenths == 0 || r.value_tenths == 100 {
                assert_eq!(r.key.count, 0);
            }
        }
        let k = Key {
            min_value: 50,
            max_value: 50,
            min_chroma: 2,
            max_chroma: 4,
            hue_center: Some(1),
            hue_radius: 0,
            include_neutral: false,
        };
        let q = ray(1, 50, k).unwrap();
        assert_eq!(q.key.count, 2);
        assert_eq!(q.key.max_chroma, Some(4));
        assert!(q.source.source_count > 2);
        assert_eq!(ray(2, 50, k).unwrap().key.count, 0);
        assert_eq!(ray(1, 60, k).unwrap().key.count, 0);
        let e = entries(1, 50, k).unwrap();
        let ids = e.iter().filter_map(|e| e.selectable(Filter::All)).collect::<Vec<_>>();
        assert_eq!(ids, [lookup_notation("5R 5/2").unwrap(), lookup_notation("5R 5/4").unwrap()]);
        assert_eq!(e.len(), 20);
        let extreme = entries(30, 10, Key::default()).unwrap();
        assert!(extreme.iter().any(|e| e.chroma == 38 && matches!(e.cell, Cell::Outside(_))));
        assert!(entries(30, 0, Key::default()).unwrap().iter().skip(1).all(|e| e.cell == Cell::Missing));
        assert!(entries(40, 50, k).is_none() && entries(1, 55, k).is_none());
        assert!(landscape(Key { min_value: 60, max_value: 50, ..k }).is_none());
        assert!(landscape(Key { max_chroma: 3, ..k }).is_none());
    }
    #[test]
    fn munsell_range_wrap_neutral_and_exact_selection_receipt() {
        let k = Key { hue_center: Some(39), hue_radius: 1, ..Key::default() };
        for (name, yes) in
            [("10RP 5/2", true), ("2.5R 5/2", true), ("7.5RP 5/2", true), ("5R 5/2", false), ("N 5/", true)]
        {
            let i = lookup_notation(name).unwrap();
            assert_eq!(k.admits(&chips()[i]), yes);
        }
        let a = lookup_notation("10RP 5/2").unwrap();
        let b = lookup_notation("2.5R 5/2").unwrap();
        let note = selection_receipt(k, &[b, a]).unwrap();
        assert!(note.find("2.5R 5/2").unwrap() < note.find("10RP 5/2").unwrap());
        assert!(selection_receipt(k, &[a, a]).is_none());
        assert!(selection_receipt(k, &[lookup_notation("5R 5/2").unwrap()]).is_none());
        let oog = lookup_notation("7.5PB 1/38").unwrap();
        assert!(selection_receipt(Key::default(), &[oog]).is_none());
        assert!(selection_receipt(k, &[usize::MAX]).is_none());
        assert!(selection_receipt(k, &[]).is_none());
    }
}
