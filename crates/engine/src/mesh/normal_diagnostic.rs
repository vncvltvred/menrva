//! A bounded, read-only study of a retained RGBA8 tangent-space normal texture.
//! These are encoded vector statistics, not world/surface normals or a
//! measurement of height, roughness, geometry, or physical relief.

use sha2::{Digest, Sha256};

/// The largest normal texture admitted by the model renderer.
pub const MAX_SIDE: u32 = 4096;
/// At most this many evenly spaced sample centres per axis for angular work.
/// All texels are used for maps no larger than this.
pub const ANGULAR_SIDE: u32 = 256;
pub const TILT_BINS: usize = 12;
pub const AZIMUTH_BINS: usize = 8;

/// Why no map was analyzed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Dimensions,
    ByteLength,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AngularStudy {
    pub valid_samples: u32,
    /// Degrees from encoded +Z, including directions below the tangent plane.
    pub minimum_tilt: f64,
    pub mean_tilt: f64,
    pub maximum_tilt: f64,
    /// Counts in 15-degree bins [0,15), ... [165,180].
    pub tilt_histogram: [u32; TILT_BINS],
    /// Counts in 45-degree sectors centred on +U, +U/+V, +V, ... -V/+U.
    /// Directions within five degrees of either pole have no stable azimuth.
    pub azimuth_histogram: [u32; AZIMUTH_BINS],
    pub azimuth_indeterminate: u32,
    /// Before normalization, length of the decoded vector (dimensionless).
    pub minimum_length: f64,
    pub mean_length: f64,
    pub maximum_length: f64,
    /// Average of the normalized tangent-space vectors. Its magnitude,
    /// between zero and one, describes agreement rather than slope/height.
    pub mean_unit_vector: [f64; 3],
    pub resultant_length: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub side: u32,
    pub texels: u64,
    /// SHA-256 of every exact retained RGBA8 byte, in its existing row order.
    pub raw_sha256: [u8; 32],
    /// Exact count of the eight RGB8 neutral-centre triplets that the shader
    /// declines as zero directions (before any texture filtering).
    pub zero_direction_texels: u64,
    /// Valid raw directions with encoded Z < 0, not a declaration of bad art.
    pub negative_z_texels: u64,
    /// Alpha is not coverage in the normal shader; these are raw data counts.
    pub nonopaque_alpha_texels: u64,
    pub zero_alpha_texels: u64,
    /// Angular statistics are on this deterministic square sample grid.
    pub angular_side: u32,
    pub angular_zero_samples: u32,
    pub angles: Option<AngularStudy>,
}

impl Report {
    pub fn raw_sha256_hex(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::with_capacity(64);
        for b in self.raw_sha256 {
            let _ = write!(out, "{b:02x}");
        }
        out
    }
}

/// The shader decodes RGB as 2*c/255-1. For RGB8 the numerator 2*c-255
/// is odd. The rejection threshold |m|^2 <= 3.1/255^2 therefore matches
/// exactly the 8 combinations with each component 127 or 128 (squared
/// numerator length 3); the next possible squared numerator length is 11.
fn zero_direction(p: &[u8; 4]) -> bool {
    p[..3].iter().all(|&c| matches!(c, 127 | 128))
}

fn centre(i: u32, count: u32, side: u32) -> usize {
    ((2 * i + 1) * side / (2 * count)) as usize
}

