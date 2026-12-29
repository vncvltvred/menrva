//! A geometric partition of exact normalized paper height codes. No
//! pressure or contact mechanics, material volume, pore structure or paint
//! transport. The rank-arranged control retains the complete histogram.
use super::{CELLS, Error, Field, Fingerprint, Map, SIDE};

/// 256 is strictly above the highest possible source code, so the two
/// endpoints are exactly all upper cells (0) and no upper cells (256).
pub const MAX_CUT: u16 = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Curve {
    pub source: Fingerprint,
    /// Counts at each inclusive cut, 0 through 256, in equal-area cells.
    pub upper: [u32; MAX_CUT as usize + 1],
}

pub fn curve(map: &Map) -> Result<Curve, Error> {
    height_source(map)?;
    let mut upper = [0u32; MAX_CUT as usize + 1];
    for &h in map.pixels() {
        *upper.get_mut(usize::from(h)).ok_or(Error::Dimensions)? += 1;
    }
    let mut suffix = 0;
    for count in upper.iter_mut().rev() {
        suffix += *count;
        *count = suffix;
    }
    Ok(Curve { source: map.fingerprint(), upper })
}

fn height_source(map: &Map) -> Result<(), Error> {
    if map.field() != Field::Height {
        return Err(Error::Field);
    }
    if map.pixels().len() != CELLS {
        return Err(Error::Dimensions);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Region {
    pub cells: u32,
    /// Four-neighbor components on the finite tile; diagonals do not join.
    pub components: u32,
    pub largest: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partition {
    /// Exact binary display: 255 for at/above cut; 0 otherwise.
    pub mask: Vec<u8>,
    pub upper: Region,
    pub lower: Region,
    /// Unlike internal adjacent pairs, along x then y. No wrapping or
    /// outside-of-map perimeter contributes to these counts.
    pub unlike: [u32; 2],
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    pub actual: Partition,
    /// Upper cells of a stable row-major sort of every original height.
    /// The same histogram is preserved by that permutation for every cut.
    pub rank_bands: Partition,
}

pub fn compare(map: &Map, cut: u16) -> Result<Comparison, Error> {
    height_source(map)?;
    if cut > MAX_CUT {
        return Err(Error::Controls);
    }
    let actual = partition(map.pixels().iter().map(|&h| if u16::from(h) >= cut { 255 } else { 0 }).collect())?;
    let lower = actual.lower.cells as usize;
    let rank_bands = partition((0..CELLS).map(|i| if i < lower { 0 } else { 255 }).collect())?;
    Ok(Comparison { actual, rank_bands })
}

fn partition(mask: Vec<u8>) -> Result<Partition, Error> {
    if mask.len() != CELLS {
        return Err(Error::Dimensions);
    }
    let mut upper = Region::default();
    let mut lower = Region::default();
    let mut unlike = [0; 2];
    for (i, &value) in mask.iter().enumerate() {
        let x = i % SIDE;
        let y = i / SIDE;
        if x + 1 < SIDE && value != *mask.get(i + 1).ok_or(Error::Dimensions)? {
            unlike[0] += 1;
        }
        if y + 1 < SIDE && value != *mask.get(i + SIDE).ok_or(Error::Dimensions)? {
            unlike[1] += 1;
        }
    }

    let mut visited = vec![false; CELLS];
    // Mark on entry, not removal: each cell enters the bounded stack once.
    let mut stack = Vec::with_capacity(CELLS);
    for seed in 0..CELLS {
        let seen = visited.get_mut(seed).ok_or(Error::Dimensions)?;
        if *seen {
            continue;
        }
        let value = *mask.get(seed).ok_or(Error::Dimensions)?;
        *seen = true;
        stack.push(seed);
        let mut cells = 0;
        while let Some(i) = stack.pop() {
            cells += 1;
            let x = i % SIDE;
            let y = i / SIDE;
            let mut enter = |j: usize| -> Result<(), Error> {
                let seen = visited.get_mut(j).ok_or(Error::Dimensions)?;
                if !*seen && *mask.get(j).ok_or(Error::Dimensions)? == value {
                    *seen = true;
                    stack.push(j);
                }
                Ok(())
            };
            if x > 0 {
                enter(i - 1)?;
            }
            if x + 1 < SIDE {
                enter(i + 1)?;
            }
            if y > 0 {
                enter(i - SIDE)?;
            }
            if y + 1 < SIDE {
                enter(i + SIDE)?;
            }
        }
        let region = if value == 255 { &mut upper } else { &mut lower };
        region.cells += cells;
        region.components += 1;
        region.largest = region.largest.max(cells);
    }
    Ok(Partition { mask, upper, lower, unlike })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paper_tooth::{Origin, Preset};

    fn map(height: Vec<u8>) -> Map {
        Map::checked(Field::Height, height, Origin::Synthetic { preset: Preset::Uniform }).unwrap()
    }

    #[test]
    fn paper_partition_equal_histogram_different_islands_and_direction() {
        let checks = map((0..CELLS).map(|i| if (i / SIDE + i % SIDE).is_multiple_of(2) { 192 } else { 32 }).collect());
        let rows = map((0..CELLS).map(|i| if i / SIDE < SIDE / 2 { 32 } else { 192 }).collect());
        let columns = map((0..CELLS).map(|i| if i % SIDE < SIDE / 2 { 32 } else { 192 }).collect());
        let count = (CELLS / 2) as u32;
        assert_eq!(curve(&checks).unwrap().upper, curve(&rows).unwrap().upper);
        assert_eq!(curve(&checks).unwrap().upper, curve(&columns).unwrap().upper);
        let a = compare(&checks, 192).unwrap();
        let b = compare(&rows, 192).unwrap();
        let c = compare(&columns, 192).unwrap();
        assert_eq!(a.actual.upper, Region { cells: count, components: count, largest: 1 });
        assert_eq!(a.actual.lower, a.actual.upper);
        assert_eq!(a.actual.unlike, [(SIDE * (SIDE - 1)) as u32; 2]);
        assert_eq!(b.actual.upper, Region { cells: count, components: 1, largest: count });
        assert_eq!(b.actual.lower, b.actual.upper);
        assert_eq!(b.actual.unlike, [0, SIDE as u32]);
        assert_eq!(c.actual.unlike, [SIDE as u32, 0]);
        assert_eq!(a.rank_bands, b.actual);
        assert_eq!(a.rank_bands, c.rank_bands);
        assert_eq!(curve(&checks).unwrap().upper[192], count);
        assert_eq!(curve(&checks).unwrap().upper[193], 0);
        assert_eq!(curve(&checks).unwrap().upper[32], CELLS as u32);
        assert_eq!(curve(&checks).unwrap().upper[33], count);
    }

    #[test]
    fn paper_partition_exact_cut_endpoints_and_all_height_counts() {
        let field = map((0..CELLS).map(|i| ((i * 97 + i / SIDE) % 256) as u8).collect());
        let c = curve(&field).unwrap();
        assert_eq!(c.source, field.fingerprint());
        for cut in 0..=MAX_CUT {
            let count = field.pixels().iter().filter(|&&v| u16::from(v) >= cut).count();
            assert_eq!(c.upper[usize::from(cut)], count as u32);
        }
        for cut in [0, 1, 32, 128, 255, 256] {
            let out = compare(&field, cut).unwrap();
            let count = c.upper[usize::from(cut)] as usize;
            assert_eq!(out.actual.upper.cells as usize, count);
            assert_eq!(out.rank_bands.upper.cells as usize, count);
            assert_eq!(out.actual.lower.cells + out.actual.upper.cells, CELLS as u32);
            assert_eq!(out.rank_bands.lower.cells + out.rank_bands.upper.cells, CELLS as u32);
            for (i, &v) in field.pixels().iter().enumerate() {
                assert_eq!(out.actual.mask[i], if u16::from(v) >= cut { 255 } else { 0 });
            }
            assert!(out.rank_bands.mask.windows(2).all(|w| w[0] <= w[1]));
        }
        let all = compare(&field, 0).unwrap();
        let none = compare(&field, MAX_CUT).unwrap();
        assert_eq!(all.actual.upper, Region { cells: CELLS as u32, components: 1, largest: CELLS as u32 });
        assert_eq!(all.actual.lower, Region::default());
        assert_eq!(none.actual.lower, all.actual.upper);
        assert_eq!(none.actual.upper, Region::default());
        assert_eq!(all.actual.unlike, [0, 0]);
        assert_eq!(none.actual.unlike, [0, 0]);
        assert!(matches!(compare(&field, MAX_CUT + 1), Err(Error::Controls)));
        let wrong = Map::synthetic(Preset::Uniform, Field::Absorption);
        assert!(matches!(compare(&wrong, 128), Err(Error::Field)));
        assert!(matches!(curve(&wrong), Err(Error::Field)));
    }
}
