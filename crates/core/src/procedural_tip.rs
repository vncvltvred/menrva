//! Original editable tip silhouettes: deterministic 4×4 subpixel coverage in the native
//! source's 256×256 square. This is mark geometry, not a new pigment or brush engine.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipFamily {
    SplitChisel,
    BristleComb,
    FoldedNib,
}

impl TipFamily {
    pub const ALL: [Self; 3] = [Self::SplitChisel, Self::BristleComb, Self::FoldedNib];

    pub fn name(self) -> &'static str {
        match self {
            Self::SplitChisel => "Split chisel",
            Self::BristleComb => "Bristle comb",
            Self::FoldedNib => "Folded nib",
        }
    }

    pub fn detail_label(self) -> &'static str {
        match self {
            Self::SplitChisel => "Fork opening",
            Self::BristleComb => "Comb tooth count",
            Self::FoldedNib => "Shoulder lift",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::SplitChisel => "A slanted, beveled edge with an open fork.",
            Self::BristleComb => "A shared heel feeding separated tapered teeth.",
            Self::FoldedNib => "An oblique blade and raised, overlapping asymmetric shoulder.",
        }
    }
}

/// Width and detail are unitless design controls, not dimensions of a physical tool.
/// The finished mask is an ordinary native source and needs no new saved recipe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TipRecipe {
    family: TipFamily,
    width: u8,
    detail: u8,
}

impl TipRecipe {
    pub fn new(family: TipFamily, width: u8, detail: u8) -> Option<Self> {
        (width <= 100 && detail <= 100).then_some(Self { family, width, detail })
    }

    fn covers(self, x: i32, y: i32) -> bool {
        let w = i32::from(self.width);
        let d = i32::from(self.detail);
        match self.family {
            TipFamily::SplitChisel => {
                let h = 180 + 4 * w;
                let u = y - x / 5;
                let base = x.abs() <= 790 && u.abs() <= h && x.abs() + u.abs() / 2 <= 875;
                let opening = 30 + d * h / 300;
                let fork = x > 80 - 3 * d && (u - x / 12).abs() < opening;
                base && !fork
            }
            TipFamily::BristleComb => {
                let h = 260 + 5 * w;
                if !(-760..=760).contains(&x) || !(-h..h).contains(&y) {
                    return false;
                }
                let teeth = 3 + d / 25;
                if x <= -520 {
                    return true;
                }
                let rel = y + h;
                let lane = rel * teeth / (2 * h);
                // Distance to the centre of this tooth, in exact scaled coordinates.
                let offset = (2 * rel * teeth - (2 * lane + 1) * 2 * h).abs();
                let reach = 650 + if lane % 2 == 0 { 90 } else { -65 };
                // Narrow toward the tips; no geometry outside the finite tooth.
                let breadth = 310 - ((x + 520) * 120 / 1290).clamp(0, 120);
                x <= reach && offset * 1000 <= 4 * h * breadth
            }
            TipFamily::FoldedNib => {
                let h = 200 + 4 * w;
                let blade = (-790..=750).contains(&x) && (y + x / 3).abs() <= h * (1000 - x.abs() / 2) / 1000;
                let shoulder = (-610..=260).contains(&x)
                    && (y - (x / 4 + h / 2 + 30 + d)).abs() <= (h / 2 + 35) * (1000 - (x + 150).abs() / 2) / 1000;
                blade || shoulder
            }
        }
    }

    pub fn raster(self) -> Vec<u8> {
        // The native Source size is fixed. Each 1/4-pixel sample is located at its midpoint,
        // not on a pixel edge. Centered integer coordinates (-1023..1023).
        const N: usize = menrva_engine::textures::TEXTURE_SIZE;
        assert_eq!(N, 256, "native source contract changed");
        let mut out = vec![0; N * N];
        for py in 0..N {
            for px in 0..N {
                let mut covered = 0u16;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let x = (px * 8 + sx * 2 + 1) as i32 - 1024;
                        let y = (py * 8 + sy * 2 + 1) as i32 - 1024;
                        if self.covers(x, y) {
                            covered += 1;
                        }
                    }
                }
                out[py * N + px] = ((covered * 255 + 8) / 16) as u8;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn procedural_tip_actual_original_masks_distinct_bounded_and_antialiased() {
        let mut outputs = Vec::new();
        for family in TipFamily::ALL {
            assert!(TipRecipe::new(family, 101, 50).is_none());
            assert!(TipRecipe::new(family, 50, 101).is_none());
            let recipe = TipRecipe::new(family, 60, 50).unwrap();
            let pixels = recipe.raster();
            assert_eq!(pixels, recipe.raster());
            assert_eq!(pixels.len(), 256 * 256);
            assert!(pixels.iter().any(|&v| v == 255));
            assert!(pixels.iter().any(|&v| v > 0 && v < 255));
            for edge in 0..256 {
                assert_eq!(pixels[edge], 0);
                assert_eq!(pixels[255 * 256 + edge], 0);
                assert_eq!(pixels[edge * 256], 0);
                assert_eq!(pixels[edge * 256 + 255], 0);
            }
            assert_ne!(TipRecipe::new(family, 15, 50).unwrap().raster(), pixels);
            assert_ne!(
                TipRecipe::new(family, 60, 0).unwrap().raster(),
                TipRecipe::new(family, 60, 100).unwrap().raster()
            );
            outputs.push(pixels);
        }
        for i in 0..outputs.len() {
            for j in i + 1..outputs.len() {
                assert_ne!(outputs[i], outputs[j]);
            }
        }
        // Separate mechanisms, not just different area. The fork is open at the right, the
        // comb contains a shared heel and many separated tines, the shoulder changes upper reach.
        let split = TipRecipe::new(TipFamily::SplitChisel, 60, 80).unwrap();
        assert!(split.covers(-550, -110));
        assert!(!split.covers(620, 175));
        assert!(split.covers(620, 380));
        let comb = TipRecipe::new(TipFamily::BristleComb, 60, 100).unwrap();
        assert!((-550..550).all(|y| comb.covers(-650, y)));
        let transitions =
            (-550..550).zip(-549..551).filter(|&(a, b)| comb.covers(300, a) != comb.covers(300, b)).count();
        assert!(transitions >= 12, "separated tooth edges: {transitions}");
        let low = TipRecipe::new(TipFamily::FoldedNib, 60, 0).unwrap();
        let high = TipRecipe::new(TipFamily::FoldedNib, 60, 100).unwrap();
        assert!(low.covers(0, 0) && high.covers(0, 0));
        assert!(!low.covers(0, 510) && high.covers(0, 510));
    }
}
