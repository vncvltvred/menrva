//! Detached ordinary-raster preparation from the Linux Finder read lease.
//! This does not create, open, adopt or save a CanvasSession.
use super::{ArtworkFile, ArtworkInfo, FORMAT, VERSION, native_backup};
use crate::gallery::finder::{FinderError, FinderIndex, FinderRasterSource, FinderSelection, FinderSourceError};
use menrva_engine::document::{BlendMode, Document, LayerId, LayerKind};
use menrva_engine::profile::Profile;

const MAX_TYPED_MANIFEST: usize = 1024 * 1024;
const MAX_DETACHED_RGBA: usize = 128 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinderPrepareError {
    Selection(FinderError),
    Stale,
    Refused,
    Unsupported,
    InvalidManifest,
    InvalidPixels,
    Limit,
    Cancelled,
}

impl From<FinderSourceError> for FinderPrepareError {
    fn from(error: FinderSourceError) -> Self {
        match error {
            FinderSourceError::Stale => Self::Stale,
            FinderSourceError::Refused => Self::Refused,
            FinderSourceError::Unsupported => Self::Unsupported,
            FinderSourceError::Limit => Self::Limit,
            FinderSourceError::Cancelled => Self::Cancelled,
        }
    }
}

/// A finite detached result, not a native project or an editable session.
/// No filesystem path or save owner can be recovered from it.
pub struct PreparedFinderRaster {
    document: Document,
    name: String,
    info: ArtworkInfo,
    turns: u8,
    layers: Vec<PreparedFinderLayer>,
}