/// One exact integer integrity scan and hash of at most a 4096-square map;
/// angular work never exceeds 65536 samples. No arrays proportional to
/// the source size, no image conversion, no inferred colour-space profile.
pub fn analyze(side: u32, rgba: &[u8]) -> Result<Report, Error> {
    if !(1..=MAX_SIDE).contains(&side) {
        return Err(Error::Dimensions);
    }
    let texels = u64::from(side) * u64::from(side);
    if rgba.len() as u64 != texels * 4 {
        return Err(Error::ByteLength);
    }
    let (pixels, _) = rgba.as_chunks::<4>();
    let raw_sha256 = Sha256::digest(rgba).into();
    let mut zero_direction_texels = 0;
    let mut negative_z_texels = 0;
    let mut nonopaque_alpha_texels = 0;
    let mut zero_alpha_texels = 0;
    for p in pixels {
        if zero_direction(p) {
            zero_direction_texels += 1;
        } else if p[2] < 128 {
            negative_z_texels += 1;
        }
        nonopaque_alpha_texels += u64::from(p[3] != 255);
        zero_alpha_texels += u64::from(p[3] == 0);
    }

    let angular_side = side.min(ANGULAR_SIDE);
    let mut angular_zero_samples = 0u32;
    let mut valid = 0;
    let mut tilt_histogram = [0; TILT_BINS];
    let mut azimuth_histogram = [0; AZIMUTH_BINS];
    let mut azimuth_indeterminate = 0;
    let mut tilt_min = f64::INFINITY;
    let mut tilt_max = 0.0f64;
    let mut tilt_sum = 0.0;
    let mut length_min = f64::INFINITY;
    let mut length_max = 0.0f64;
    let mut length_sum = 0.0;
    let mut sum_unit = [0.0; 3];
    let pole = 5.0f64.to_radians().sin();
    for y in 0..angular_side {
        let row = centre(y, angular_side, side) * side as usize;
        for x in 0..angular_side {
            let p = pixels.get(row + centre(x, angular_side, side)).ok_or(Error::ByteLength)?;
            if zero_direction(p) {
                angular_zero_samples += 1;
                continue;
            }
            let [x, y, z] = [p[0], p[1], p[2]].map(|v| 2.0 * f64::from(v) - 255.0);
            let tangent = x.hypot(y);
            let length = tangent.hypot(z);
            let tilt = tangent.atan2(z).to_degrees();
            tilt_min = tilt_min.min(tilt);
            tilt_max = tilt_max.max(tilt);
            tilt_sum += tilt;
            let decoded_length = length / 255.0;
            length_min = length_min.min(decoded_length);
            length_max = length_max.max(decoded_length);
            length_sum += decoded_length;
            let tilt_bin = ((tilt / 15.0) as usize).min(TILT_BINS - 1);
            *tilt_histogram.get_mut(tilt_bin).ok_or(Error::Dimensions)? += 1;
            if tangent / length < pole {
                azimuth_indeterminate += 1;
            } else {
                let azimuth = y.atan2(x).to_degrees().rem_euclid(360.0);
                let bin = ((azimuth + 22.5) / 45.0) as usize % AZIMUTH_BINS;
                *azimuth_histogram.get_mut(bin).ok_or(Error::Dimensions)? += 1;
            }
            for (sum, numerator) in sum_unit.iter_mut().zip([x, y, z]) {
                *sum += numerator / length;
            }
            valid += 1;
        }
    }
    let angles = (valid > 0).then(|| {
        let n = f64::from(valid);
        let mean_unit_vector = sum_unit.map(|x| x / n);
        let resultant_length = mean_unit_vector.iter().map(|x| x * x).sum::<f64>().sqrt().clamp(0.0, 1.0);
        AngularStudy {
            valid_samples: valid,
            minimum_tilt: tilt_min,
            mean_tilt: tilt_sum / n,
            maximum_tilt: tilt_max,
            tilt_histogram,
            azimuth_histogram,
            azimuth_indeterminate,
            minimum_length: length_min,
            mean_length: length_sum / n,
            maximum_length: length_max,
            mean_unit_vector,
            resultant_length,
        }
    });
    Ok(Report {
        side,
        texels,
        raw_sha256,
        zero_direction_texels,
        negative_z_texels,
        nonopaque_alpha_texels,
        zero_alpha_texels,
        angular_side,
        angular_zero_samples,
        angles,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoded_normal_counts_and_angles_distinguish_zero_from_flat_and_opposite() {
        let mut pixels = Vec::new();
        for i in 0..8u8 {
            pixels.extend([
                127 + (i & 1),
                127 + ((i >> 1) & 1),
                127 + ((i >> 2) & 1),
                if i == 0 {
                    0
                } else if i == 1 {
                    128
                } else {
                    255
                },
            ]);
        }
        pixels.extend([
            128, 128, 255, 255, 127, 127, 0, 128, 255, 128, 128, 0, 0, 127, 127, 255, 128, 255, 128, 255, 127, 0, 127,
            255, 218, 128, 218, 255, 37, 127, 37, 255,
        ]);
        let r = analyze(4, &pixels).unwrap();
        assert_eq!((r.texels, r.zero_direction_texels, r.negative_z_texels), (16, 8, 4));
        assert_eq!((r.nonopaque_alpha_texels, r.zero_alpha_texels), (4, 2));
        assert_eq!((r.angular_side, r.angular_zero_samples), (4, 8));
        let digest: [u8; 32] = Sha256::digest(&pixels).into();
        assert_eq!(r.raw_sha256, digest);
        assert_eq!(r.raw_sha256_hex(), "80e796e16eb93ac29b54e1a8748d30db570cab6c42e6a719191f4313fd970b73");
        let a = r.angles.unwrap();
        assert_eq!(a.valid_samples, 8);
        assert_eq!(a.tilt_histogram.iter().sum::<u32>(), 8);
        assert_eq!((a.tilt_histogram[0], a.tilt_histogram[11]), (1, 1));
        assert_eq!(a.azimuth_histogram, [2, 0, 1, 0, 2, 0, 1, 0]);
        assert_eq!(a.azimuth_indeterminate, 2);
        assert!((a.mean_tilt - 90.0).abs() < 1e-12);
        assert!(a.mean_unit_vector.iter().all(|x| x.abs() < 1e-12));
        assert!(a.resultant_length < 1e-12);
        let exact = (2.0f64.sqrt() / 255.0).atan().to_degrees();
        assert!((a.minimum_tilt - exact).abs() < 1e-12);
        assert!((a.maximum_tilt - (180.0 - exact)).abs() < 1e-12);
        let blank = analyze(1, &[128, 127, 128, 255]).unwrap();
        assert_eq!(blank.zero_direction_texels, 1);
        assert!(blank.angles.is_none());
        let despite_alpha = analyze(1, &[128, 128, 255, 0]).unwrap();
        assert_eq!(despite_alpha.zero_alpha_texels, 1);
        assert_eq!(despite_alpha.angles.unwrap().valid_samples, 1);
    }

    #[test]
    fn angular_sampling_is_bounded_but_integrity_and_digest_include_every_texel() {
        let side = ANGULAR_SIDE + 1;
        let mut pixels = [128u8, 128, 255, 255].repeat((side * side) as usize);
        // The centre grid for 257→256 skips row/column 128. A defect there
        // must still count in exact integrity and alter the entire-byte hash.
        let at = ((128 * side + 128) * 4) as usize;
        let first = analyze(side, &pixels).unwrap();
        pixels[at..at + 4].copy_from_slice(&[127, 128, 127, 0]);
        let r = analyze(side, &pixels).unwrap();
        assert_ne!(first.raw_sha256, r.raw_sha256);
        assert_eq!(r.zero_direction_texels, 1);
        assert_eq!(r.zero_alpha_texels, 1);
        assert_eq!((r.angular_side, r.angular_zero_samples), (ANGULAR_SIDE, 0));
        assert_eq!(first.angles, r.angles);
        assert_eq!(r.angles.unwrap().valid_samples, ANGULAR_SIDE * ANGULAR_SIDE);
        assert_eq!(analyze(0, &[]), Err(Error::Dimensions));
        assert_eq!(analyze(MAX_SIDE + 1, &[]), Err(Error::Dimensions));
        assert_eq!(analyze(2, &[0; 15]), Err(Error::ByteLength));
    }
}
