//! Display-only study modes. Never apply to stored or exported artwork.
//!
//! Munsell neutral luminance: Centore (2011), Eq. 12, corrected ASTM
//! diffuser-relative quintic (also used by the existing Munsell atlas).
//! Boundaries are halfway in Munsell VALUE, not halfway in encoded RGB.
//! Machado, Oliveira and Fernandes (2009), IEEE TVCG 15(6):1291–1298,
//! DOI:10.1109/TVCG.2009.113. Published 0.5/1.0 linear-sRGB matrices.
//! Tritanomaly's spectral-shift approximation is not a tritanopia
//! model, including at the largest tabulated severity. These modes
//! model generic stimulus differences, never an individual's perception.
//! See docs/view-studies.md for sources and limits.

/// Closed, transient viewport selector; discriminants are a documented
/// GPU uniform convention, never artwork data or plugin ABI.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewStudy {
    #[default]
    Off = 0,
    Value3 = 1,
    Value5 = 2,
    Value11 = 3,
    Protan50 = 4,
    Protan100 = 5,
    Deutan50 = 6,
    Deutan100 = 7,
    Tritan50 = 8,
    Tritan100 = 9,
}

impl ViewStudy {
    pub const ALL: [Self; 10] = [
        Self::Off,
        Self::Value3,
        Self::Value5,
        Self::Value11,
        Self::Protan50,
        Self::Protan100,
        Self::Deutan50,
        Self::Deutan100,
        Self::Tritan50,
        Self::Tritan100,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Normal",
            Self::Value3 => "Munsell • 3 values",
            Self::Value5 => "Munsell • 5 values",
            Self::Value11 => "Munsell • 11 values",
            Self::Protan50 => "Protan 0.5",
            Self::Protan100 => "Protan 1.0",
            Self::Deutan50 => "Deutan 0.5",
            Self::Deutan100 => "Deutan 1.0",
            Self::Tritan50 => "Tritan anomaly 0.5",
            Self::Tritan100 => "Tritan anomaly 1.0",
        }
    }
    pub fn bands(self) -> Option<usize> {
        match self {
            Self::Value3 => Some(3),
            Self::Value5 => Some(5),
            Self::Value11 => Some(11),
            _ => None,
        }
    }
    pub fn matrix(self) -> Option<[[f64; 3]; 3]> {
        match self {
            Self::Protan50 => Some([
                [0.458064, 0.679578, -0.137642],
                [0.092785, 0.846313, 0.060902],
                [-0.007494, -0.016807, 1.024301],
            ]),
            Self::Protan100 => Some([
                [0.152286, 1.052583, -0.204868],
                [0.114503, 0.786281, 0.099216],
                [-0.003882, -0.048116, 1.051998],
            ]),
            Self::Deutan50 => {
                Some([[0.547494, 0.607765, -0.155259], [0.181692, 0.781742, 0.036566], [-0.010410, 0.027275, 0.983136]])
            }
            Self::Deutan100 => {
                Some([[0.367322, 0.860646, -0.227968], [0.280085, 0.672501, 0.047413], [-0.011820, 0.042940, 0.968881]])
            }
            Self::Tritan50 => {
                Some([[1.017277, 0.027029, -0.044306], [-0.006113, 0.958479, 0.047634], [0.006379, 0.248708, 0.744913]])
            }
            Self::Tritan100 => Some([
                [1.255528, -0.076749, -0.178779],
                [-0.078411, 0.930809, 0.147602],
                [0.004733, 0.691367, 0.303900],
            ]),
            _ => None,
        }
    }
    /// Approximate sRGB neutral swatch for each equal-value bin.
    /// Also the bin's value, not a fabricated exact surface measurement.
    pub fn reference(self, index: usize) -> Option<(f64, u8)> {
        let n = self.bands()?;
        if index >= n {
            return None;
        }
        let v = 10.0 * index as f64 / (n - 1) as f64;
        Some((v, encode8(neutral_y(v))))
    }
    /// CPU counterpart for small swatches/reference tests only. The
    /// viewport uses the same transform on the GPU after display conversion.
    pub fn swatch(self, rgb: [u8; 3]) -> [u8; 3] {
        if self == Self::Off {
            return rgb;
        }
        let [lr, lg, lb] = rgb.map(|n| decode(f64::from(n) / 255.0));
        if let Some(n) = self.bands() {
            let y = 0.2126390058715104 * lr + 0.715_168_678_767_756 * lg + 0.0721923153607337 * lb;
            return self.reference(band_at(y, n)).map_or(rgb, |(_, value)| [value; 3]);
        }
        self.matrix().map_or(rgb, |m| m.map(|[r, g, b]| encode8(r * lr + g * lg + b * lb)))
    }
    pub(crate) fn uniform(self) -> f32 {
        (self as u8) as f32
    }
}