impl PreparedFinderRaster {
    pub fn document(&self) -> &Document {
        &self.document
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn info(&self) -> &ArtworkInfo {
        &self.info
    }
    pub fn turns(&self) -> u8 {
        self.turns
    }
    /// Native premultiplied RGBA8, in document bottom-to-top order.
    pub fn layers(&self) -> &[PreparedFinderLayer] {
        &self.layers
    }
}

/// Full-resolution, straight sRGB RGBA8 snapshot of the supported public
/// raster subset, turned as it was saved. No private pixels or openable path.
#[derive(Debug, PartialEq, Eq)]
pub struct FinderPublicPreview {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

// This deliberately does not approximate the native renderer's group, mask,
// clipping, opacity, profile, solo or non-normal blending semantics.
fn public_preview_supported(doc: &Document) -> bool {
    doc.profile == Profile::Srgb
        && doc.icc.is_none()
        && doc.solo.is_none()
        && doc.layers().iter().all(|layer| {
            layer.kind == LayerKind::Paint
                && layer.parent.is_none()
                && !layer.clipped
                && (layer.private
                    || !layer.visible
                    || layer.opacity == 0.0
                    || (layer.opacity == 1.0 && layer.blend == BlendMode::Normal))
        })
}

impl PreparedFinderRaster {
    fn public_preview(self, cancelled: &impl Fn() -> bool) -> Result<FinderPublicPreview, FinderPrepareError> {
        let doc = &self.document;
        if !public_preview_supported(doc) {
            return Err(FinderPrepareError::Unsupported);
        }
        let (width, height) = (doc.width(), doc.height());
        let whole = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or(FinderPrepareError::Limit)?;
        if width == 0 || height == 0 || width > 1024 || height > 1024 || self.layers.len() != doc.layers().len() {
            return Err(FinderPrepareError::Unsupported);
        }
        let mut public = vec![0u8; whole];
        // Native Normal uses premultiplied source + backdrop * (1 - source alpha).
        // Work top-down: a fully opaque upper pixel hides the lower stack; a
        // transparent one has no contribution. With exactly one remaining
        // fractional contributor, its encoded value can be copied exactly.
        // Do NOT approximate overlapping fractional contributions or rely on
        // hardware-dependent rounding/above-cache partitioning.
        for (layer, pixels) in doc.layers().iter().rev().zip(self.layers.iter().rev()) {
            if layer.id != pixels.id || pixels.rgba.len() != whole {
                return Err(FinderPrepareError::InvalidPixels);
            }
            if layer.private || !layer.visible || layer.opacity == 0.0 {
                continue;
            }
            for (to, from) in public.chunks_mut(64 * 1024).zip(pixels.rgba.chunks(64 * 1024)) {
                if cancelled() {
                    return Err(FinderPrepareError::Cancelled);
                }
                for (to, from) in to.as_chunks_mut::<4>().0.iter_mut().zip(from.as_chunks::<4>().0) {
                    if to[3] == 255 || from[3] == 0 {
                        continue;
                    }
                    if to[3] != 0 {
                        return Err(FinderPrepareError::Unsupported);
                    }
                    to.copy_from_slice(from);
                }
            }
        }
        if doc.background_visible {
            // A binary encoded background (including ordinary white or
            // black) is exact: channel 0 contributes zero and channel 255
            // contributes precisely 255-alpha. Arbitrary colours beneath
            // any translucent/unpainted pixel need the actual compositor.
            let binary = doc.background.iter().all(|c| *c == 0.0 || *c == 1.0);
            for part in public.chunks_mut(64 * 1024) {
                if cancelled() {
                    return Err(FinderPrepareError::Cancelled);
                }
                for pixel in part.as_chunks_mut::<4>().0 {
                    let alpha = pixel[3];
                    if alpha == 255 {
                        continue;
                    }
                    if !binary {
                        return Err(FinderPrepareError::Unsupported);
                    }
                    for (channel, background) in pixel.iter_mut().take(3).zip(doc.background) {
                        if background == 1.0 {
                            // Premultiplied input guarantees this is <= 255.
                            *channel = channel.checked_add(255 - alpha).ok_or(FinderPrepareError::InvalidPixels)?;
                        }
                    }
                    pixel[3] = 255;
                }
            }
        }
        if cancelled() {
            return Err(FinderPrepareError::Cancelled);
        }
        let (width, height, rgba) = super::turned(width, height, super::straight_alpha(&public), self.turns);
        Ok(FinderPublicPreview { width, height, rgba })
    }
}

pub struct PreparedFinderLayer {
    id: LayerId,
    rgba: Vec<u8>,
}

impl PreparedFinderLayer {
    pub fn id(&self) -> LayerId {
        self.id
    }
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
}

/// Read-only preparation token. All input descriptors have already been pinned.
/// The token borrows the exact Finder index, keeping generation revocation live.
/// It is not a route to ordinary path-based project opening.
pub struct FinderRasterPreparation<'a> {
    source: FinderRasterSource<'a>,
    document: Document,
    name: String,
    info: ArtworkInfo,
    turns: u8,
}

/// The native first-save writer always emits a recovery-only Reference
/// inventory, including the exact all-empty inventory when no pictures
/// were present. ArtworkFile deliberately ignores that receipt when
/// opening a committed document. Finder is stricter: read it only from
/// the pinned manifest, and admit only the writer's typed empty inventory.
/// Deserialize the actual field (not merely the JSON Value) so duplicate
/// receipt fields cannot be hidden by Value's map representation.
fn empty_first_save_references(
    raw: &serde_json::Value,
    manifest: &[u8],
) -> Result<Option<super::FirstSaveReferences>, FinderPrepareError> {
    if raw.get("first_save_references").is_none() {
        return Ok(None);
    }
    #[derive(serde::Deserialize)]
    struct Receipt {
        first_save_references: super::FirstSaveReferences,
    }
    let receipt: Receipt = serde_json::from_slice(manifest).map_err(|_| FinderPrepareError::InvalidManifest)?;
    if receipt.first_save_references.iter().any(Option::is_some) {
        return Err(FinderPrepareError::InvalidManifest);
    }
    Ok(Some(receipt.first_save_references))
}

impl FinderIndex {
    /// Admit only the strict, currently supported saved raster subset, then
    /// pin every named pixel dependency. Do this off the UI thread.
    ///
    /// Known omissions (thumbnail, about, previous and time-lapse folders) are
    /// not project inputs to this detached raster result. Unhandled current
    /// dependencies, missing pixel PNGs and unsupported source entries refuse.
    pub fn begin_raster_preparation(
        &self,
        selected: &FinderSelection,
    ) -> Result<FinderRasterPreparation<'_>, FinderPrepareError> {
        let lease = self.acquire_read_lease(selected).map_err(FinderPrepareError::Selection)?;
        if lease.manifest().len() > MAX_TYPED_MANIFEST {
            return Err(FinderPrepareError::Limit);
        }

