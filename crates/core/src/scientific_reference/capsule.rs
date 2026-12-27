//! A bounded standalone record of an already-admitted reference study.
//! The file contains source identity facts, original-image coordinates and a
//! numerical fit, never the original image, source path, ICC/EXIF bytes or
//! inferred physical/color calibration. Replay requires explicit exact source
//! bytes and recomputes the fit. This is an interchange record, not a signature.
use super::{
    CaptureFormat, CaptureReceipt, Dimensions, Fingerprint, Landmark, Point, ReferenceError, Registration,
    TransformKind, fit, read_bounded_original,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const MAX_STUDY_CAPSULE_BYTES: u64 = 64 * 1024;
const SCHEMA: &str = "menrva-reference-study-1";
const SCOPE: &str = "upright-image-pixels-unmanaged-not-calibrated";

#[derive(Debug, thiserror::Error)]
pub enum CapsuleError {
    #[error("study capsule exceeds its bounded size")]
    Budget,
    #[error("invalid or unsupported reference study capsule")]
    Invalid,
    #[error("selected original does not match the capsule source receipt")]
    ChangedSource,
    #[error("recorded geometry or fit does not match the recomputed study")]
    ChangedResult,
    #[error(transparent)]
    Reference(#[from] ReferenceError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StudyLandmark {
    pub normalized: Point,
    pub target: Point,
}
pub struct ReplayedStudy {
    pub kind: TransformKind,
    pub landmarks: Vec<StudyLandmark>,
}
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Stamp {
    bytes: u64,
    sha256: String,
}
impl From<Fingerprint> for Stamp {
    fn from(f: Fingerprint) -> Self {
        Self { bytes: f.bytes, sha256: f.hex() }
    }
}
impl Stamp {
    fn valid(&self, limit: u64) -> bool {
        self.bytes > 0
            && self.bytes <= limit
            && self.sha256.len() == 64
            && self.sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }
}
#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum ImageFormat {
    Png,
    Jpeg,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Source {
    original: Stamp,
    format: ImageFormat,
    encoded_dimensions: [u32; 2],
    upright_dimensions: [u32; 2],
    preview_dimensions: [u32; 2],
    bits_per_sample_or_index: u8,
    encoded_components: u8,
    decoded_bits_per_pixel: u16,
    icc: Option<Stamp>,
    exif: Option<Stamp>,
    exif_orientation: Option<u8>,
    applied_orientation: u8,
}
fn dimensions(d: Dimensions) -> [u32; 2] {
    [d.width, d.height]
}
impl From<CaptureReceipt> for Source {
    fn from(r: CaptureReceipt) -> Self {
        let d = r.upright_dimensions();
        let preview = crate::reference_picture_size(d.width, d.height);
        Self {
            original: r.fingerprint().into(),
            format: match r.format() {
                CaptureFormat::Png => ImageFormat::Png,
                CaptureFormat::Jpeg => ImageFormat::Jpeg,
            },
            encoded_dimensions: dimensions(r.file_dimensions()),
            upright_dimensions: dimensions(d),
            preview_dimensions: [preview.width, preview.height],
            bits_per_sample_or_index: r.encoded_bits_per_component(),
            encoded_components: r.encoded_components(),
            decoded_bits_per_pixel: r.decoded_bits_per_pixel(),
            icc: r.icc().map(Stamp::from),
            exif: r.exif().map(Stamp::from),
            exif_orientation: r.orientation(),
            applied_orientation: r.applied_orientation(),
        }
    }
}
impl Source {
    fn valid(&self) -> bool {
        let [width, height] = self.encoded_dimensions;
        let encoded = Dimensions { width, height };
        let [width, height] = self.upright_dimensions;
        let upright = Dimensions { width, height };
        if !encoded.admitted() || !upright.admitted() {
            return false;
        }
        let expected = crate::reference_picture_size(upright.width, upright.height);
        let meta_limit = super::MAX_METADATA_BYTES as u64;
        self.original.valid(super::MAX_FILE_BYTES)
            && self.icc.as_ref().is_none_or(|s| s.valid(meta_limit))
            && self.exif.as_ref().is_none_or(|s| s.valid(meta_limit))
            && self.preview_dimensions == [expected.width, expected.height]
            && self.bits_per_sample_or_index > 0
            && self.encoded_components > 0
            && self.decoded_bits_per_pixel > 0
            && self.exif_orientation.is_none_or(|o| (1..=8).contains(&o))
            && (1..=8).contains(&self.applied_orientation)
    }
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Method {
    Similarity,
    Affine,
}
impl From<TransformKind> for Method {
    fn from(value: TransformKind) -> Self {
        match value {
            TransformKind::Similarity => Self::Similarity,
            TransformKind::Affine => Self::Affine,
        }
    }
}
impl From<Method> for TransformKind {
    fn from(value: Method) -> Self {
        match value {
            Method::Similarity => Self::Similarity,
            Method::Affine => Self::Affine,
        }
    }
}
// Locale-independent round-tripping decimal strings avoid making the wire
// depend on a JSON library's optional f64 parsing feature. Inputs are finite
// and strictly bounded when staged and when replayed.
fn number(value: f64) -> String {
    format!("{value:e}")
}
fn numeric(text: &str) -> Result<f64, CapsuleError> {
    if text.is_empty() || text.len() > 32 || text.trim() != text {
        return Err(CapsuleError::Invalid);
    }
    let value = text.parse::<f64>().map_err(|_| CapsuleError::Invalid)?;
    if !value.is_finite() {
        return Err(CapsuleError::Invalid);
    }
    Ok(value)
}
fn pair(p: Point) -> [String; 2] {
    [number(p.x), number(p.y)]
}
fn point([x, y]: &[String; 2]) -> Result<Point, CapsuleError> {
    Ok(Point { x: numeric(x)?, y: numeric(y)? })
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    normalized_source: [String; 2],
    upright_source_px: [String; 2],
    manual_target_px: [String; 2],
}
impl Pair {
    fn input(&self) -> Result<StudyLandmark, CapsuleError> {
        let normalized = point(&self.normalized_source)?;
        let target = point(&self.manual_target_px)?;
        if !normalized.unit() || !target.valid() {
            return Err(CapsuleError::Invalid);
        }
        Ok(StudyLandmark { normalized, target })
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Fit {
    method: Method,
    landmarks: Vec<Pair>,
    // Orientation-preserving map [a b; c d] * upright point + translation.
    matrix_abcd: [String; 4],
    translation_xy: [String; 2],
    rms_residual_px: String,
    max_residual_px: String,
}
impl Fit {
    fn create(receipt: CaptureReceipt, method: TransformKind, inputs: &[StudyLandmark]) -> Result<Self, CapsuleError> {
        if inputs.len() > super::MAX_LANDMARKS {
            return Err(CapsuleError::Budget);
        }
        let dim = receipt.upright_dimensions();
        let size = crate::reference_picture_size(dim.width, dim.height);
        let map = receipt.proxy(size.width, size.height)?;
        let mut landmarks = Vec::with_capacity(inputs.len());
        let mut actual = Vec::with_capacity(inputs.len());
        for input in inputs {
            let source = map
                .normalized_to_proxy(input.normalized)
                .and_then(|p| map.proxy_to_upright(p))
                .ok_or(CapsuleError::Invalid)?;
            if !input.target.valid() {
                return Err(CapsuleError::Invalid);
            }
            actual.push(Landmark { source, target: input.target });
            landmarks.push(Pair {
                normalized_source: pair(input.normalized),
                upright_source_px: pair(source),
                manual_target_px: pair(input.target),
            });
        }
        let r: Registration = fit(method, &actual)?;
        Ok(Self {
            method: method.into(),
            landmarks,
            matrix_abcd: [r.a, r.b, r.c, r.d].map(number),
            translation_xy: [r.tx, r.ty].map(number),
            rms_residual_px: number(r.rms()),
            max_residual_px: number(r.max_error()),
        })
    }
    fn inputs(&self) -> Result<Vec<StudyLandmark>, CapsuleError> {
        if self.landmarks.len() > super::MAX_LANDMARKS {
            return Err(CapsuleError::Budget);
        }
        let minimum = if self.method == Method::Similarity { 2 } else { 3 };
        if self.landmarks.len() < minimum {
            return Err(CapsuleError::Invalid);
        }
        for item in &self.landmarks {
            if !point(&item.upright_source_px)?.valid() {
                return Err(CapsuleError::Invalid);
            }
        }
        for output in self.matrix_abcd.iter().chain(&self.translation_xy) {
            let _ = numeric(output)?;
        }
        if numeric(&self.rms_residual_px)? < 0.0 || numeric(&self.max_residual_px)? < 0.0 {
            return Err(CapsuleError::Invalid);
        }
        self.landmarks.iter().map(Pair::input).collect()
    }
    // The algorithm is versioned by the schema. A small numerical tolerance
    // allows ordinary cross-platform rounding while refusing altered output
    // or large implementation drift. Exact source-byte receipt is separate.
    fn same_result(&self, other: &Self) -> Result<bool, CapsuleError> {
        fn close(a: &str, b: &str) -> Result<bool, CapsuleError> {
            let (x, y) = (numeric(a)?, numeric(b)?);
            Ok((x - y).abs() <= 1e-8 + 1e-10 * x.abs().max(y.abs()))
        }
        if self.method != other.method || self.landmarks.len() != other.landmarks.len() {
            return Ok(false);
        }
        for (a, b) in self.landmarks.iter().zip(&other.landmarks) {
            for (x, y) in a.upright_source_px.iter().zip(&b.upright_source_px) {
                if !close(x, y)? {
                    return Ok(false);
                }
            }
        }
        for (x, y) in self
            .matrix_abcd
            .iter()
            .zip(&other.matrix_abcd)
            .chain(self.translation_xy.iter().zip(&other.translation_xy))
            .chain([(&self.rms_residual_px, &other.rms_residual_px), (&self.max_residual_px, &other.max_residual_px)])
        {
            if !close(x, y)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReferenceStudyCapsule {
    schema: String,
    scope: String,
    source: Source,
    registration: Option<Fit>,
}
impl ReferenceStudyCapsule {
    /// A receipt alone is allowed. When landmarks are included, they must be
    /// complete and form a valid fit; partial or degenerate targets are refused.
    pub fn new(receipt: CaptureReceipt, kind: TransformKind, points: &[StudyLandmark]) -> Result<Self, CapsuleError> {
        let registration = if points.is_empty() { None } else { Some(Fit::create(receipt, kind, points)?) };
        Ok(Self { schema: SCHEMA.into(), scope: SCOPE.into(), source: receipt.into(), registration })
    }
    pub fn to_bytes(&self) -> Result<Vec<u8>, CapsuleError> {
        let bytes = serde_json::to_vec_pretty(self)?;
        if bytes.len() as u64 > MAX_STUDY_CAPSULE_BYTES {
            return Err(CapsuleError::Budget);
        }
        Ok(bytes)
    }
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CapsuleError> {
        if bytes.len() as u64 > MAX_STUDY_CAPSULE_BYTES {
            return Err(CapsuleError::Budget);
        }
        let value: Self = serde_json::from_slice(bytes)?;
        if value.schema != SCHEMA || value.scope != SCOPE || !value.source.valid() {
            return Err(CapsuleError::Invalid);
        }
        if let Some(fit) = &value.registration {
            let _ = fit.inputs()?;
        }
        Ok(value)
    }
    /// Uses the same bounded, nonblocking regular-file reader as actual
    /// capture, with the much smaller capsule-specific limit.
    pub fn open(path: &Path) -> Result<Self, CapsuleError> {
        Self::from_bytes(&read_bounded_original(path, MAX_STUDY_CAPSULE_BYTES)?)
    }
    /// Match all actual source facts and recompute the numerical study. No
    /// source paths are interpreted or fetched; the caller explicitly captures
    /// the selected local image first.
    pub fn replay(&self, receipt: CaptureReceipt) -> Result<ReplayedStudy, CapsuleError> {
        if self.schema != SCHEMA || self.scope != SCOPE {
            return Err(CapsuleError::Invalid);
        }
        if self.source != Source::from(receipt) {
            return Err(CapsuleError::ChangedSource);
        }
        let Some(recorded) = &self.registration else {
            return Ok(ReplayedStudy { kind: TransformKind::Similarity, landmarks: Vec::new() });
        };
        let inputs = recorded.inputs()?;
        let kind = recorded.method.into();
        let actual = Fit::create(receipt, kind, &inputs)?;
        if !recorded.same_result(&actual)? {
            return Err(CapsuleError::ChangedResult);
        }
        Ok(ReplayedStudy { kind, landmarks: inputs })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageEncoder as _;
    fn png(color: u8) -> Vec<u8> {
        let rgb = image::RgbImage::from_pixel(11, 7, image::Rgb([color, 42, 99]));
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(rgb.as_raw(), 11, 7, image::ColorType::Rgb8.into())
            .unwrap();
        bytes
    }
    fn inputs() -> Vec<StudyLandmark> {
        [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)]
            .into_iter()
            .map(|(x, y)| StudyLandmark {
                normalized: Point { x, y },
                target: Point { x: 22.0 * x + 3.0, y: 14.0 * y - 4.0 },
            })
            .collect()
    }
    #[test]
    fn reference_capsule_exact_source_replay_and_tampered_fit_refusal() {
        let original = png(16);
        let (source, _) = super::super::capture_bytes(&original).unwrap();
        let points = inputs();
        let built = ReferenceStudyCapsule::new(source, TransformKind::Affine, &points).unwrap();
        let bytes = built.to_bytes().unwrap();
        assert_eq!(
            bytes,
            ReferenceStudyCapsule::new(source, TransformKind::Affine, &points).unwrap().to_bytes().unwrap()
        );
        let value = ReferenceStudyCapsule::from_bytes(&bytes).unwrap();
        let replay = value.replay(source).unwrap();
        assert_eq!(replay.kind, TransformKind::Affine);
        assert_eq!(replay.landmarks, points);
        let (different, _) = super::super::capture_bytes(&png(17)).unwrap();
        assert!(matches!(value.replay(different), Err(CapsuleError::ChangedSource)));
        let mut json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let expected_hash = source.fingerprint().hex();
        assert_eq!(json["source"]["original"]["sha256"].as_str(), Some(expected_hash.as_str()));
        for (actual, want) in json["registration"]["matrix_abcd"].as_array().unwrap().iter().zip([2.0, 0.0, 0.0, 2.0]) {
            assert!((numeric(actual.as_str().unwrap()).unwrap() - want).abs() < 1e-10);
        }
        for (actual, want) in json["registration"]["translation_xy"].as_array().unwrap().iter().zip([3.0, -4.0]) {
            assert!((numeric(actual.as_str().unwrap()).unwrap() - want).abs() < 1e-10);
        }
        json["registration"]["matrix_abcd"][0] = serde_json::json!("99");
        let tampered = ReferenceStudyCapsule::from_bytes(&serde_json::to_vec(&json).unwrap()).unwrap();
        assert!(matches!(tampered.replay(source), Err(CapsuleError::ChangedResult)));
        json["source"]["path"] = serde_json::json!("/private/hidden");
        assert!(ReferenceStudyCapsule::from_bytes(&serde_json::to_vec(&json).unwrap()).is_err());
    }
    #[test]
    fn reference_capsule_receipt_only_and_invalid_partial_or_oversized_refused() {
        for edge in [f64::MIN_POSITIVE, f64::from_bits(1), 1e-100, -0.0, 1e9] {
            assert_eq!(numeric(&number(edge)).unwrap().to_bits(), edge.to_bits());
        }
        let (source, _) = super::super::capture_bytes(&png(16)).unwrap();
        let capsule = ReferenceStudyCapsule::new(source, TransformKind::Affine, &[]).unwrap();
        assert!(
            ReferenceStudyCapsule::from_bytes(&capsule.to_bytes().unwrap())
                .unwrap()
                .replay(source)
                .unwrap()
                .landmarks
                .is_empty()
        );
        assert!(ReferenceStudyCapsule::new(source, TransformKind::Affine, &inputs()[..1]).is_err());
        let too_many = vec![inputs()[0]; super::super::MAX_LANDMARKS + 1];
        assert!(matches!(
            ReferenceStudyCapsule::new(source, TransformKind::Similarity, &too_many),
            Err(CapsuleError::Budget)
        ));
        assert!(matches!(
            ReferenceStudyCapsule::from_bytes(&vec![0; MAX_STUDY_CAPSULE_BYTES as usize + 1]),
            Err(CapsuleError::Budget)
        ));
    }
}
