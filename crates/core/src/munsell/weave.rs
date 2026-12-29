//! Static patterned-surround exercise. Original geometric plates, not
//! psychophysical stimuli, retinal models or an individual visibility test.
//! Both plates use exactly the same opaque sRGB codes and relative areas.
//! Patterned background studies: Monnier & Shevell (2003), doi:10.1038/nn1099;
//! Shevell & Monnier (2005), doi:10.1016/j.visres.2004.11.013.

use super::{RGB_TO_XYZ, chips, decode, encode, mul, notation};

pub const SIDE: usize = 12;
pub const CELLS: usize = SIDE * SIDE;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pattern {
    #[default]
    Rows,
    Columns,
    Checker,
}
impl Pattern {
    pub const ALL: [Self; 3] = [Self::Rows, Self::Columns, Self::Checker];
    fn label(self) -> &'static str {
        match self {
            Self::Rows => "Rows",       // i18n: literal — canonical receipt value.
            Self::Columns => "Columns", // i18n: literal — canonical receipt value.
            Self::Checker => "Checks",  // i18n: literal — canonical receipt value.
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pitch {
    #[default]
    Fine,
    Medium,
    Coarse,
}
impl Pitch {
    pub const ALL: [Self; 3] = [Self::Fine, Self::Medium, Self::Coarse];
    pub fn cells(self) -> usize {
        match self {
            Self::Fine => 1,
            Self::Medium => 2,
            Self::Coarse => 3,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    GroundA,
    GroundB,
    Center,
}
impl Cell {
    pub fn index(self) -> usize {
        match self {
            Self::GroundA => 0,
            Self::GroundB => 1,
            Self::Center => 2,
        }
    }
}
fn cells(pattern: Option<Pattern>, pitch: Pitch) -> [Cell; CELLS] {
    let p = pitch.cells();
    std::array::from_fn(|i| {
        let (x, y) = (i % SIDE, i / SIDE);
        if (4..8).contains(&x) && (4..8).contains(&y) {
            return Cell::Center;
        }
        let group = match pattern {
            None => x / 6,
            Some(Pattern::Rows) => y / p,
            Some(Pattern::Columns) => x / p,
            Some(Pattern::Checker) => x / p + y / p,
        };
        if group % 2 == 0 { Cell::GroundA } else { Cell::GroundB }
    })
}
fn counts(cells: &[Cell; CELLS]) -> [usize; 3] {
    let mut counts = [0; 3];
    let [ground_a, ground_b, center] = &mut counts;
    for &cell in cells {
        match cell {
            Cell::GroundA => *ground_a += 1,
            Cell::GroundB => *ground_b += 1,
            Cell::Center => *center += 1,
        }
    }
    counts
}
#[derive(Clone, Debug, PartialEq)]
pub struct Study {
    ids: [usize; 3],
    rgb: [u32; 3],
    split: [Cell; CELLS],
    patterned: [Cell; CELLS],
    counts: [usize; 3],
    pattern: Pattern,
    pitch: Pitch,
    /// Area-weighted linear-light sRGB channel codes, not a prediction
    /// of perceived uniform colour, optical mixing, or pigment.
    linear_mean: [f64; 3],
    /// Numeric relative display Y from the mean; nominal sRGB/D65, Yw=1.
    relative_y: f64,
    mean_preview: u32,
}
/// Exact atlas references only; clipped candidates cannot masquerade
/// as the underlying reference. Source order is A, B, center.
pub fn study(ids: [usize; 3], pattern: Pattern, pitch: Pitch) -> Option<Study> {
    let [a, b, center] = ids;
    let a = chips().get(a)?;
    let b = chips().get(b)?;
    let center = chips().get(center)?;
    if ![a, b, center].iter().all(|c| c.in_gamut) {
        return None;
    }
    let rgb = [a.rgb, b.rgb, center.rgb];
    let split = cells(None, pitch);
    let patterned = cells(Some(pattern), pitch);
    let count = counts(&split);
    if count != [64, 64, 16] || counts(&patterned) != count {
        return None;
    }
    // Accumulate in role order from the audited exact cell counts, not
    // from display-code averages or layout-dependent summation order.
    let linear_mean = [16, 8, 0].map(|shift| {
        rgb.iter().zip(count).map(|(&c, n)| decode(f64::from((c >> shift) & 255) / 255.) * n as f64).sum::<f64>()
            / CELLS as f64
    });
    let relative_y = mul(RGB_TO_XYZ, linear_mean)[1];
    let [r, g, b] = linear_mean.map(|v| (255. * encode(v.clamp(0., 1.))).round() as u32);
    Some(Study {
        ids,
        rgb,
        split,
        patterned,
        counts: count,
        pattern,
        pitch,
        linear_mean,
        relative_y,
        mean_preview: r << 16 | g << 8 | b,
    })
}
impl Study {
    pub fn rgb(&self) -> [u32; 3] {
        self.rgb
    }
    pub fn split(&self) -> &[Cell; CELLS] {
        &self.split
    }
    pub fn patterned(&self) -> &[Cell; CELLS] {
        &self.patterned
    }
    pub fn pattern(&self) -> Pattern {
        self.pattern
    }
    pub fn mean_preview(&self) -> u32 {
        self.mean_preview
    }
    pub fn relative_y(&self) -> f64 {
        self.relative_y
    }
    pub fn receipt(&self) -> String {
        let mut text = format!(
            "Patterned surround · opaque sRGB codes; 12 × 12 equal-area cells\nSplit vs {} / {}-cell pitch\n", // i18n: literal — canonical study receipt.
            self.pattern.label(),
            self.pitch.cells()
        );
        for (((role, id), rgb), count) in [
            "Ground A",         // i18n: literal — canonical receipt role.
            "Ground B",         // i18n: literal — canonical receipt role.
            "Identical center", // i18n: literal — canonical receipt role.
        ]
        .into_iter()
        .zip(self.ids)
        .zip(self.rgb)
        .zip(self.counts)
        {
            let Some(chip) = chips().get(id) else { return String::new() };
            text.push_str(&format!("{role}: {} · #{:06X} · {} cells\n", notation(chip), rgb, count));
        }
        let [r, g, b] = self.linear_mean;
        text.push_str(&format!(
            "Equal nominal area-weighted linear sRGB in both plates: {r:.9}, {g:.9}, {b:.9}\nRelative Y (D65, Yw=1): {:.9}; encoded mean preview #{:06X}\nThe numerical mean is not predicted appearance, observer equiluminance, visibility threshold, calibration, or pigment mixing.", // i18n: literal — canonical study receipt.
            self.relative_y, self.mean_preview
        ));
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::munsell::lookup_notation;
    fn id(s: &str) -> usize {
        lookup_notation(s).unwrap()
    }
    #[test]
    fn patterned_surround_all_layouts_exact_counts_center_and_independent_linear_mean() {
        let ids = [id("5G 5/2"), id("N 8/"), id("5R 5/2")];
        for pattern in Pattern::ALL {
            for pitch in Pitch::ALL {
                let s = study(ids, pattern, pitch).unwrap();
                assert_ne!(s.split, s.patterned);
                for plate in [&s.split, &s.patterned] {
                    assert_eq!(counts(plate), [64, 64, 16]);
                    for (i, &cell) in plate.iter().enumerate() {
                        assert_eq!(cell == Cell::Center, (4..8).contains(&(i % SIDE)) && (4..8).contains(&(i / SIDE)));
                    }
                }
                // Archived 5G 5/2 has C xyY = (0.2978, 0.3392, 19.7700).
                // Apply the 0.975 correction once, then adapt to D65 and quantize.
                assert_eq!(s.rgb, [0x687F73, 0xC8C8C8, 0x8A7573]);
                for (actual, expected) in
                    s.linear_mean.into_iter().zip([0.3464667017976929, 0.3707925785953835, 0.35194747393141274])
                {
                    assert!((actual - expected).abs() < 1e-12);
                }
                assert!((s.relative_y - 0.3642594765972623).abs() < 1e-12);
                assert_eq!(s.mean_preview, 0x9FA4A0);
                assert!(s.receipt().contains("Ground A: 5G 5/2 · #687F73 · 64 cells"));
                assert!(s.receipt().contains("Relative Y (D65, Yw=1): 0.364259477"));
            }
        }
        let neutral = study([id("N 0/"), id("N 10/"), id("N 0/")], Pattern::Checker, Pitch::Fine).unwrap();
        assert_eq!(neutral.rgb, [0x000000, 0xFFFFFF, 0x000000]);
        assert!(neutral.linear_mean.into_iter().all(|v| (v - 4. / 9.).abs() < 1e-12));
        assert_eq!(neutral.mean_preview, 0xB2B2B2);
        // Same-color roles still carry distinct geometric counts.
        assert_eq!(study([ids[0]; 3], Pattern::Rows, Pitch::Fine).unwrap().counts, [64, 64, 16]);
        let outside = id("7.5PB 1/38");
        assert!(!chips()[outside].in_gamut);
        for i in 0..3 {
            let mut refused = ids;
            refused[i] = outside;
            assert!(study(refused, Pattern::Checker, Pitch::Medium).is_none());
        }
        assert!(study([usize::MAX, ids[1], ids[2]], Pattern::Columns, Pitch::Coarse).is_none());
        eprintln!("NATIVE PATTERNED SURROUND EXACT AREAS AND LINEAR MEAN EXECUTED");
    }
}