        // The manifest bytes are the verified Finder receipt. Do NOT re-open
        // artwork.json by path. Canonical equality rejects lenient decoder
        // repairs, unknown metadata and silently dropped dependency settings.
        let raw: serde_json::Value =
            serde_json::from_slice(lease.manifest()).map_err(|_| FinderPrepareError::InvalidManifest)?;
        let mut file: ArtworkFile =
            serde_json::from_slice(lease.manifest()).map_err(|_| FinderPrepareError::InvalidManifest)?;
        if file.format != FORMAT
            || file.version != VERSION
            || !native_backup::ordinary_document(&file.document)
            || file.model.is_some()
            || file.plugin.is_some()
            || file.plugin_layer.is_some()
            || !file.plugin_values.is_empty()
            || !file.outside.is_empty()
            || !file.rough.is_empty()
            || file.reference.is_some()
            || !file.references.is_empty()
            || file.undo_history.is_some()
            || file.history.is_some()
            || file.view.is_some()
            || file.document.animation.is_some()
            || file.document.icc.is_some()
            || file.document.layers().iter().any(|layer| layer.filter.is_some())
        {
            return Err(FinderPrepareError::Unsupported);
        }
        // Reconstitute only the admitted empty recovery receipt in the
        // canonical writer representation. Nothing is removed from raw:
        // all other metadata still has to round-trip exactly. The pinned
        // raster source's inventory independently refuses Reference files
        // and every unsupported current resource.
        file.first_save_references = empty_first_save_references(&raw, lease.manifest())?;
        // Use the same JSON writer representation as the native save; direct
        // to_value on f32 can widen to f64 and falsely differ.
        let encoded = serde_json::to_vec(&file).map_err(|_| FinderPrepareError::InvalidManifest)?;
        let canonical: serde_json::Value =
            serde_json::from_slice(&encoded).map_err(|_| FinderPrepareError::InvalidManifest)?;
        if raw != canonical {
            return Err(FinderPrepareError::InvalidManifest);
        }

        let turns = file.kept_turns();
        let document = file.document;
        let layer_ids: Vec<_> =
            document.layers().iter().map(|layer| (layer.id.0, layer.kind != LayerKind::Group)).collect();
        let pixels = layer_ids.iter().filter(|(_, pixel)| *pixel).count();
        let whole = (document.width() as usize)
            .checked_mul(document.height() as usize)
            .and_then(|n| n.checked_mul(4))
            .and_then(|n| n.checked_mul(pixels))
            .ok_or(FinderPrepareError::Limit)?;
        if pixels == 0 || whole > MAX_DETACHED_RGBA {
            return Err(FinderPrepareError::Limit);
        }

        let source = lease.raster_source(&layer_ids)?;
        Ok(FinderRasterPreparation { source, document, name: file.name, info: file.info, turns })
    }
}

