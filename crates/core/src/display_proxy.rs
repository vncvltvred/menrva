//! Bounded display-proxy reduction of straight integer RGB/gray samples.
//! Accumulate alpha-associated D50 XYZ over the exact source footprint,
//! then unassociate and clip/encode the target sRGB once. This is display
//! resampling, not physical paint mixing or a change to editable pixels.

use image::{DynamicImage, RgbaImage};
use menrva_engine::{
    cms::{self, IccProfile, MatrixTrcPcsInput, MatrixTrcPcsRgb8},
    profile::Profile,
};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Error {
    InvalidImage,
    UnsupportedProfile,
    TooLarge,
}

pub(crate) struct Source {
    profile: Arc<IccProfile>,
    same_srgb: bool,
}
impl Source {
    /// Untagged ordinary images retain the application's sRGB interpretation.
    /// Attached profiles must be the exact admitted RGB matrix/TRC bytes;
    /// names, approximate swatches, LUT fallbacks and gray ICCs are not proof.
    pub(crate) fn new(icc: Option<&[u8]>, has_color: bool) -> Result<Self, Error> {
        let srgb = cms::builtin(Profile::Srgb);
        let profile = match icc {
            None => srgb.clone(),
            Some(bytes) if has_color => {
                if let Some(known) = Profile::ALL.into_iter().map(cms::builtin).find(|p| p.bytes.as_slice() == bytes) {
                    known
                } else {
                    Arc::new(IccProfile::parse_embedded_matrix_rgb(bytes).ok_or(Error::UnsupportedProfile)?)
                }
            }
            Some(_) => return Err(Error::UnsupportedProfile),
        };
        let same_srgb = profile.bytes == srgb.bytes;
        Ok(Self { profile, same_srgb })
    }
}

pub(crate) fn fitted(w: u32, h: u32, most: u32) -> Option<(u32, u32)> {
    let long = w.max(h);
    if w == 0 || h == 0 || most == 0 {
        return None;
    }
    if long <= most {
        return Some((w, h));
    }
    let side = |n: u32| ((u64::from(n) * u64::from(most) + u64::from(long) / 2) / u64::from(long)).max(1) as u32;
    Some((side(w), side(h)))
}

pub(crate) fn srgb_icc() -> Vec<u8> {
    menrva_engine::icc::icc(Profile::Srgb)
}

/// Native perceptual-palette source admission. The palette is an sRGB
/// RGB8 collection rather than a collection of device-code coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteImageColorError {
    UnsupportedProfile,
    UnverifiedStraightAlpha,
    InvalidImage,
    TooLarge,
}
impl From<Error> for PaletteImageColorError {
    fn from(value: Error) -> Self {
        match value {
            Error::UnsupportedProfile => Self::UnsupportedProfile,
            Error::InvalidImage => Self::InvalidImage,
            Error::TooLarge => Self::TooLarge,
        }
    }
}

/// Convert every source pixel to an interpreted straight sRGB8 code at
/// its original dimensions. Never reduce spatially or change the alpha
/// admission policy. Untagged and exact built-in sRGB inputs retain the
/// prior byte conversion. Only supported attached matrix/TRC RGB bytes
/// are accepted; no name-based inference or profile fallback.
pub fn palette_image_srgb(
    picture: DynamicImage,
    icc: Option<&[u8]>,
    straight_alpha_verified: bool,
) -> Result<RgbaImage, PaletteImageColorError> {
    let Some(icc) = icc else { return Ok(picture.into_rgba8()) };
    let source = Source::new(Some(icc), picture.color().has_color())?;
    if source.same_srgb {
        return Ok(picture.into_rgba8());
    }
    // A codec may expose alpha without establishing whether its RGB
    // samples are associated (e.g. TIFF ExtraSamples). Do not apply a
    // nonlinear source profile to such samples as though straight.
    if picture.color().has_alpha() && !straight_alpha_verified {
        return Err(PaletteImageColorError::UnverifiedStraightAlpha);
    }
    let most = picture.width().max(picture.height());
    // Same bounded native PCS adapter; full-size target, no thumbnail.
    // The desktop decoder separately keeps its original 256 MiB limit.
    Ok(reduce(&picture, &source, most, 512 << 20)?)
}