fn neutral_y(v: f64) -> f64 {
    v * (1.1914 + v * (-0.22533 + v * (0.23352 + v * (-0.020484 + v * 0.00081939)))) / 100.0
}
fn band_at(y: f64, n: usize) -> usize {
    let mut lo = 0;
    let mut hi = n - 1;
    while lo < hi {
        let mid = (lo + hi) / 2;
        if y >= neutral_y(10.0 * (mid as f64 + 0.5) / (n - 1) as f64) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}
fn decode(x: f64) -> f64 {
    if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
}
fn encode8(x: f64) -> u8 {
    let x = x.clamp(0.0, 1.0);
    let e = if x <= 0.0031308 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
    (e * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn study_munsell_neutral_values_and_half_value_boundaries() {
        let expected = [0, 28, 49, 72, 96, 121, 147, 173, 200, 227, 255];
        for (i, n) in expected.into_iter().enumerate() {
            assert_eq!(ViewStudy::Value11.reference(i), Some((i as f64, n)));
            assert_eq!(ViewStudy::Value11.swatch([n; 3]), [n; 3]);
        }
        assert_eq!(ViewStudy::Value3.reference(1), Some((5.0, 121)));
        assert_eq!(ViewStudy::Value5.reference(1), Some((2.5, 60)));
        assert_eq!(ViewStudy::Value5.reference(3), Some((7.5, 187)));
        for n in [3, 5, 11] {
            for i in 0..n - 1 {
                let t = neutral_y(10.0 * (i as f64 + 0.5) / (n - 1) as f64);
                assert_eq!(band_at(t - 1e-9, n), i);
                assert_eq!(band_at(t, n), i + 1);
                assert_eq!(band_at(t + 1e-9, n), i + 1);
            }
        }
        assert_eq!(ViewStudy::Off.swatch([14, 71, 233]), [14, 71, 233]);
        assert_eq!(ViewStudy::Value11.swatch([0, 0, 0]), [0; 3]);
        assert_eq!(ViewStudy::Value11.swatch([255, 255, 255]), [255; 3]);
    }
    #[test]
    fn study_machado_linear_srgb_published_primary_and_mixed_vectors() {
        let input = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [125, 70, 200], [128, 128, 128], [255, 255, 255]];
        // Independent OETF/EOTF calculation from the published table;
        // saturated primaries discriminate encoded-channel application,
        // row/column transposition, omitted clipping and conflated models.
        let expected = [
            [[180, 86, 0], [215, 237, 0], [0, 70, 255], [67, 92, 202], [128, 128, 128], [255, 255, 255]],
            [[109, 95, 0], [255, 229, 0], [0, 89, 255], [0, 101, 204], [128, 128, 128], [255, 255, 255]],
            [[195, 118, 0], [205, 229, 46], [0, 54, 253], [69, 92, 198], [128, 128, 128], [255, 255, 255]],
            [[163, 144, 0], [239, 214, 58], [0, 61, 251], [0, 99, 197], [128, 128, 128], [255, 255, 255]],
            [[255, 0, 19], [46, 250, 137], [0, 62, 224], [119, 82, 178], [128, 128, 128], [255, 255, 255]],
            [[255, 0, 15], [0, 247, 217], [0, 107, 150], [108, 100, 129], [128, 128, 128], [255, 255, 255]],
        ];
        for (mode, gold) in ViewStudy::ALL[4..].iter().zip(expected) {
            for (rgb, want) in input.into_iter().zip(gold) {
                assert_eq!(mode.swatch(rgb), want, "{mode:?} {rgb:?}");
            }
            assert_eq!(mode.swatch([0; 3]), [0; 3]);
        }
    }
    #[test]
    fn study_board_and_canvas_share_exact_shader_math() {
        fn study(s: &str) -> &str {
            s.split_once("// BEGIN VIEW STUDY").unwrap().1.split_once("// END VIEW STUDY").unwrap().0
        }
        assert_eq!(study(include_str!("shaders/display.wgsl")), study(include_str!("shaders/board.wgsl")));
    }
}