impl FinderRasterPreparation<'_> {
    /// Read the already pinned inputs, use the strict native backup PNG
    /// decoder (not recovery decode), and verify every byte receipt again.
    /// No output is published on a stale generation, cancellation or failure.
    /// A filesystem syscall/one bounded decode cannot be forcibly preempted.
    pub fn finish(self, cancelled: impl Fn() -> bool) -> Result<PreparedFinderRaster, FinderPrepareError> {
        self.finish_with(cancelled, |ready, _| Ok(ready))
    }

    /// A read-only, exact supported public-raster preview. Unsupported
    /// composition is a refusal, not an approximate image or a fallback path.
    /// All pinned source receipts are checked AFTER deriving the output.
    pub fn finish_public_preview(
        self,
        cancelled: impl Fn() -> bool,
    ) -> Result<FinderPublicPreview, FinderPrepareError> {
        if !public_preview_supported(&self.document) {
            return Err(FinderPrepareError::Unsupported);
        }
        self.finish_with(cancelled, |ready, cancelled| ready.public_preview(cancelled))
    }

    fn finish_with<T, F: Fn() -> bool>(
        self,
        cancelled: F,
        make: impl FnOnce(PreparedFinderRaster, &F) -> Result<T, FinderPrepareError>,
    ) -> Result<T, FinderPrepareError> {
        let Self { mut source, document, name, info, turns } = self;
        let mut layers = Vec::new();
        while let Some((id, bytes)) = source.read_next(&cancelled)? {
            // Exact native RGBA8 and trimmed transparent extent handling.
            // The original native backup codec independently checks zlib
            // boundaries, complete decode and native dimensions.
            let rgba = native_backup::strict_layer_png(&bytes, document.width(), document.height())
                .map_err(|_| FinderPrepareError::InvalidPixels)?;
            if rgba.as_chunks::<4>().0.iter().any(|[r, g, b, a]| r > a || g > a || b > a) {
                return Err(FinderPrepareError::InvalidPixels);
            }
            layers.push(PreparedFinderLayer { id: LayerId(id), rgba });
        }
        // Construct the detached value before the final receipt check; no
        // material decoding or processing occurs after that boundary.
        let ready = PreparedFinderRaster { document, name, info, turns, layers };
        let output = make(ready, &cancelled)?;
        source.confirm(&cancelled)?;
        Ok(output)
    }
}

#[cfg(test)]
mod public_preview_tests {
    use super::*;

