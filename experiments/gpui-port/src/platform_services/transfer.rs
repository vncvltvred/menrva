//! Typed GPUI transfers. File-manager paths never masquerade as pasted pixels.
use super::{Document, Error, Pending, Services, paths::Asset, png::Png};
use gpui::{App, ClipboardEntry, ClipboardItem, ExternalPaths, Image, ImageFormat, Window};
use std::future::Future;

pub enum Incoming {
    Open(Pending<Asset>),
    Paste(Pending<Png>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopySource {
    Layer,
    Canvas,
}

/// GPUI's clipboard write has no success return. No destructive cut is offered.
#[derive(Debug, PartialEq, Eq)]
pub struct Submitted {
    pub notice: Option<String>,
}

pub struct PreparedCopy {
    pub(super) image: Image,
    pub(super) notice: Option<String>,
}

fn unpack(held: Pending<()>, current: Document, item: ClipboardItem) -> Result<Incoming, Error> {
    let mut entries = item.entries.into_iter();
    match (entries.next(), entries.next()) {
        (Some(ClipboardEntry::ExternalPaths(paths)), None) => {
            Ok(Incoming::Open(held.with(Asset::single(paths.paths())?)))
        }
        (Some(ClipboardEntry::Image(image)), None) if image.format == ImageFormat::Png => {
            if !current.has_canvas() {
                return Err(Error::NoCanvas);
            }
            Ok(Incoming::Paste(held.with(Png::new(image.bytes)?)))
        }
        _ => Err(Error::Unsupported),
    }
}

impl Services {
    /// Call only from on_drop::<ExternalPaths>, never from drag hover or leave.
    pub fn dropped(
        &mut self,
        window: &Window,
        current: Document,
        paths: &ExternalPaths,
    ) -> Result<Pending<Asset>, Error> {
        let held = self.reserve(window, current)?;
        Ok(held.with(Asset::single(paths.paths())?))
    }

    /// The caller explicitly chooses whether to act on an Open proposal.
    /// A text editor's paste action must not be routed through this method.
    pub fn clipboard(
        &mut self,
        window: &Window,
        app: &App,
        current: Document,
    ) -> Result<impl Future<Output = Result<Incoming, Error>> + use<>, Error> {
        let held = self.reserve(window, current)?;
        let read = app.read_from_clipboard_async();
        Ok(async move {
            let item = read.await.map_err(|e| Error::Platform(e.to_string()))?.ok_or(Error::Unsupported)?;
            unpack(held, current, item)
        })
    }

    /// Pinned X11 publishes text, Wayland advertises text and a private MIME.
    /// Refuse before core readback or disturbing clipboard ownership there.
    pub fn copy(
        &mut self,
        window: &Window,
        current: Document,
        source: CopySource,
    ) -> Result<Pending<CopySource>, Error> {
        if !cfg!(any(target_os = "macos", target_os = "windows")) {
            return Err(Error::Unsupported);
        }
        if !current.has_canvas() {
            return Err(Error::NoCanvas);
        }
        Ok(self.reserve(window, current)?.with(source))
    }

    /// Send a PNG encoded by the serialized owner. The submission receipt
    /// cannot prove platform delivery or authorize deletion of the source.
    pub fn publish_copy(
        &self,
        window: &mut Window,
        app: &App,
        current: Document,
        encoded: Pending<PreparedCopy>,
    ) -> Result<Submitted, Error> {
        if !cfg!(any(target_os = "macos", target_os = "windows")) {
            return Err(Error::Unsupported);
        }
        self.deliver(window, current, encoded, |PreparedCopy { image, notice }, _| {
            app.write_to_clipboard(ClipboardItem { entries: vec![ClipboardEntry::Image(image)] });
            Submitted { notice }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform_services::admission::Gate;

    #[test]
    fn path_text_is_not_a_file_and_mixed_entries_do_not_pick_a_winner() -> Result<(), Error> {
        let state = Document::Gallery(9);
        let mut gate = Gate::default();
        let mut text = ClipboardItem::new_string("file:///tmp/drawing.png".into());
        assert!(matches!(unpack(gate.begin(state).ok_or(Error::Busy)?, state, text.clone()), Err(Error::Unsupported)));
        text.entries.push(ClipboardEntry::ExternalPaths(ExternalPaths::default()));
        assert!(matches!(unpack(gate.begin(state).ok_or(Error::Busy)?, state, text), Err(Error::Unsupported)));
        let files = ExternalPaths([std::env::temp_dir().join("art.procraft")].into_iter().collect());
        let item = ClipboardItem { entries: vec![ClipboardEntry::ExternalPaths(files)] };
        let result = unpack(gate.begin(state).ok_or(Error::Busy)?, state, item)?;
        assert!(matches!(result, Incoming::Open(_)));
        Ok(())
    }

    #[test]
    fn reject_other_formats_and_do_not_insert_without_a_canvas() -> Result<(), Error> {
        let mut gate = Gate::default();
        let doc = Document::Gallery(10);
        for (format, expected) in [(ImageFormat::Svg, Error::Unsupported), (ImageFormat::Png, Error::NoCanvas)] {
            let item = ClipboardItem { entries: vec![ClipboardEntry::Image(Image { format, bytes: vec![], id: 0 })] };
            let result = unpack(gate.begin(doc).ok_or(Error::Busy)?, doc, item);
            assert_eq!(result.err(), Some(expected));
        }
        assert!(!gate.busy());
        Ok(())
    }
}
