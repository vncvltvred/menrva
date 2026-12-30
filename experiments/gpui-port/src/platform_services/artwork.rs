//! Actual shared-core operations. Run only under the existing serialized
//! canvas owner with input, editor and plugin barriers satisfied.
use super::{
    Document, Error, Pending, Services,
    paths::{Asset, Destination, Format},
    png::{self, Png},
    storage::{StagedPackage, regular},
    transfer::{CopySource, PreparedCopy},
};
use crate::dispatch::SessionToken;
use menrva_core::{self as core, CanvasSession, PackageTimeLapse, ThumbnailImage, ZipKind};
use std::{path::Path, sync::Arc};

/// Detached candidate only. Retain the exact source for native package
/// time-lapse import. Never replace a live artwork just because decoding worked.
pub struct Opened {
    pub session: Arc<CanvasSession>,
    pub source: Asset,
}

pub struct Candidate(Opened);

impl Services {
    /// Retain the original admission lease across decode and confirmation.
    /// A cancelled picker, failed decoder or dropped prompt never replaces the canvas.
    pub fn confirm_replacement(
        &self,
        window: &mut gpui::Window,
        app: &mut gpui::App,
        current: Document,
        candidate: Pending<Candidate>,
    ) -> Result<impl std::future::Future<Output = Result<Pending<Opened>, Error>> + use<>, Error> {
        self.check_window(window)?;
        if !self.gate.owns(&candidate) {
            return Err(Error::Stale);
        }
        candidate.check(&current)?;
        if window.has_active_prompt() || self.closing {
            return Err(Error::Busy);
        }
        let confirmation = super::lifecycle::ask_discard(window, app, current);
        Ok(async move {
            confirmation.await?;
            candidate.process(&current, |Candidate(opened)| Ok(opened))
        })
    }
}

pub fn open(request: Pending<Asset>, current: Document) -> Result<Pending<Candidate>, Error> {
    request.process(&current, |source| {
        let path = source.path();
        let name = path.file_stem().and_then(|s| s.to_str()).ok_or(Error::Unsupported)?;
        let file = path.to_str().ok_or(Error::Unsupported)?;
        // A conservative local-file admission cap before the package reader
        // reads the whole source. Core parsers retain their own format limits.
        regular(path, 512 * 1024 * 1024)?;
        let session = match source.format() {
            Format::Package => {
                if !matches!(core::zip_file_kind(file.to_owned()), ZipKind::Other) {
                    return Err(Error::Unsupported);
                }
                CanvasSession::open_package(file.to_owned()).map_err(|e| Error::Core(e.to_string()))?
            }
            Format::OpenRaster => core::openraster::open(path, name).map_err(Error::Core)?,
            Format::Png => core::tagged_png::open(path, name).map_err(Error::Core)?,
        };
        if session.model_info().is_some() {
            return Err(Error::Unsupported);
        }
        Ok(Candidate(Opened { session, source }))
    })
}

/// Construct from the current session, token and last durable revision on
/// the serialized worker, never from independent UI snapshots.
pub struct Canvas<'a> {
    pub session: &'a CanvasSession,
    pub token: SessionToken,
    pub saved: Option<u64>,
}

