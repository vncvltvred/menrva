//! An explicit paired opaque-backing proof of one admitted RGBA snapshot.
//! Linear-light sRGB source-over; not pigment, surface reflectance, engine
//! blend mode replication, calibrated display or physical paper simulation.
//! W3C Compositing 1 §5.1 and CSS Color 4 §10.2–3.
use super::{AlphaPolicy, AnalysisError, AnalysisOptions, Encoding, Region, admitted_dimensions, decode, node, y};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub roi: Region,
    /// Two opaque neutral encoded sRGB bytes, not linear Y.
    pub grounds: [u8; 2],
    /// Explicit minimum absolute linear-Y difference for an edge to count.
    pub threshold: f64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Source(AnalysisError),
    Threshold,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Source(e) => std::fmt::Display::fmt(e, f),
            Self::Threshold => f.write_str("Edge threshold must be finite and in 0.001–1.0 linear Y"),
        }
    }
}
impl std::error::Error for Error {}
impl From<AnalysisError> for Error {
    fn from(e: AnalysisError) -> Self {
        Self::Source(e)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Change {
    #[default]
    Absent = 0,
    StableQuiet = 1,
    StableEdge = 2,
    Lost = 3,
    Gained = 4,
    Reversed = 5,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub total: u32,
    pub quiet: u32,
    pub stable: u32,
    pub lost: u32,
    pub gained: u32,
    pub reversed: u32,
}
impl Counts {
    fn add(&mut self, c: Change) {
        match c {
            Change::Absent => return,
            Change::StableQuiet => self.quiet += 1,
            Change::StableEdge => self.stable += 1,
            Change::Lost => self.lost += 1,
            Change::Gained => self.gained += 1,
            Change::Reversed => self.reversed += 1,
        }
        self.total += 1;
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Proof {
    pub options: Options,
    /// Two actual opaque output sRGB previews (RGB triples, not source writes).
    pub previews: [Vec<[u8; 3]>; 2],
    /// Exact original alpha bytes, before either mathematical composition.
    pub alpha: Vec<u8>,
    pub empty: u32,
    pub partial: u32,
    pub opaque: u32,
    pub alpha_sum: u64,
    pub mean_y: [f64; 2],
    pub ground_y: [f64; 2],
    /// B minus A; mean absolute sensitivity on all ROI cells, incl. gaps.
    pub mean_delta_y: f64,
    pub mean_abs_delta_y: f64,
    /// Right and down classifications indexed by each original ROI sample.
    /// Boundary-facing slots are Absent, never fabricated or counted.
    pub right: Vec<Change>,
    pub down: Vec<Change>,
    pub x: Counts,
    pub y: Counts,
}
fn encoded(v: f64) -> u8 {
    let v = v.clamp(0., 1.);
    ((if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1. / 2.4) - 0.055 }) * 255.).round().clamp(0., 255.) as u8
}
fn classify(a: f64, b: f64, t: f64) -> Change {
    match (a.abs() >= t, b.abs() >= t) {
        (false, false) => Change::StableQuiet,
        (true, false) => Change::Lost,
        (false, true) => Change::Gained,
        (true, true) if a.is_sign_positive() != b.is_sign_positive() => Change::Reversed,
        (true, true) => Change::StableEdge,
    }
}
/// Both opaque hypothetical output images use the same one source and
/// explicitly different ground codes. All ROI cells are known after
/// source-over, including alpha=0; no inferred surface behind the artwork.
pub fn prove(width: u32, height: u32, rgba: &[u8], encoding: Encoding, options: Options) -> Result<Proof, Error> {
    if !options.threshold.is_finite() || !(0.001..=1.).contains(&options.threshold) {
        return Err(Error::Threshold);
    }
    let admitted = AnalysisOptions { roi: options.roi, alpha: AlphaPolicy::ExcludeTransparent, bands: Vec::new() };
    let (sw, w, h, _) = admitted_dimensions(width, height, rgba, encoding, &admitted)?;
    let n = w.checked_mul(h).ok_or(AnalysisError::InvalidDimensions)?;
    let grounds = options.grounds.map(|v| decode(f64::from(v) / 255.));
    let mut out = Proof {
        options,
        previews: std::array::from_fn(|_| Vec::with_capacity(n)),
        alpha: Vec::with_capacity(n),
        empty: 0,
        partial: 0,
        opaque: 0,
        alpha_sum: 0,
        mean_y: [0.; 2],
        ground_y: grounds,
        mean_delta_y: 0.,
        mean_abs_delta_y: 0.,
        right: vec![Change::Absent; n],
        down: vec![Change::Absent; n],
        x: Counts::default(),
        y: Counts::default(),
    };
    let mut luminance = Vec::with_capacity(n);
    for row in 0..h {
        for col in 0..w {
            let i = ((options.roi.y as usize + row) * sw + options.roi.x as usize + col) * 4;
            let p: [u8; 4] = rgba
                .get(i..i + 4)
                .ok_or(AnalysisError::InvalidLength)?
                .try_into()
                .map_err(|_| AnalysisError::InvalidLength)?;
            let a = p[3];
            out.alpha.push(a);
            out.alpha_sum += u64::from(a);
            match a {
                0 => out.empty += 1,
                255 => out.opaque += 1,
                _ => out.partial += 1,
            }
            // Shared exact admission and unpremultiplication (encoded code × coverage).
            let color = node(p, encoding, AlphaPolicy::ExcludeTransparent, 0.)?.rgb();
            let t = f64::from(a) / 255.;
            let mut yy = [0.; 2];
            for (((ground, luminance), mean), preview) in
                grounds.into_iter().zip(&mut yy).zip(&mut out.mean_y).zip(&mut out.previews)
            {
                let composed = color.map(|v| v * t + ground * (1. - t));
                *luminance = y(composed);
                *mean += *luminance;
                preview.push(composed.map(encoded));
            }
            let d = yy[1] - yy[0];
            out.mean_delta_y += d;
            out.mean_abs_delta_y += d.abs();
            luminance.push(yy);
        }
    }
    let div = n as f64;
    out.mean_y = out.mean_y.map(|v| v / div);
    out.mean_delta_y /= div;
    out.mean_abs_delta_y /= div;
    for row in 0..h {
        for col in 0..w {
            let i = row * w + col;
            let a = *luminance.get(i).ok_or(AnalysisError::InvalidDimensions)?;
            if col + 1 < w {
                let b = *luminance.get(i + 1).ok_or(AnalysisError::InvalidDimensions)?;
                let c = classify(b[0] - a[0], b[1] - a[1], options.threshold);
                *out.right.get_mut(i).ok_or(AnalysisError::InvalidDimensions)? = c;
                out.x.add(c);
            }
            if row + 1 < h {
                let b = *luminance.get(i + w).ok_or(AnalysisError::InvalidDimensions)?;
                let c = classify(b[0] - a[0], b[1] - a[1], options.threshold);
                *out.down.get_mut(i).ok_or(AnalysisError::InvalidDimensions)? = c;
                out.y.add(c);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn options(w: u32, h: u32) -> Options {
        Options { roi: Region { x: 0, y: 0, width: w, height: h }, grounds: [0, 255], threshold: 0.05 }
    }
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-12, "{a} != {b}")
    }
    #[test]
    fn scientific_ground_real_linear_source_over_alpha_and_polarity() {
        // Opaque gray -> transparent: dark background negative edge, white positive.
        let p = [128, 128, 128, 255, 99, 240, 72, 0, 255, 0, 0, 128];
        let r = prove(3, 1, &p, Encoding::SrgbStraightRgba8, options(3, 1)).unwrap();
        assert_eq!(r.alpha, [255, 0, 128]);
        assert_eq!((r.empty, r.partial, r.opaque, r.alpha_sum), (1, 1, 1, 383));
        assert_eq!(r.previews[0], [[128; 3], [0; 3], [188, 0, 0]]);
        assert_eq!(r.previews[1], [[128; 3], [255; 3], [255, 187, 187]]);
        assert_eq!(r.right[0], Change::Reversed);
        assert_eq!(r.right[1], Change::Reversed);
        assert_eq!(r.x.reversed, 2);
        assert_eq!(r.x.total, 2);
        assert_eq!(r.y.total, 0);
        near(r.mean_delta_y, (255. - 128. + 255.) / (3. * 255.));
        near(r.mean_abs_delta_y, r.mean_delta_y);
        let mut reversed = options(3, 1);
        reversed.grounds.reverse();
        let s = prove(3, 1, &p, Encoding::SrgbStraightRgba8, reversed).unwrap();
        assert_eq!(s.previews, [r.previews[1].clone(), r.previews[0].clone()]);
        assert_eq!(s.right, r.right);
        near(s.mean_delta_y, -r.mean_delta_y);
    }
    #[test]
    fn scientific_ground_same_alpha_premult_exact_and_forged_refusal() {
        let s = [255, 0, 0, 128, 0, 0, 0, 0];
        let p = [128, 0, 0, 128, 0, 0, 0, 0];
        assert_eq!(
            prove(2, 1, &s, Encoding::SrgbStraightRgba8, options(2, 1)).unwrap(),
            prove(2, 1, &p, Encoding::SrgbPremultipliedRgba8, options(2, 1)).unwrap()
        );
        assert_eq!(
            prove(2, 1, &s, Encoding::SrgbPremultipliedRgba8, options(2, 1)),
            Err(Error::Source(AnalysisError::InvalidPremultiplication))
        );
        assert!(prove(2, 1, &s, Encoding::DisplayP3Rgba8, options(2, 1)).is_err());
        assert!(prove(2, 1, &s[..7], Encoding::SrgbStraightRgba8, options(2, 1)).is_err());
        let mut o = options(2, 1);
        o.threshold = f64::NAN;
        assert_eq!(prove(2, 1, &s, Encoding::SrgbStraightRgba8, o), Err(Error::Threshold));
    }
    #[test]
    fn scientific_ground_real_lost_gained_edges_and_equal_ground_control() {
        // Clear -> white is visible only over black; clear -> black only over white.
        let p = [0, 0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 0];
        let r = prove(2, 2, &p, Encoding::SrgbStraightRgba8, options(2, 2)).unwrap();
        assert_eq!(r.right, [Change::Lost, Change::Absent, Change::Gained, Change::Absent]);
        assert_eq!(r.down, [Change::Gained, Change::Lost, Change::Absent, Change::Absent]);
        assert_eq!((r.x.total, r.y.total), (2, 2));
        let mut o = options(2, 2);
        o.grounds = [128, 128];
        let equal = prove(2, 2, &p, Encoding::SrgbStraightRgba8, o).unwrap();
        assert_eq!(equal.previews[0], equal.previews[1]);
        assert_eq!(equal.mean_delta_y, 0.);
        assert_eq!((equal.x.lost, equal.y.gained, equal.x.reversed), (0, 0, 0));
        let mut o = options(1, 1);
        o.roi.x = 1;
        o.roi.y = 0;
        let cropped = prove(2, 2, &p, Encoding::SrgbStraightRgba8, o).unwrap();
        assert_eq!(cropped.alpha, [255]);
        assert_eq!(cropped.previews[0], [[255; 3]]);
        assert_eq!(cropped.x.total + cropped.y.total, 0);
    }
}