    fn prepared(background: bool) -> PreparedFinderRaster {
        let mut document = Document::new(3, 2);
        document.background_visible = background;
        let bottom = document.current();
        let top = document.add_layer();
        let private = document.add_layer();
        assert!(document.set_private(private, true));
        let bottom = PreparedFinderLayer {
            id: bottom,
            rgba: vec![9, 10, 11, 255, 30, 60, 90, 128, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        };
        let top = PreparedFinderLayer {
            id: top,
            rgba: vec![33, 44, 55, 255, 0, 0, 0, 0, 10, 20, 30, 64, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        };
        let private = PreparedFinderLayer { id: private, rgba: [255, 0, 255, 255].repeat(6) };
        PreparedFinderRaster {
            document,
            name: String::new(),
            info: ArtworkInfo::default(),
            turns: 1,
            layers: vec![bottom, top, private],
        }
    }

    #[test]
    fn finder_public_preview_native_compositor_exact_and_private_layer_excluded() {
        let gpu = menrva_gpu::Gpu::headless().expect("native GPU compositor");
        for background in [false, true] {
            let ready = prepared(background);
            let mut doc = ready.document.clone();
            let mut canvas = menrva_gpu::Canvas::new(&gpu, &doc).unwrap();
            for layer in &ready.layers {
                canvas.upload_layer(&gpu, layer.id, &layer.rgba).unwrap();
                assert_eq!(canvas.read_layer(&gpu, layer.id).unwrap(), layer.rgba);
            }
            let private = doc.private_layers();
            assert_eq!(private.len(), 1);
            let native = canvas.composite_thumbnail_without(&gpu, &mut doc, 3, &private).unwrap();
            let (width, height, rgba) = super::super::turned(
                native.width,
                native.height,
                super::super::straight_alpha(&native.rgba),
                ready.turns,
            );
            let actual = ready.public_preview(&|| false).unwrap();
            assert_eq!((actual.width, actual.height), (2, 3));
            assert_eq!(actual, FinderPublicPreview { width, height, rgba });
            assert!(!actual.rgba.as_chunks::<4>().0.contains(&[255, 0, 255, 255]));
        }
        println!("FINDER_PUBLIC_PREVIEW_NATIVE_EXACT_EXECUTED");
    }

    #[test]
    fn finder_public_preview_refuses_uncertain_blending_background_and_structure() {
        let mut ready = prepared(false);
        ready.layers[1].rgba[4..8].copy_from_slice(&[20, 30, 40, 128]);
        assert_eq!(ready.public_preview(&|| false).err(), Some(FinderPrepareError::Unsupported));
        let mut ready = prepared(true);
        ready.document.background = [0.3, 0.5, 1.0];
        assert_eq!(ready.public_preview(&|| false).err(), Some(FinderPrepareError::Unsupported));
        let mut covered = prepared(true);
        covered.document.background = [0.3, 0.5, 1.0];
        covered.layers[1].rgba = [26, 42, 80, 255].repeat(6);
        assert!(covered.public_preview(&|| false).is_ok(), "opaque public cover needs no background blend");
        let mut ready = prepared(false);
        ready.document.profile = Profile::DisplayP3;
        assert_eq!(ready.public_preview(&|| false).err(), Some(FinderPrepareError::Unsupported));
        let mut ready = prepared(false);
        ready.document.solo = Some(ready.layers[0].id);
        assert_eq!(ready.public_preview(&|| false).err(), Some(FinderPrepareError::Unsupported));
        let mut ready = prepared(false);
        ready.document.set_blend(ready.layers[1].id, BlendMode::Multiply);
        assert_eq!(ready.public_preview(&|| false).err(), Some(FinderPrepareError::Unsupported));
        let mut ready = prepared(false);
        ready.document.set_opacity(ready.layers[1].id, 0.5);
        assert_eq!(ready.public_preview(&|| false).err(), Some(FinderPrepareError::Unsupported));
        let mut ready = prepared(false);
        ready.document.add_mask(ready.layers[0].id).unwrap();
        assert_eq!(ready.public_preview(&|| false).err(), Some(FinderPrepareError::Unsupported));
        assert_eq!(prepared(false).public_preview(&|| true).err(), Some(FinderPrepareError::Cancelled));
    }

    #[test]
    fn finder_public_preview_first_save_only_admits_exact_empty_reference_inventory() {
        let root = std::env::temp_dir().join(format!("menrva-preview-first-save-{}", crate::gallery::fresh_name()));
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let root = Scratch(root);
        std::fs::create_dir(&root.0).unwrap();
        let artwork = root.0.join("art");
        let session = crate::CanvasSession::from_image(
            crate::ThumbnailImage { width: 1, height: 1, rgba: vec![7, 15, 28, 255] },
            "First save receipt".into(), // i18n: literal — native fixture
        );
        session.save(artwork.to_str().unwrap().into()).unwrap();
        drop(session);
        let path = artwork.join("artwork.json");
        let original = std::fs::read(&path).unwrap();
        let manifest: serde_json::Value = serde_json::from_slice(&original).unwrap();
        let empty = serde_json::json!(vec![serde_json::Value::Null; crate::reference_window::MOST_REFERENCE_WINDOWS]);
        assert_eq!(manifest.get("first_save_references"), Some(&empty));
        let preview = || {
            let index = FinderIndex::capture(root.0.clone(), || false).unwrap();
            let selection = index.select(0).unwrap();
            index.begin_raster_preparation(&selection)?.finish_public_preview(|| false)
        };
        let expected = FinderPublicPreview { width: 1, height: 1, rgba: vec![7, 15, 28, 255] };
        assert_eq!(preview().unwrap(), expected);

        // Old committed saves without a receipt remain admissible.
        let mut legacy = manifest.clone();
        legacy.as_object_mut().unwrap().remove("first_save_references");
        std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        assert_eq!(preview().unwrap(), expected);

        // A present receipt must have the exact number of empty slots,
        // not arbitrary JSON, missing slots or a real Reference claim.
        let mut occupied = empty.clone();
        occupied.as_array_mut().unwrap()[0] = serde_json::json!({"ordinal": 1, "size": 1, "sha256": vec![0u8; 32]});
        for bad in [
            serde_json::Value::Null,
            serde_json::json!([]),
            serde_json::json!(vec![serde_json::Value::Null; crate::reference_window::MOST_REFERENCE_WINDOWS + 1]),
            occupied,
        ] {
            let mut changed = manifest.clone();
            changed["first_save_references"] = bad;
            std::fs::write(&path, serde_json::to_vec(&changed).unwrap()).unwrap();
            assert_eq!(preview().err(), Some(FinderPrepareError::InvalidManifest));
        }
        // Duplicate fields are rejected even when both spellings are empty.
        let mut duplicate = serde_json::to_string(&manifest).unwrap();
        assert_eq!(duplicate.pop(), Some('}'));
        duplicate.push_str(&format!(r#","first_save_references":{empty}}}"#));
        std::fs::write(&path, duplicate).unwrap();
        assert_eq!(preview().err(), Some(FinderPrepareError::InvalidManifest));

        // The exception is precisely the recovery receipt, not permission
        // to drop future fields or ignore a foreign Reference dependency.
        let mut unknown = manifest.clone();
        unknown["future_resource"] = serde_json::json!(true);
        std::fs::write(&path, serde_json::to_vec(&unknown).unwrap()).unwrap();
        assert_eq!(preview().err(), Some(FinderPrepareError::InvalidManifest));
        std::fs::write(&path, &original).unwrap();
        let reference = artwork.join(crate::reference_window::REFERENCE_PICTURE);
        std::fs::write(&reference, b"independent reference evidence").unwrap(); // i18n: literal — native fixture
        assert_eq!(preview().err(), Some(FinderPrepareError::Unsupported));
        assert_eq!(std::fs::read(&reference).unwrap(), b"independent reference evidence");
        assert_eq!(std::fs::read(&path).unwrap(), original);
    }

    #[test]
    fn finder_public_preview_source_confirm_is_after_pixels_derived() {
        let root = std::env::temp_dir().join(format!("menrva-preview-receipt-{}", crate::gallery::fresh_name()));
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let root = Scratch(root);
        std::fs::create_dir(&root.0).unwrap();
        let artwork = root.0.join("art");
        let session = crate::CanvasSession::from_image(
            crate::ThumbnailImage { width: 1, height: 1, rgba: vec![7, 15, 28, 255] },
            "Preview receipt".into(),
        );
        session.save(artwork.to_str().unwrap().into()).unwrap();
        drop(session);
        let index = FinderIndex::capture(root.0.clone(), || false).unwrap();
        let selection = index.select(0).unwrap();
        let preparation = index.begin_raster_preparation(&selection).unwrap();
        let layer_path = artwork.join("layers").join(format!("{}.png", preparation.document.current().0));
        let before = std::fs::read(&layer_path).unwrap();
        let old = std::fs::metadata(&layer_path).unwrap().modified().unwrap();
        let result = preparation.finish_with(
            || false,
            |ready, cancelled| {
                let image = ready.public_preview(cancelled)?;
                assert_eq!(image.rgba, [7, 15, 28, 255]);
                let mut changed = before.clone();
                *changed.last_mut().unwrap() ^= 1;
                std::fs::write(&layer_path, changed).unwrap();
                std::fs::OpenOptions::new()
                    .write(true)
                    .open(&layer_path)
                    .unwrap()
                    .set_times(std::fs::FileTimes::new().set_modified(old))
                    .unwrap();
                Ok(image)
            },
        );
        assert_eq!(result.err(), Some(FinderPrepareError::Stale));
        println!("FINDER_PUBLIC_PREVIEW_POST_DERIVATION_RECEIPT_EXECUTED");
    }
}