impl Canvas<'_> {
    pub fn document(&self) -> Document {
        Document::Canvas { session: self.token, edits: self.session.edits(), saved: self.saved }
    }

    pub fn suggested_name(&self) -> String {
        format!("{}.procraft", core::export_file_name(self.session.name(), true))
    }

    fn ready(&self) -> Result<(), Error> {
        if !self.session.touch_input_quiescent() || !self.session.canvas_made() {
            return Err(Error::Busy);
        }
        if self.session.model_info().is_some() {
            return Err(Error::Unsupported);
        }
        Ok(())
    }

    /// Stage only. The caller supplies the actual seed and retained time-lapse
    /// context. Never silently convert native oil material to a compatible copy.
    pub fn stage(
        &self,
        request: Pending<Destination>,
        private_root: &Path,
        seed: u64,
        time_lapse: Option<PackageTimeLapse>,
    ) -> Result<Pending<StagedPackage>, Error> {
        let stage = request.process(&self.document(), |target| StagedPackage::prepare(target, private_root))?;
        self.ready()?;
        if self.session.has_private_oil_material_for_export() {
            return Err(Error::Unsupported);
        }
        stage.process(&self.document(), |stage| {
            let path = stage.file().to_str().ok_or(Error::Unsupported)?.to_owned();
            self.session.export_package(path, seed, time_lapse).map_err(|e| Error::Core(e.to_string()))?;
            regular(stage.file(), u64::MAX)?;
            Ok(stage)
        })
    }

    pub fn copy_png(&self, request: Pending<CopySource>) -> Result<Pending<PreparedCopy>, Error> {
        self.ready()?;
        request.process(&self.document(), |source| {
            let info = self.session.info();
            png::check_size(info.width, info.height)?;
            let notice = self.session.raster_clipboard_notice(None, source == CopySource::Canvas, false);
            let image = match source {
                CopySource::Canvas => self.session.copy_canvas(),
                CopySource::Layer => self.session.copy_layer(),
            }
            .ok_or(Error::NoImage)?;
            png::check_size(image.width, image.height)?;
            let bytes =
                core::picture_png(&core::copy_straight(&image), &self.session.copy_profile()).ok_or(Error::NoImage)?;
            let png = Png::new(bytes)?;
            let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, png.into_bytes());
            Ok(PreparedCopy { image, notice })
        })
    }

    /// Only an external, straight-alpha PNG. Same-app premultiplied copies
    /// require separate clipboard ownership evidence. Never retry a mutation
    /// after an uncertain result. Always refresh the actual session afterwards.
    pub fn paste_external(&self, request: Pending<Png>) -> Result<Placement, Error> {
        let image = request.process(&self.document(), decode)?;
        self.ready()?;
        image.commit(&self.document(), |image| {
            if self.session.pastes_into_mask() && self.session.paste_picture_into_mask(image.clone()) {
                return Ok(Placement::Mask);
            }
            self.session.insert_image(image, false).map(Placement::Layer).ok_or(Error::InsertionFailed)
        })
    }
}

fn decode(png: Png) -> Result<ThumbnailImage, Error> {
    let decoded = core::read_upright(png.static_bytes()?).map_err(|e| Error::Core(e.to_string()))?.into_rgba8();
    let (width, height) = (decoded.width(), decoded.height());
    png::check_size(width, height)?;
    Ok(ThumbnailImage { width, height, rgba: decoded.into_raw() })
}

#[derive(Debug, PartialEq, Eq)]
pub enum Placement {
    Mask,
    /// The host must enter its real transform path for this layer.
    Layer(u64),
}

#[cfg(test)]
mod tests {
    use super::super::admission::Gate;
    use super::*;

    #[test]
    fn core_png_round_trip_preserves_straight_translucent_pixels() -> Result<(), Error> {
        let image = ThumbnailImage { width: 2, height: 1, rgba: vec![64, 32, 16, 128, 0, 0, 0, 0] };
        let straight = core::copy_straight(&image);
        let png = Png::new(core::picture_png(&straight, &[]).ok_or(Error::NoImage)?)?;
        let pixels = decode(png)?;
        assert_eq!((pixels.width, pixels.height), (2, 1));
        assert_eq!(pixels.rgba, straight.rgba);
        Ok(())
    }

    #[test]
    fn core_png_open_refuses_a_non_image_with_the_right_suffix() -> Result<(), Error> {
        let root = std::env::temp_dir().join(format!("menrva-import-test-{}", std::process::id()));
        std::fs::create_dir(&root).map_err(|e| Error::Storage(e.to_string()))?;
        let file = root.join("invalid.png");
        std::fs::write(&file, b"not an image").map_err(|e| Error::Storage(e.to_string()))?;
        let mut gate = Gate::default();
        let state = Document::Gallery(23);
        let held = gate.begin(state).ok_or(Error::Busy)?.with(Asset::single(std::slice::from_ref(&file))?);
        let result = open(held, state);
        std::fs::remove_file(file)
            .and_then(|()| std::fs::remove_dir(root))
            .map_err(|e| Error::Storage(e.to_string()))?;
        assert!(matches!(result, Err(Error::Core(_))));
        Ok(())
    }
}
