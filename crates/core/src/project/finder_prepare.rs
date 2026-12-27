//! Detached ordinary-raster preparation from the Linux Finder read lease.
//! This does not create, open, adopt or save a CanvasSession.
use super::{ArtworkFile, ArtworkInfo, FORMAT, VERSION, native_backup};
use crate::gallery::finder::{FinderError, FinderIndex, FinderRasterSource, FinderSelection, FinderSourceError};
use menrva_engine::document::{Document, LayerId, LayerKind};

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
        let file: ArtworkFile =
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
        let Self { mut source, document, name, info, turns } = self;
        let mut layers = Vec::new();
        while let Some((id, bytes)) = source.read_next(&cancelled)? {
            // Exact native RGBA8 and trimmed transparent extent handling.
            // The original native backup codec independently checks zlib
            // boundaries, complete decode and native dimensions.
            let rgba = native_backup::strict_layer_png(&bytes, document.width(), document.height())
                .map_err(|_| FinderPrepareError::InvalidPixels)?;
            if rgba.chunks_exact(4).any(|p| p[0] > p[3] || p[1] > p[3] || p[2] > p[3]) {
                return Err(FinderPrepareError::InvalidPixels);
            }
            layers.push(PreparedFinderLayer { id: LayerId(id), rgba });
        }
        // Construct the detached value before the final receipt check; no
        // material decoding or processing occurs after that boundary.
        let ready = PreparedFinderRaster { document, name, info, turns, layers };
        source.confirm(&cancelled)?;
        Ok(ready)
    }
}