fn target() -> Result<&'static MatrixTrcPcsRgb8, Error> {
    static TARGET: OnceLock<Option<MatrixTrcPcsRgb8>> = OnceLock::new();
    TARGET.get_or_init(|| cms::builtin(Profile::Srgb).matrix_trc_pcs_rgb8()).as_ref().ok_or(Error::UnsupportedProfile)
}

fn allocation(source: &DynamicImage, w: u32, h: u32, sample_max: u16, budget: u64) -> Result<usize, Error> {
    let target = u64::from(w).checked_mul(u64::from(h)).and_then(|n| n.checked_mul(4)).ok_or(Error::TooLarge)?;
    let tables = 3 * (u64::from(sample_max) + 1) * 8;
    // Reserve two target buffers in the bound; rotation may require a second.
    let extra = target.checked_mul(2).and_then(|n| n.checked_add(tables)).ok_or(Error::TooLarge)?;
    let total = (source.as_bytes().len() as u64).checked_add(extra).ok_or(Error::TooLarge)?;
    if total > budget || crate::device::short_of_memory(extra) {
        return Err(Error::TooLarge);
    }
    usize::try_from(target).map_err(|_| Error::TooLarge)
}

/// No full-size f64 or expanded RGBA16 copy. Read decoded native integer
/// channels directly; source LUT, output RGBA8 and accumulator are bounded.
pub(crate) fn reduce(source: &DynamicImage, profile: &Source, most: u32, budget: u64) -> Result<RgbaImage, Error> {
    let (sw, sh) = (source.width(), source.height());
    let (dw, dh) = fitted(sw, sh, most).ok_or(Error::InvalidImage)?;
    let sample_max = match source {
        DynamicImage::ImageLuma8(_)
        | DynamicImage::ImageLumaA8(_)
        | DynamicImage::ImageRgb8(_)
        | DynamicImage::ImageRgba8(_) => 255,
        DynamicImage::ImageLuma16(_)
        | DynamicImage::ImageLumaA16(_)
        | DynamicImage::ImageRgb16(_)
        | DynamicImage::ImageRgba16(_) => 65535,
        _ => return Err(Error::InvalidImage),
    };
    let count = allocation(source, dw, dh, sample_max, budget)?;
    // No spatial weighting or profile conversion at all. Retain the hidden
    // encoded RGB of an unchanged-size image, as in the incumbent proxy.
    if (sw, sh) == (dw, dh) && profile.same_srgb {
        return Ok(source.to_rgba8());
    }
    let pcs = profile.profile.matrix_trc_pcs_input(sample_max).ok_or(Error::UnsupportedProfile)?;
    let target = target()?;
    let pass = |p: [u8; 4]| p.map(u16::from);
    let out = match source {
        DynamicImage::ImageLuma8(v) => filter((sw, sh), (dw, dh), count, &pcs, target, sample_max, |x, y| {
            let [g] = v.get_pixel(x, y).0;
            pass([g, g, g, 255])
        }),
        DynamicImage::ImageLumaA8(v) => filter((sw, sh), (dw, dh), count, &pcs, target, sample_max, |x, y| {
            let [g, a] = v.get_pixel(x, y).0;
            pass([g, g, g, a])
        }),
        DynamicImage::ImageRgb8(v) => filter((sw, sh), (dw, dh), count, &pcs, target, sample_max, |x, y| {
            let [r, g, b] = v.get_pixel(x, y).0;
            pass([r, g, b, 255])
        }),
        DynamicImage::ImageRgba8(v) => {
            filter((sw, sh), (dw, dh), count, &pcs, target, sample_max, |x, y| pass(v.get_pixel(x, y).0))
        }
        DynamicImage::ImageLuma16(v) => filter((sw, sh), (dw, dh), count, &pcs, target, sample_max, |x, y| {
            let [g] = v.get_pixel(x, y).0;
            [g, g, g, 65535]
        }),
        DynamicImage::ImageLumaA16(v) => filter((sw, sh), (dw, dh), count, &pcs, target, sample_max, |x, y| {
            let [g, a] = v.get_pixel(x, y).0;
            [g, g, g, a]
        }),
        DynamicImage::ImageRgb16(v) => filter((sw, sh), (dw, dh), count, &pcs, target, sample_max, |x, y| {
            let [r, g, b] = v.get_pixel(x, y).0;
            [r, g, b, 65535]
        }),
        DynamicImage::ImageRgba16(v) => {
            filter((sw, sh), (dw, dh), count, &pcs, target, sample_max, |x, y| v.get_pixel(x, y).0)
        }
        _ => return Err(Error::InvalidImage),
    }?;
    RgbaImage::from_raw(dw, dh, out).ok_or(Error::InvalidImage)
}

