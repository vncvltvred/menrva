//! Original finite-grid optical exercises. Nominal equal-area cells
//! are not a retinal, monitor, pigment or ICC simulation. The sRGB
//! transfer is shared with the existing layer study; compare its code
//! values separately from true linear-light area means.
//!
//! Scientific basis: W3C CSS Color 4, sRGB and linear-light sRGB
//! (https://www.w3.org/TR/css-color-4/#predefined-sRGB);
//! W3C Compositing and Blending Level 1, source-over
//! (https://www.w3.org/TR/compositing-1/#simplealphacompositing).
//! Geometry here is original and does not reproduce any teaching plate.

use crate::colour_education::{compare_over, decode, encode};

pub const SIDE: usize = 16;
pub const CELLS: usize = SIDE * SIDE;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fraction {
    None,
    Quarter,
    #[default]
    Half,
    ThreeQuarters,
    Full,
}
impl Fraction {
    pub const ALL: [Self; 5] = [Self::None, Self::Quarter, Self::Half, Self::ThreeQuarters, Self::Full];
    pub const fn quarters(self) -> usize {
        match self {
            Self::None => 0,
            Self::Quarter => 1,
            Self::Half => 2,
            Self::ThreeQuarters => 3,
            Self::Full => 4,
        }
    }
    pub const fn percent(self) -> u8 {
        (25 * self.quarters()) as u8
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pattern {
    Stripes,
    #[default]
    Checker,
    Dots,
}
impl Pattern {
    pub const ALL: [Self; 3] = [Self::Stripes, Self::Checker, Self::Dots];
    pub const fn next(self) -> Self {
        match self {
            Self::Stripes => Self::Checker,
            Self::Checker => Self::Dots,
            Self::Dots => Self::Stripes,
        }
    }
    fn rank(self, x: usize, y: usize, scale: Scale) -> usize {
        let (x, y) = (x / scale.unit(), y / scale.unit());
        match self {
            Self::Stripes => x % 4,
            // A genuinely different alternating diagonal grid.
            Self::Checker => match (x % 2, y % 2) {
                (0, 0) => 0,
                (1, 0) => 2,
                (0, 1) => 3,
                _ => 1,
            },
            // Four equal ranks in a 4x4 microcell. Quarter is a
            // compact central dot, half adds a balanced pinwheel,
            // three quarters leaves four corners. No density guess.
            Self::Dots => match (x % 4, y % 4) {
                (1 | 2, 1 | 2) => 0,
                (2, 0) | (0, 1) | (3, 2) | (1, 3) => 1,
                (0 | 3, 0 | 3) => 3,
                _ => 2,
            },
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scale {
    #[default]
    Fine,
    Medium,
    Coarse,
}
impl Scale {
    pub const ALL: [Self; 3] = [Self::Fine, Self::Medium, Self::Coarse];
    pub const fn unit(self) -> usize {
        match self {
            Self::Fine => 1,
            Self::Medium => 2,
            Self::Coarse => 4,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    A,
    B,
    Target,
    NeutralGap,
}
pub fn spatial_cells(pattern: Pattern, scale: Scale, fraction: Fraction) -> [Cell; CELLS] {
    std::array::from_fn(
        |i| if pattern.rank(i % SIDE, i / SIDE, scale) < fraction.quarters() { Cell::A } else { Cell::B },
    )
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub a: usize,
    pub b: usize,
    pub target: usize,
    pub gap: usize,
}
pub fn counts(cells: &[Cell; CELLS]) -> Counts {
    let mut c = Counts::default();
    for &cell in cells {
        match cell {
            Cell::A => c.a += 1,
            Cell::B => c.b += 1,
            Cell::Target => c.target += 1,
            Cell::NeutralGap => c.gap += 1,
        }
    }
    c
}
/// Same 4x4 target cells in both contextual fields. The optional
/// 8x8 inner region adds an identical neutral two-cell-wide ring.
/// The visible colored field is exactly 240 or 192 equal cells;
/// both removed squares share the complete period of each fine
/// pattern. Thus A fraction remains exact rather than guessed from
/// the unoccluded portion of a pattern under a covered center.
pub fn context_cells(pattern: Pattern, fraction: Fraction, remote: bool) -> [Cell; CELLS] {
    std::array::from_fn(|i| {
        let (x, y) = (i % SIDE, i / SIDE);
        if (6..10).contains(&x) && (6..10).contains(&y) {
            Cell::Target
        } else if remote && (4..12).contains(&x) && (4..12).contains(&y) {
            Cell::NeutralGap
        } else if pattern.rank(x, y, Scale::Fine) < fraction.quarters() {
            Cell::A
        } else {
            Cell::B
        }
    })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    pub encoded: u32,
    pub linear: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AreaAverage {
    pub a: u32,
    pub b: u32,
    pub fraction: Fraction,
    pub areas: [usize; 2],
    pub mean: Pair,
}
/// Nominal area mean of two opaque RGB codes, not alpha or perceptual
/// fusion. The convex weighted channel sum is the same mathematical
/// operation as uniform source-over on an opaque background, so reuse
/// the verified transfer-function implementation, not a new gamma model.
pub fn area_average(a: u32, b: u32, fraction: Fraction) -> Option<AreaAverage> {
    let r = compare_over(a, b, fraction.percent())?;
    let n = CELLS * fraction.quarters() / 4;
    Some(AreaAverage { a, b, fraction, areas: [n, CELLS - n], mean: Pair { encoded: r.encoded, linear: r.linear } })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaneOrder {
    pub a: u32,
    pub b: u32,
    pub backing: u32,
    pub alpha_a: u8,
    pub alpha_b: u8,
    pub a_over_b: Pair,
    pub b_over_a: Pair,
}
fn weighted(input: [u32; 3], w: [u32; 3]) -> Pair {
    // Exact integer weights in ten-thousandths, no intermediate 8-bit
    // quantization of the bottom-layer composite. All inputs opaque
    // RGB codes, opacity is explicitly distinct from color bits.
    debug_assert_eq!(w.iter().sum::<u32>(), 10000);
    let mut encoded = 0;
    let mut linear = 0;
    for shift in [16, 8, 0] {
        let channels = input.map(|c| (c >> shift) & 255);
        let sum = channels.into_iter().zip(w).map(|(v, n)| v * n).sum::<u32>();
        encoded |= ((sum + 5000) / 10000) << shift;
        let light =
            channels.into_iter().zip(w).map(|(v, n)| decode(f64::from(v) / 255.) * f64::from(n) / 10000.).sum::<f64>();
        let v = (255. * encode(light.clamp(0., 1.)).clamp(0., 1.)).round() as u32;
        linear |= v << shift;
    }
    Pair { encoded, linear }
}
/// Two independent translucent planes over an opaque backing. A over B
/// and B over A are separately evaluated in encoded RGB and linear
/// light. Both final alpha values equal one; only the final code is
/// rounded. This is a hypothetical display study, not the engine's
/// compositing path or paint chemistry.
pub fn plane_order(a: u32, b: u32, backing: u32, alpha_a: u8, alpha_b: u8) -> Option<PlaneOrder> {
    if [a, b, backing].into_iter().any(|v| v > 0xff_ffff) || alpha_a > 100 || alpha_b > 100 {
        return None;
    }
    let (x, y) = (u32::from(alpha_a), u32::from(alpha_b));
    let input = [a, b, backing];
    let base = (100 - x) * (100 - y);
    Some(PlaneOrder {
        a,
        b,
        backing,
        alpha_a,
        alpha_b,
        a_over_b: weighted(input, [x * 100, (100 - x) * y, base]),
        b_over_a: weighted(input, [(100 - y) * x, y * 100, base]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optical_study_exact_pattern_area_all_scales_and_distinct_arrangements() {
        for f in Fraction::ALL {
            for scale in Scale::ALL {
                let mut rows = Vec::new();
                for pat in Pattern::ALL {
                    let grid = spatial_cells(pat, scale, f);
                    let n = counts(&grid);
                    assert_eq!(
                        n,
                        Counts { a: CELLS * f.quarters() / 4, b: CELLS * (4 - f.quarters()) / 4, target: 0, gap: 0 }
                    );
                    let avg = area_average(0xff0000, 0x0000ff, f).unwrap();
                    assert_eq!(avg.areas, [n.a, n.b]);
                    rows.push(grid);
                }
                if f.quarters() > 0 && f.quarters() < 4 {
                    assert_ne!(rows[0], rows[1]);
                    assert_ne!(rows[1], rows[2]);
                    assert_ne!(rows[0], rows[2]);
                }
            }
        }
        let white = area_average(0xffffff, 0, Fraction::Half).unwrap();
        assert_eq!(white.mean, Pair { encoded: 0x808080, linear: 0xbcbcbc });
        let red = area_average(0xff0000, 0x0000ff, Fraction::Half).unwrap();
        assert_eq!(red.mean, Pair { encoded: 0x800080, linear: 0xbc00bc });
        assert!(area_average(0x100_0000, 0, Fraction::Half).is_none());
        assert_eq!(
            area_average(0x123456, 0xefedcb, Fraction::None).unwrap().mean,
            Pair { encoded: 0xefedcb, linear: 0xefedcb }
        );
        assert_eq!(
            area_average(0x123456, 0xefedcb, Fraction::Full).unwrap().mean,
            Pair { encoded: 0x123456, linear: 0x123456 }
        );
    }
    #[test]
    fn optical_study_context_exact_identical_target_and_remote_area() {
        for f in Fraction::ALL {
            for pattern in Pattern::ALL {
                let a = context_cells(pattern, f, false);
                let b = context_cells(pattern, f, true);
                let n = counts(&a);
                let m = counts(&b);
                assert_eq!(
                    n,
                    Counts { a: 240 * f.quarters() / 4, b: 240 * (4 - f.quarters()) / 4, target: 16, gap: 0 }
                );
                assert_eq!(
                    m,
                    Counts { a: 192 * f.quarters() / 4, b: 192 * (4 - f.quarters()) / 4, target: 16, gap: 48 }
                );
                for i in 0..CELLS {
                    assert_eq!(a[i] == Cell::Target, b[i] == Cell::Target);
                    if b[i] != Cell::NeutralGap {
                        assert_eq!(a[i], b[i]);
                    }
                }
                let other = context_cells(pattern.next(), f, false);
                assert_eq!(counts(&other), n);
                if f.quarters() > 0 && f.quarters() < 4 {
                    assert_ne!(a, other);
                }
            }
        }
    }
    #[test]
    fn optical_study_three_plane_order_exact_and_no_intermediate_rounding() {
        let p = plane_order(0xff0000, 0x0000ff, 0xffffff, 50, 50).unwrap();
        assert_eq!(p.a_over_b, Pair { encoded: 0xbf4080, linear: 0xe189bc });
        assert_eq!(p.b_over_a, Pair { encoded: 0x8040bf, linear: 0xbc89e1 });
        // Intermediate 8-bit rounding would produce #252525 instead.
        let p = plane_order(0, 0, 0x9c9c9c, 37, 63).unwrap();
        assert_eq!(p.a_over_b, Pair { encoded: 0x242424, linear: 0x4f4f4f });
        assert_eq!(p.a_over_b, p.b_over_a);
        let bad = [
            plane_order(0x100_0000, 0, 0, 1, 1),
            plane_order(0, 0, 0x100_0000, 1, 1),
            plane_order(0, 0, 0, 101, 1),
            plane_order(0, 0, 0, 1, 101),
        ];
        assert!(bad.iter().all(Option::is_none));
        for a in [0, 0xffffff, 0x8e2f7a, 0x010203] {
            for b in [0, 0xffffff, 0x231456] {
                for bg in [0, 0xffffff, 0x9c9c9c] {
                    for n in 0..=100 {
                        let p = plane_order(a, b, bg, n, 0).unwrap();
                        let q = compare_over(a, bg, n).unwrap();
                        let q = Pair { encoded: q.encoded, linear: q.linear };
                        assert_eq!((p.a_over_b, p.b_over_a), (q, q));
                        let p = plane_order(a, b, bg, 0, n).unwrap();
                        let q = compare_over(b, bg, n).unwrap();
                        let q = Pair { encoded: q.encoded, linear: q.linear };
                        assert_eq!((p.a_over_b, p.b_over_a), (q, q));
                        let p = plane_order(a, b, bg, 100, n).unwrap();
                        assert_eq!(p.a_over_b, Pair { encoded: a, linear: a });
                        let swapped = plane_order(b, a, bg, n, 100).unwrap();
                        assert_eq!((p.a_over_b, p.b_over_a), (swapped.b_over_a, swapped.a_over_b));
                    }
                }
            }
        }
    }
}
