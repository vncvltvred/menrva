//! Original static shape-adjustment exercise, inspired by familiar-object
//! achromatic adjustment studies, not an experimental stimulus or model of
//! an observer. Hansen et al. (2006) doi:10.1038/nn1794; Olkkonen et al.
//! (2008) doi:10.1167/8.5.13. Neither source's images are used.
use super::{D65, RGB_TO_XYZ, XYZ_TO_RGB, decode, measurement, mul, preview, xyz};

pub const SIDE: usize = 24;
pub const CELLS: usize = SIDE * SIDE;
pub const FOREGROUND: usize = 126;
pub const GROUND: u32 = 0x606060;
pub const LIGHTNESS: [u8; 3] = [50, 60, 70];
pub const LIMIT: i8 = 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Plate {
    #[default]
    Fruit,
    Geometric,
}
impl Plate {
    pub const ALL: [Self; 2] = [Self::Fruit, Self::Geometric];
    pub fn index(self) -> usize {
        match self {
            Self::Fruit => 0,
            Self::Geometric => 1,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Fruit => "Banana silhouette",     // i18n: literal — canonical receipt role.
            Self::Geometric => "Geometric control", // i18n: literal — canonical receipt role.
        }
    }
}

/// Original opaque cell masks. The banana's two tapering tips, curved
/// concavity and broad belly differ from the compact rectangle. Both
/// occupy exactly 126 cells, on the same 24 x 24 field. The contours,
/// object familiarity and spatial distributions are deliberately NOT
/// matched; only foreground/background area and nominal settings are.
pub fn mask(plate: Plate) -> [bool; CELLS] {
    std::array::from_fn(|i| {
        let (x, y) = (i % SIDE, i / SIDE);
        match plate {
            Plate::Geometric => (5..19).contains(&x) && (7..16).contains(&y),
            Plate::Fruit => {
                let spans = match y {
                    4 => [(3, 5), (0, 0)],
                    5 | 6 => [(3, 6), (0, 0)],
                    7 => [(3, 7), (20, 22)],
                    8 => [(3, 8), (19, 22)],
                    9 => [(3, 9), (18, 22)],
                    10 => [(4, 10), (17, 21)],
                    11 => [(4, 12), (15, 21)],
                    12 | 13 => [(5, 21), (0, 0)],
                    14 => [(6, 20), (0, 0)],
                    15 => [(7, 19), (0, 0)],
                    16 => [(9, 17), (0, 0)],
                    17 => [(11, 15), (0, 0)],
                    _ => [(0, 0), (0, 0)],
                };
                spans.into_iter().any(|(a, b)| (a..b).contains(&x))
            }
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    target: [i16; 3],
    rgb: u32,
    displayed_lab: [f64; 3],
}
impl Sample {
    pub fn target(&self) -> [i16; 3] {
        self.target
    }
    pub fn rgb(&self) -> u32 {
        self.rgb
    }
    /// Nominal CIELAB of the quantized sRGB8 code, not a measurement of
    /// a screen. In particular, the shared target L* need not produce
    /// exactly equal realized L* after eight-bit channel quantization.
    pub fn displayed_lab(&self) -> [f64; 3] {
        self.displayed_lab
    }
}
fn sample(lightness: u8, ab: [i8; 2]) -> Option<Sample> {
    if !LIGHTNESS.contains(&lightness) || ab.into_iter().any(|v| !(-LIMIT..=LIMIT).contains(&v)) {
        return None;
    }
    let target = [i16::from(lightness), i16::from(ab[0]), i16::from(ab[1])];
    let white = xyz(D65.0, D65.1, 1.0);
    let tristimulus = measurement::lab_xyz(target.map(f64::from), white).ok()?;
    let linear = mul(XYZ_TO_RGB, tristimulus);
    // No clipped preview admission. This bounded design is deliberately
    // inside nominal sRGB, even at the allowed combination extremes.
    if !linear.into_iter().all(|v| (0.0..=1.0).contains(&v)) {
        return None;
    }
    let (rgb, in_gamut) = preview(linear);
    if !in_gamut {
        return None;
    }
    let actual = [16, 8, 0].map(|shift| decode(f64::from((rgb >> shift) & 255) / 255.0));
    let displayed_lab = measurement::xyz_lab(mul(RGB_TO_XYZ, actual), white);
    Some(Sample { target, rgb, displayed_lab })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Study {
    samples: [Sample; 2],
}
/// Caller-owned, independently authored a*/b* for the two roles, with
/// one shared nominal L*. Nothing is inferred or automatically adjusted.
pub fn study(lightness: u8, fruit: [i8; 2], geometric: [i8; 2]) -> Option<Study> {
    Some(Study { samples: [sample(lightness, fruit)?, sample(lightness, geometric)?] })
}
impl Study {
    pub fn sample(&self, plate: Plate) -> Sample {
        let [fruit, geometric] = self.samples;
        match plate {
            Plate::Fruit => fruit,
            Plate::Geometric => geometric,
        }
    }
    pub fn difference(&self) -> [i16; 2] {
        let [_, fa, fb] = self.samples[0].target;
        let [_, ga, gb] = self.samples[1].target;
        [fa - ga, fb - gb]
    }
    pub fn receipt(&self, left: Plate) -> String {
        let right = match left {
            Plate::Fruit => Plate::Geometric,
            Plate::Geometric => Plate::Fruit,
        };
        let mut result = format!(
            "Familiar shape neutral adjustment · nominal CIELAB D65 / sRGB8\nLeft: {}; right: {}\nEach plate: {FOREGROUND} foreground cells; {} ground cells; ground #{GROUND:06X}\n", // i18n: literal — canonical study receipt.
            left.label(),
            right.label(),
            CELLS - FOREGROUND
        ); // i18n: literal — canonical study receipt.
        for plate in Plate::ALL {
            let sample = self.sample(plate);
            let [l, a, b] = sample.target();
            let [dl, da, db] = sample.displayed_lab();
            result.push_str(&format!(
                "{} · target L*a*b*: {l}, {a}, {b} · sRGB #{:06X}\nNominal code L*a*b*: {dl:.9}, {da:.9}, {db:.9}\n", // i18n: literal — canonical study receipt.
                plate.label(),
                sample.rgb(),
            )); // i18n: literal — canonical study receipt.
        }
        let [a, b] = self.difference();
        result.push_str(&format!(
            "Authored fruit − control target: Δa* {a:+}; Δb* {b:+}\nOriginal static simplified shapes; not calibrated stimuli, measured observer bias, a perceptual prediction or a memory-color index." // i18n: literal — canonical study receipt.
        )); // i18n: literal — canonical study receipt.
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn familiar_shape_exact_matched_area_and_nominal_d65_neutral_adjustment() {
        let [fruit, shape] = Plate::ALL.map(mask);
        assert_ne!(fruit, shape);
        for actual in [&fruit, &shape] {
            assert_eq!(actual.iter().filter(|&&v| v).count(), FOREGROUND);
            assert_eq!(actual.iter().filter(|&&v| !v).count(), CELLS - FOREGROUND);
        }
        assert!(fruit[4 * SIDE + 3]);
        assert!(!fruit[4 * SIDE + 11]);
        assert!(fruit[13 * SIDE + 11]);
        assert!(shape[7 * SIDE + 5]);
        assert!(!shape[6 * SIDE + 5]);

        // Independent D65 inverse and IEC sRGB transfer oracle, not a
        // memory-color prediction. All bounded integer settings admit.
        for (lightness, neutral) in LIGHTNESS.into_iter().zip([0x777777, 0x919191, 0xABABAB]) {
            let neutral_pair = study(lightness, [0, 0], [0, 0]).unwrap();
            assert_eq!(neutral_pair.sample(Plate::Fruit), neutral_pair.sample(Plate::Geometric));
            assert_eq!(neutral_pair.sample(Plate::Fruit).rgb(), neutral);
            assert_eq!(neutral_pair.difference(), [0, 0]);
            for a in -LIMIT..=LIMIT {
                for b in -LIMIT..=LIMIT {
                    assert!(sample(lightness, [a, b]).is_some());
                }
            }
        }
        let adjusted = study(60, [4, -12], [-6, 4]).unwrap();
        let fruit = adjusted.sample(Plate::Fruit);
        let geometric = adjusted.sample(Plate::Geometric);
        assert_eq!(fruit.target(), [60, 4, -12]);
        assert_eq!(geometric.target(), [60, -6, 4]);
        assert_eq!(fruit.rgb(), 0x8D8FA6);
        assert_eq!(geometric.rgb(), 0x889489);
        assert_eq!(adjusted.difference(), [10, -16]);
        for (actual, expected) in fruit.displayed_lab().into_iter().zip(FRUIT_LAB) {
            assert!((actual - expected).abs() < 1e-8);
        }
        for (actual, expected) in geometric.displayed_lab().into_iter().zip(CONTROL_LAB) {
            assert!((actual - expected).abs() < 1e-8);
        }
        assert_ne!(fruit.displayed_lab()[0], geometric.displayed_lab()[0]);
        let receipt = adjusted.receipt(Plate::Geometric);
        assert!(receipt.contains("Left: Geometric control; right: Banana silhouette"));
        assert!(receipt.contains("126 foreground cells; 450 ground cells; ground #606060"));
        assert!(receipt.contains("target L*a*b*: 60, 4, -12 · sRGB #8D8FA6"));
        assert!(receipt.contains("Δa* +10; Δb* -16"));
        assert!(study(49, [0; 2], [0; 2]).is_none());
        assert!(study(60, [21, 0], [0; 2]).is_none());
        assert!(study(60, [0; 2], [0, -21]).is_none());
        eprintln!("NATIVE FAMILIAR SHAPE EXACT AREAS, D65 SETTINGS AND INDEPENDENT CODES EXECUTED");
    }
    const FRUIT_LAB: [f64; 3] = [59.943538279963946, 4.113082732443929, -12.334500345613119];
    const CONTROL_LAB: [f64; 3] = [60.0870057127006, -6.504580713245556, 4.33801290869209];
}