fn filter(
    (sw, sh): (u32, u32),
    (dw, dh): (u32, u32),
    count: usize,
    pcs: &MatrixTrcPcsInput,
    target: &MatrixTrcPcsRgb8,
    sample_max: u16,
    at: impl Fn(u32, u32) -> [u16; 4],
) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    out.try_reserve_exact(count).map_err(|_| Error::TooLarge)?;
    let quantize = |a: f64| (a * 255.0).round().clamp(0.0, 255.0) as u8;
    let same = (sw, sh) == (dw, dh);
    let (sw64, sh64, dw64, dh64) = (u64::from(sw), u64::from(sh), u64::from(dw), u64::from(dh));
    let denom = sw64 as f64 * sh64 as f64 * f64::from(sample_max);
    for y in 0..dh {
        let (top, bottom) = (u64::from(y) * sh64, (u64::from(y) + 1) * sh64);
        for x in 0..dw {
            if same {
                let [r, g, b, a] = at(x, y);
                let xyz = pcs.xyz([r, g, b]).ok_or(Error::UnsupportedProfile)?;
                let [r, g, b] = target.rgb8(xyz).ok_or(Error::UnsupportedProfile)?;
                out.extend_from_slice(&[r, g, b, quantize(f64::from(a) / f64::from(sample_max))]);
                continue;
            }
            let (left, right) = (u64::from(x) * sw64, (u64::from(x) + 1) * sw64);
            let mut xyz = [0.0; 3];
            let mut alpha = 0.0;
            for sy in top / dh64..bottom.div_ceil(dh64) {
                let wy = bottom.min((sy + 1) * dh64) - top.max(sy * dh64);
                for sx in left / dw64..right.div_ceil(dw64) {
                    let wx = right.min((sx + 1) * dw64) - left.max(sx * dw64);
                    let [r, g, b, a] = at(sx as u32, sy as u32);
                    if a == 0 {
                        continue;
                    }
                    let weight = wx as f64 * wy as f64 * f64::from(a);
                    let v = pcs.xyz([r, g, b]).ok_or(Error::UnsupportedProfile)?;
                    for (s, c) in xyz.iter_mut().zip(v) {
                        *s += weight * c;
                    }
                    alpha += weight;
                }
            }
            let a = quantize(alpha / denom);
            if alpha == 0.0 || a == 0 {
                out.extend_from_slice(&[0; 4]);
                continue;
            }
            let [r, g, b] = target.rgb8(xyz.map(|v| v / alpha)).ok_or(Error::UnsupportedProfile)?;
            out.extend_from_slice(&[r, g, b, a]);
        }
    }
    if out.len() != count {
        return Err(Error::InvalidImage);
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    /// Genuine PNG16 fixture, preserving alpha codes below one RGBA8 step.
    pub(crate) fn png16(width: u32, height: u32, pixels: &[[u16; 4]], icc: Option<&[u8]>) -> Vec<u8> {
        let mut out = Vec::new();
        let mut info = png::Info::with_size(width, height);
        info.color_type = png::ColorType::Rgba;
        info.bit_depth = png::BitDepth::Sixteen;
        info.icc_profile = icc.map(std::borrow::Cow::Borrowed);
        {
            let mut encoder = png::Encoder::with_info(&mut out, info).unwrap();
            encoder.set_compression(png::Compression::Fast);
            let mut w = encoder.write_header().unwrap();
            let bytes: Vec<_> = pixels.iter().flatten().flat_map(|v| v.to_be_bytes()).collect();
            w.write_image_data(&bytes).unwrap();
            w.finish().unwrap();
        }
        out
    }

    #[test]
    fn original_depth_matrix_tables_match_actual_cms_not_rounded_display_codes() {
        let p3 = cms::builtin(Profile::DisplayP3);
        let s = cms::builtin(Profile::Srgb);
        let input = p3.matrix_trc_pcs_input(65535).unwrap();
        let output = s.matrix_trc_pcs_rgb8().unwrap();
        for i in 0..257u32 {
            let rgb = [(i * 255) as u16, ((i * 11_773) % 65_536) as u16, ((i * 27_293) % 65_536) as u16];
            let exact = p3.to_xyz(&rgb.map(|v| f64::from(v) / 65535.0));
            let got = input.xyz(rgb).unwrap();
            for (x, y) in exact.into_iter().zip(got) {
                assert!((x - y).abs() < 1e-13);
            }
            let expected = s.from_xyz(exact).into_iter().map(|v| (v * 255.0).round() as u8).collect::<Vec<_>>();
            let actual = output.rgb8(got).unwrap();
            assert_eq!(actual.as_slice(), expected.as_slice());
        }
        assert!(p3.matrix_trc_pcs_input(256).is_none());
        assert!(output.rgb8([f64::NAN, 0.0, 0.0]).is_none());
        eprintln!("NATIVE ORIGINAL DEPTH CMS TABLES EXECUTED");
    }

    #[test]
    fn perceptual_palette_profile_adapter_refuses_unverified_alpha_and_unsupported_profile() {
        let image = DynamicImage::ImageRgba8(image::RgbaImage::from_raw(1, 1, vec![128, 160, 80, 129]).unwrap());
        let p3 = menrva_engine::icc::icc(Profile::DisplayP3);
        let srgb = menrva_engine::icc::icc(Profile::Srgb);
        assert_eq!(palette_image_srgb(image.clone(), None, false).unwrap().into_raw(), [128, 160, 80, 129]);
        assert_eq!(palette_image_srgb(image.clone(), Some(&srgb), false).unwrap().into_raw(), [128, 160, 80, 129]);
        assert_eq!(
            palette_image_srgb(image.clone(), Some(&p3), false),
            Err(PaletteImageColorError::UnverifiedStraightAlpha)
        );
        assert_eq!(
            palette_image_srgb(image.clone(), Some(b"unusable ICC"), true),
            Err(PaletteImageColorError::UnsupportedProfile)
        );
        assert_eq!(
            palette_image_srgb(DynamicImage::new_luma8(1, 1), Some(&p3), true),
            Err(PaletteImageColorError::UnsupportedProfile)
        );
        assert_eq!(palette_image_srgb(image, Some(&p3), true).unwrap().into_raw(), [119, 161, 67, 129]);
    }

    #[test]
    fn original_alpha_and_unclipped_pcs_survive_area_resampling() {
        let low = [[65535, 0, 0, 128], [0, 0, 65535, 256]];
        let source =
            DynamicImage::ImageRgba16(image::ImageBuffer::from_raw(2, 1, low.into_iter().flatten().collect()).unwrap());
        let srgb = Source::new(None, true).unwrap();
        assert_eq!(reduce(&source, &srgb, 1, 64 << 20).unwrap().into_raw(), [156, 0, 213, 1]);
        // Original-depth is essential: reducing to 8 bits first loses the red weight.
        let early = DynamicImage::ImageRgba8(source.to_rgba8());
        assert_ne!(reduce(&early, &srgb, 1, 64 << 20).unwrap().into_raw(), [156, 0, 213, 1]);
        // Exact source footprint ignores hidden RGB and preserves tiny nonzero weights.
        let hidden = DynamicImage::ImageRgba16(
            image::ImageBuffer::from_raw(2, 1, vec![65535, 0, 0, 512, 0, 65535, 65535, 0]).unwrap(),
        );
        assert_eq!(reduce(&hidden, &srgb, 1, 64 << 20).unwrap().into_raw(), [255, 0, 0, 1]);
        let wide = Source::new(Some(&menrva_engine::icc::icc(Profile::DisplayP3)), true).unwrap();
        let red_black = DynamicImage::ImageRgba16(
            image::ImageBuffer::from_raw(2, 1, vec![65535, 0, 0, 65535, 0, 0, 0, 65535]).unwrap(),
        );
        assert_eq!(reduce(&red_black, &wide, 1, 64 << 20).unwrap().into_raw(), [205, 0, 0, 255]);
        assert_eq!(reduce(&red_black, &srgb, 1, 64 << 20).unwrap().into_raw(), [188, 0, 0, 255]);
        assert!(matches!(Source::new(Some(b"unusable ICC"), true), Err(Error::UnsupportedProfile)));
        assert!(matches!(reduce(&red_black, &wide, 1, 64), Err(Error::TooLarge)));
        eprintln!("NATIVE ORIGINAL DEPTH ALPHA WEIGHTED PCS PROXY EXECUTED");
    }
}
