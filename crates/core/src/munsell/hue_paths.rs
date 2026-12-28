//! Numerical hue paths for a staged atlas display code. A linear-light
//! dilution toward equal-Y neutral and a radial CIELAB contraction
//! need not have the same hue angle or chroma. Inspired by hue-purity
//! studies, not a simulation of observer hue or the Abney effect.
use super::{RGB_TO_XYZ, XYZ_TO_RGB, chips, decode, measurement, mul, notation, preview};

pub const PRESETS: [u8; 5] = [0, 25, 50, 75, 100];
type Triple = [f64; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    LinearLight,
    FixedLabHue,
}
impl Path {
    pub const ALL: [Self; 2] = [Self::LinearLight, Self::FixedLabHue];
    fn index(self) -> usize {
        match self {
            Self::LinearLight => 0,
            Self::FixedLabHue => 1,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::LinearLight => "Linear-light dilution", // i18n: literal — canonical receipt path.
            Self::FixedLabHue => "Fixed Lab hue contraction", // i18n: literal — canonical receipt path.
        }
    }
}

fn decode_rgb(rgb: u32) -> Triple {
    [16, 8, 0].map(|shift| decode(f64::from((rgb >> shift) & 255) / 255.0))
}

fn lab(linear: Triple, white: Triple) -> Triple {
    let mut value = measurement::xyz_lab(mul(RGB_TO_XYZ, linear), white);
    // Equal-channel sRGB is defined on the adopted white axis. Preserve
    // its exact mathematical neutrality, not matrix arithmetic residue.
    if linear[0] == linear[1] && linear[1] == linear[2] {
        value[1] = 0.;
        value[2] = 0.;
    }
    value
}
fn hue([_, a, b]: Triple) -> Option<f64> {
    if a == 0. && b == 0. {
        return None;
    }
    let h = b.atan2(a).to_degrees().rem_euclid(360.);
    Some(if h == 360. { 0. } else { h })
}
fn difference(h: f64, reference: f64) -> f64 {
    (h - reference + 180.).rem_euclid(360.) - 180.
}
fn angle_text(value: Option<f64>) -> String {
    value.map_or_else(
        || "—".to_owned(),
        |h| {
            let result = measurement::displayed_rounded(h, 3, false);
            if result == "360.000" { "0.000".to_owned() } else { result }
        },
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayCode {
    pub rgb: u32,
    pub lab: Triple,
    pub relative_y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// Theoretical target, before any sRGB8 quantization.
    pub lab: Triple,
    /// Prequantized linear-light channels, not clipped.
    pub linear: Triple,
    pub relative_y: f64,
    pub hue: Option<f64>,
    pub hue_drift: Option<f64>,
    /// Separate admitted, actually drawable code and its own nominal
    /// Lab / relative luminance after quantization. None means no swatch.
    pub code: Option<DisplayCode>,
}
impl Sample {
    pub fn chroma(&self) -> f64 {
        self.lab[1].hypot(self.lab[2])
    }
    pub fn hue_text(&self) -> String {
        angle_text(self.hue)
    }
    pub fn drift_text(&self) -> String {
        self.hue_drift.map_or_else(|| "—".to_owned(), |v| measurement::displayed_rounded(v, 3, true))
    }
}

fn sample(target: Triple, linear: Triple, h: Option<f64>, drift: Option<f64>, white: Triple) -> Sample {
    let relative_y = mul(RGB_TO_XYZ, linear)[1] / white[1];
    let code = if linear.into_iter().all(|v| (0.0..=1.0).contains(&v)) {
        let (rgb, admitted) = preview(linear);
        admitted.then(|| {
            let actual = decode_rgb(rgb);
            DisplayCode { rgb, lab: lab(actual, white), relative_y: mul(RGB_TO_XYZ, actual)[1] / white[1] }
        })
    } else {
        None
    };
    Sample { lab: target, linear, relative_y, hue: h, hue_drift: drift, code }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Study {
    source: usize,
    percent: u8,
    source_lab: Triple,
    source_y: f64,
    samples: [Sample; 2],
}

/// Stage a real displayable chromatic reference, rather than its physical
/// renotation XYZ or an outside-gamut clipped preview. Both paths use
/// the same decoded atlas RGB8 code and the corresponding D65 white.
pub fn study(source: usize, percent: u8) -> Option<Study> {
    let chip = chips().get(source)?;
    if percent > 100 || chip.hue.is_none() || !chip.in_gamut {
        return None;
    }
    let rgb = decode_rgb(chip.rgb);
    let white = mul(RGB_TO_XYZ, [1.; 3]);
    let source_lab = lab(rgb, white);
    let source_hue = hue(source_lab)?;
    let source_y = mul(RGB_TO_XYZ, rgb)[1] / white[1];
    let neutral = [source_y; 3];
    let samples = match percent {
        0 => [sample(source_lab, rgb, Some(source_hue), Some(0.), white); 2],
        100 => [sample([source_lab[0], 0., 0.], neutral, None, None, white); 2],
        _ => {
            let t = f64::from(percent) / 100.;
            let light = rgb.map(|v| v * (1. - t) + source_y * t);
            let light_lab = lab(light, white);
            let light_hue = hue(light_lab);
            let light_drift = light_hue.map(|h| difference(h, source_hue));
            let radial = [source_lab[0], source_lab[1] * (1. - t), source_lab[2] * (1. - t)];
            let radial_rgb = mul(XYZ_TO_RGB, measurement::lab_xyz(radial, white).ok()?);
            [
                sample(light_lab, light, light_hue, light_drift, white),
                // The authored a*, b* are scaled by the same positive
                // factor, so their theoretical hue is exactly unchanged.
                sample(radial, radial_rgb, Some(source_hue), Some(0.), white),
            ]
        }
    };
    Some(Study { source, percent, source_lab, source_y, samples })
}

impl Study {
    pub fn source(&self) -> usize {
        self.source
    }
    pub fn percent(&self) -> u8 {
        self.percent
    }
    pub fn source_lab(&self) -> Triple {
        self.source_lab
    }
    pub fn source_y(&self) -> f64 {
        self.source_y
    }
    pub fn sample(&self, path: Path) -> Sample {
        self.samples[path.index()]
    }

    /// Copy the shared exact source and both numerical paths at the
    /// five presets plus the artist's selected step (only once).
    pub fn receipt(&self) -> String {
        let chip = &chips()[self.source];
        let mut result = format!(
            "Equal-Y chroma paths · staged {} · atlas index {} · exact display code #{:06X}\nNominal D65 sRGB code basis, not renotation XYZ or a physical pigment.\nShared target L*: {}; relative Y (Yw=1): {}; selected neutral fraction: {}%\n", // i18n: literal — canonical scientific receipt.
            notation(chip),
            self.source,
            chip.rgb,
            self.source_lab[0],
            self.source_y,
            self.percent,
        ); // i18n: literal — canonical study receipt.
        result.push_str(
            "Percent\tPath\tTarget L*\tTarget a*\tTarget b*\tC*\tTarget h_ab degrees\tTarget hue delta degrees\tLinear R\tLinear G\tLinear B\tPrequantized relative Y\tCode sRGB8\tCode L*\tCode a*\tCode b*\tCode relative Y\n", // i18n: literal — canonical scientific receipt.
        );
        let mut steps = PRESETS.to_vec();
        if !steps.contains(&self.percent) {
            steps.push(self.percent);
            steps.sort_unstable();
        }
        for step in steps {
            if let Some(pair) = study(self.source, step) {
                for path in Path::ALL {
                    let s = pair.sample(path);
                    let [l, a, b] = s.lab;
                    let [r, g, bl] = s.linear;
                    let hue = s.hue.map_or_else(|| "undefined".to_owned(), |v| v.to_string()); // i18n: literal — canonical scientific value.
                    let drift = s.hue_drift.map_or_else(|| "undefined".to_owned(), |v| v.to_string()); // i18n: literal — canonical scientific value.
                    result.push_str(&format!(
                        "{step}\t{}\t{l}\t{a}\t{b}\t{}\t{hue}\t{drift}\t{r}\t{g}\t{bl}\t{}\t",
                        path.label(),
                        s.chroma(),
                        s.relative_y,
                    ));
                    if let Some(c) = s.code {
                        let [l, a, b] = c.lab;
                        result.push_str(&format!("#{:06X}\t{l}\t{a}\t{b}\t{}\n", c.rgb, c.relative_y));
                    } else {
                        result.push_str("outside sRGB; no preview\tn/a\tn/a\tn/a\tn/a\n"); // i18n: literal — canonical scientific status.
                    }
                }
            }
        }
        result.push_str(
            "Derived numerical samples, not atlas references. Shared Y is nominal before quantization. No observer hue, Abney-effect prediction, calibration or paint mixing claim.", // i18n: literal — canonical receipt limitation.
        );
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::munsell::lookup_notation;

    #[test]
    fn equal_y_paths_exact_source_and_independent_numeric_hue_split() {
        let source = lookup_notation("10R 6/16").unwrap();
        assert_eq!(chips()[source].rgb, 0xFC6015);
        let original = study(source, 0).unwrap();
        for path in Path::ALL {
            let sample = original.sample(path);
            assert_eq!(sample.code.unwrap().rgb, 0xFC6015);
            assert_eq!(sample.hue_drift, Some(0.));
            assert_eq!(sample.lab, original.source_lab());
        }
        assert!((original.source_y() - 0.2911875692222234).abs() < 1e-13);
        for (actual, expected) in
            original.source_lab().into_iter().zip([60.88629487565039, 56.73415434052826, 66.14343466224325])
        {
            assert!((actual - expected).abs() < 1e-9);
        }
        let halfway = study(source, 50).unwrap();
        let light = halfway.sample(Path::LinearLight);
        let radial = halfway.sample(Path::FixedLabHue);
        assert_eq!(light.code.unwrap().rgb, 0xD07D6C);
        assert_eq!(radial.code.unwrap().rgb, 0xD07E5A);
        assert!((light.hue.unwrap() - 37.0692823850427).abs() < 1e-9);
        assert!((light.hue_drift.unwrap() + 12.309563478958154).abs() < 1e-9);
        assert!((light.chroma() - 38.33775937930198).abs() < 1e-9);
        assert!((radial.hue.unwrap() - 49.37884586400085).abs() < 1e-9);
        assert!((radial.chroma() - 43.57097146510886).abs() < 1e-9);
        assert_eq!(radial.hue_drift, Some(0.));
        assert!((light.code.unwrap().relative_y - 0.2916154038040661).abs() < 1e-12);
        assert!((radial.code.unwrap().relative_y - 0.29071519262115203).abs() < 1e-12);
        // The displayed quantization changes Y separately; do not call
        // the two actual sRGB8 swatches exactly equiluminant.
        assert_ne!(light.code.unwrap().relative_y, radial.code.unwrap().relative_y);
        for step in 0..=100 {
            let pair = study(source, step).unwrap();
            assert_eq!(pair.source, source);
            assert_eq!(pair.percent, step);
            for path in Path::ALL {
                let s = pair.sample(path);
                assert!((s.relative_y - original.source_y()).abs() < 1e-9);
                assert!((s.lab[0] - original.source_lab()[0]).abs() < 1e-9);
                assert!(s.code.is_some());
                assert_eq!(s.hue.is_none(), step == 100);
            }
        }
        let neutral = study(source, 100).unwrap();
        assert_eq!(neutral.sample(Path::LinearLight), neutral.sample(Path::FixedLabHue));
        let n = neutral.sample(Path::LinearLight);
        assert_eq!(n.code.unwrap().rgb, 0x939393);
        assert_eq!(n.lab[1..], [0., 0.]);
        assert_eq!(n.code.unwrap().lab[1..], [0., 0.]);
        assert_eq!((n.hue, n.hue_drift), (None, None));
        // A weaker red gives genuinely distinct target paths even when
        // both quantize to the exact same displayed code.
        let close = study(lookup_notation("5R 5/2").unwrap(), 50).unwrap();
        assert_eq!(close.sample(Path::LinearLight).code.unwrap().rgb, 0x827776);
        assert_eq!(close.sample(Path::FixedLabHue).code.unwrap().rgb, 0x827776);
        assert_ne!(close.sample(Path::LinearLight).lab, close.sample(Path::FixedLabHue).lab);
        assert!(study(lookup_notation("N 5/").unwrap(), 50).is_none());
        assert!(study(lookup_notation("7.5PB 1/38").unwrap(), 50).is_none());
        assert!(study(source, 101).is_none());
        assert!(study(usize::MAX, 50).is_none());
        // Explicit mathematical outside domain never creates a clipped
        // swatch, independently of the currently admitted atlas paths.
        let white = mul(RGB_TO_XYZ, [1.; 3]);
        assert!(sample([50., 100., 0.], [1.01, 0.1, 0.1], Some(0.), Some(0.), white).code.is_none());
        assert!(sample([50., 100., 0.], [-0.001, 0.1, 0.1], Some(0.), Some(0.), white).code.is_none());
        assert_eq!(angle_text(Some(359.9999)), "0.000");
        assert_eq!(difference(1., 359.), 2.);
        assert_eq!(difference(359., 1.), -2.);
        let receipt = study(source, 99).unwrap().receipt();
        assert!(receipt.contains("staged 10R 6/16"));
        assert!(receipt.contains("#FC6015"));
        assert!(receipt.contains("selected neutral fraction: 99%"));
        let rows =
            receipt.lines().filter(|line| line.split('\t').next().unwrap().parse::<u8>().is_ok()).collect::<Vec<_>>();
        assert_eq!(rows.len(), 12);
        assert_eq!(rows.iter().filter(|r| r.starts_with("99\t")).count(), 2);
        assert_eq!(rows.iter().filter(|r| r.starts_with("100\t") && r.contains("undefined\tundefined")).count(), 2);
        eprintln!("NATIVE EQUAL-Y HUE PATHS EXACT SOURCE, NOMINAL Y AND INDEPENDENT CODE ORACLE EXECUTED");
    }
}
