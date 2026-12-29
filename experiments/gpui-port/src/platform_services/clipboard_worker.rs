//! Clipboard admission for the serialized document owner. See CLIPBOARD-WORKER.md.
//! No public API accepts a raw canvas in lieu of the document owner. There is
//! no fallback through Frame, the shell, file-list paste or a direct write.
use super::{
    Document, Error, Pending, Services,
    artwork::Placement,
    paths::Asset,
    png::{self, Png},
    transfer::{CopySource, Incoming, PreparedCopy, Submitted},
};
use crate::{
    document_session::{HostWork, Phase, Snapshot, Stamp},
    document_worker::Ticket,
};
use gpui::{App, Window};
use menrva_core::CanvasSession;
use std::{
    future::Future,
    marker::PhantomData,
    rc::Rc,
    sync::{Arc, Weak},
};

mod custody {
    use crate::platform_services::Error;
    use std::sync::{Arc, Weak};

    /// A review expires when the worker replaces it. An old submission does
    /// not retire a newer decision, even for the very same session and edits.
    pub(super) struct Key(Weak<()>);

    impl Key {
        pub fn check(&self) -> Result<(), Error> {
            self.0.upgrade().map(|_| ()).ok_or(Error::Stale)
        }
    }

    pub(super) struct Slot<T>(Option<(Arc<()>, Option<T>)>);

    impl<T> Default for Slot<T> {
        fn default() -> Self {
            Self(None)
        }
    }

    impl<T> Slot<T> {
        pub fn issue(&mut self, value: T) -> Key {
            let owner = Arc::new(());
            let key = Key(Arc::downgrade(&owner));
            self.0 = Some((owner, Some(value)));
            key
        }

        pub fn take(&mut self, key: &Key) -> Result<T, Error> {
            let (owner, value) = self.0.as_mut().ok_or(Error::Stale)?;
            if !key.0.ptr_eq(&Arc::downgrade(owner)) {
                return Err(Error::Stale);
            }
            value.take().ok_or(Error::Stale)
        }

        pub fn invalidate(&mut self) {
            self.0 = None;
        }
    }
}

mod pixels {
    use crate::platform_services::{
        Error,
        png::{self, Png},
    };
    use menrva_core::ThumbnailImage;

    pub(super) fn validate(image: &ThumbnailImage) -> Result<(), Error> {
        png::check_size(image.width, image.height)?;
        let expected = (image.width as usize).checked_mul(image.height as usize).and_then(|n| n.checked_mul(4));
        if Some(image.rgba.len()) != expected {
            return Err(Error::Unsupported);
        }
        Ok(())
    }

    /// Png::new validates compressed size, IHDR, bit depth, color and pixel
    /// budget before the decoder is invoked. Preserve EXIF orientation.
    pub(super) fn decode(png: Png) -> Result<ThumbnailImage, Error> {
        let bytes = png.static_bytes()?;
        // Image decoders can stop at the last scanline. Require the
        // canonical zero-length IEND and its fixed CRC as well.
        if !bytes.ends_with(b"\0\0\0\0IEND\xae\x42\x60\x82") {
            return Err(Error::Unsupported);
        }
        let decoded = menrva_core::read_upright(bytes).map_err(|e| Error::Core(e.to_string()))?;
        let (width, height) = (decoded.width(), decoded.height());
        png::check_size(width, height)?;
        let image = ThumbnailImage { width, height, rgba: decoded.into_rgba8().into_raw() };
        validate(&image)?;
        Ok(image)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    Copy(CopySource),
    PasteExternal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Basis {
    stamp: Stamp,
    revision: u64,
    layer: u64,
    dirty: bool,
    size: (u32, u32),
}

impl Basis {
    fn read(snapshot: &Snapshot) -> Result<Self, Error> {
        let busy = &snapshot.busy;
        if snapshot.phase != Phase::Active
            || !snapshot.canvas_made
            || busy.queued != (0, 0)
            || busy.returned_actions != 0
            || busy.input_unsettled
            || busy.editor_open
            || !busy.export_stage.is_empty()
            || busy.canvas_error.is_some()
        {
            return Err(Error::Busy);
        }
        if snapshot.private_material {
            return Err(Error::Unsupported);
        }
        let layer = snapshot.current_layer.as_ref().ok_or(Error::NoCanvas)?.0;
        Ok(Self {
            stamp: snapshot.stamp,
            revision: snapshot.revision,
            layer,
            dirty: snapshot.dirty,
            size: (snapshot.width, snapshot.height),
        })
    }

    fn document(self) -> Document {
        Document::Canvas {
            session: self.stamp.token(),
            edits: self.stamp.edits(),
            saved: (!self.dirty).then_some(self.stamp.edits()),
        }
    }

    fn verify(self, now: &Snapshot) -> Result<(), Error> {
        if Self::read(now)? != self {
            return Err(Error::Stale);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Target {
    basis: Basis,
    intent: Intent,
    has_selection: bool,
    into_mask: bool,
}

impl Target {
    fn observe(s: &CanvasSession, now: &Snapshot, intent: Intent) -> Result<Self, Error> {
        let basis = Basis::read(now)?;
        if matches!(intent, Intent::Copy(_)) && !cfg!(any(target_os = "macos", target_os = "windows")) {
            return Err(Error::Unsupported);
        }
        let info = s.info();
        if s.edits() != basis.stamp.edits()
            || s.reopened_after_loss() != basis.stamp.recovery()
            || info.revision != basis.revision
            || (info.width, info.height) != basis.size
        {
            return Err(Error::Stale);
        }
        if info.error.is_some()
            || !s.canvas_made()
            || !s.touch_input_quiescent()
            || s.touch_deadline().is_some()
            || s.recolor_on()
            || s.arranging_pictures()
            || s.select_hover_mark()
            || !s.selection_outlines().is_empty()
        {
            return Err(Error::Busy);
        }
        if s.model_info().is_some() || s.has_private_oil_material_for_export() {
            return Err(Error::Unsupported);
        }
        let layers = s.layers();
        let mut current = layers.iter().filter(|row| row.current);
        let row = current.next().ok_or(Error::NoCanvas)?;
        if current.next().is_some() || row.id != basis.layer {
            return Err(Error::Stale);
        }
        if layers.iter().any(|l| l.private) {
            return Err(Error::Unsupported);
        }
        let into_mask = match intent {
            Intent::Copy(source) => {
                png::check_size(info.width, info.height)?;
                let whole = source == CopySource::Canvas;
                if (!whole && s.why_not_copied(false).is_some())
                    || s.raster_clipboard_notice(None, whole, false).is_some()
                {
                    return Err(Error::Unsupported);
                }
                false
            }
            Intent::PasteExternal => {
                if row.locked || layers.iter().any(|l| l.picked) {
                    return Err(Error::Unsupported);
                }
                s.pastes_into_mask()
            }
        };
        Ok(Self { basis, intent, has_selection: s.has_selection(), into_mask })
    }
}

mod sealed {
    pub trait Session {}
    impl Session for crate::document_session::DocumentSession {}
}

/// The adapter stays unavailable until the actual DocumentSession owner
/// implements both hooks. No shell, renderer or foreign session can implement it.
pub trait Owner: sealed::Session {
    fn inspect_clipboard(&self, inspection: Inspection) -> Result<Witness, Error>;
    fn apply_clipboard(&mut self, operator: Operator) -> Receipt;
}

/// Created only by Binding. Resolve against the live session on its worker.
pub struct Inspection {
    stamp: Stamp,
    intent: Intent,
}

pub struct Witness {
    identity: Weak<CanvasSession>,
    target: Target,
}

impl Inspection {
    pub fn stamp(&self) -> Stamp {
        self.stamp
    }

    pub fn read(self, session: &Arc<CanvasSession>, now: &Snapshot) -> Result<Witness, Error> {
        if self.stamp != now.stamp {
            return Err(Error::Stale);
        }
        Ok(Witness { identity: Arc::downgrade(session), target: Target::observe(session, now, self.intent)? })
    }
}

/// One per worker. No canvas handle or mutable selection crosses to GPUI.
#[derive(Default)]
pub struct Binding {
    issued: custody::Slot<Weak<CanvasSession>>,
    local: PhantomData<Rc<()>>,
}

#[must_use]
pub struct Review {
    key: custody::Key,
    target: Target,
}

impl Binding {
    pub fn invalidate(&mut self) {
        self.issued.invalidate();
    }

    pub fn inspect(
        &mut self,
        owner: &impl Owner,
        stamp: Stamp,
        intent: Intent,
        host: HostWork,
    ) -> Result<Review, Error> {
        self.invalidate();
        if host != HostWork::Settled {
            return Err(Error::Busy);
        }
        let Witness { identity, target } = owner.inspect_clipboard(Inspection { stamp, intent })?;
        Ok(Review { key: self.issued.issue(identity), target })
    }

    pub fn execute(&mut self, owner: &mut impl Owner, request: Request, host: HostWork) -> Receipt {
        let identity = match self.issued.take(&request.review.key) {
            Ok(identity) => identity,
            Err(e) => return request.refuse(e),
        };
        if host != HostWork::Settled {
            return request.refuse(Error::Busy);
        }
        if request.revoked() {
            return request.refuse(Error::Stale);
        }
        owner.apply_clipboard(Operator { request, identity, local: PhantomData })
    }
}
/// Clipboard file lists require a separate explicit Open decision. They
/// cannot be submitted to the operator, even if a file has a PNG suffix.
#[must_use]
pub enum Offer {
    Open(Pending<Asset>),
    Action(Offered),
}

enum Payload {
    Copy,
    External(Png),
}

pub struct Offered(Request);

#[must_use]
pub struct Request {
    ticket: Ticket,
    review: Review,
    payload: Payload,
    lease: Pending<()>,
}

impl Request {
    pub fn ticket(&self) -> Ticket {
        self.ticket
    }

    fn revoked(&self) -> bool {
        self.lease.check(&self.review.target.basis.document()).is_err() || self.review.key.check().is_err()
    }

    fn refuse(self, error: Error) -> Receipt {
        Receipt { ticket: self.ticket, review: self.review, result: Err(error), lease: self.lease }
    }
}

impl Services {
    /// Call after polling the exclusive review. Capture the *next* worker
    /// ticket before requesting clipboard data. Never reticket a late read.
    pub fn clipboard_offer(
        &mut self,
        window: &Window,
        app: &App,
        ticket: Ticket,
        now: &Snapshot,
        review: Review,
    ) -> Result<impl Future<Output = Result<Offer, Error>> + use<>, Error> {
        review.key.check()?;
        review.target.basis.verify(now)?;
        let current = super::host_bridge::worker_revision(ticket, now)?;
        enum Task<F> {
            Copy(Pending<CopySource>),
            Read(F),
        }
        let task = match review.target.intent {
            Intent::Copy(source) => Task::Copy(self.copy(window, current, source)?),
            Intent::PasteExternal => Task::Read(self.clipboard(window, app, current)?),
        };
        Ok(async move {
            let (payload, lease) = match task {
                Task::Copy(copy) => (Payload::Copy, copy.with(())),
                Task::Read(read) => match read.await? {
                    Incoming::Open(asset) => {
                        review.key.check()?;
                        asset.check(&current)?;
                        return Ok(Offer::Open(asset));
                    }
                    Incoming::Paste(image) => {
                        let mut pixels = None;
                        let lease = image.process(&current, |png| {
                            pixels = Some(png);
                            Ok::<_, Error>(())
                        })?;
                        (Payload::External(pixels.ok_or(Error::NoImage)?), lease)
                    }
                },
            };
            review.key.check()?;
            lease.check(&current)?;
            Ok(Offer::Action(Offered(Request { ticket, review, payload, lease })))
        })
    }

    /// UI boundary. Check the live window, gate, command serial and snapshot
    /// before moving the private payload onto the worker.
    pub fn admit_clipboard(
        &self,
        window: &Window,
        ticket: Ticket,
        now: &Snapshot,
        Offered(request): Offered,
    ) -> Result<Request, Error> {
        self.check_window(window)?;
        if self.closing || window.has_active_prompt() {
            return Err(Error::Busy);
        }
        if request.ticket != ticket || !self.gate.owns(&request.lease) || request.revoked() {
            return Err(Error::Stale);
        }
        request.review.target.basis.verify(now)?;
        Ok(request)
    }

    /// Use a fresh, serialized snapshot. The worker must remain idle through
    /// this callback. A Submitted receipt does not acknowledge OS delivery.
    pub fn publish_worker_copy(
        &self,
        window: &mut Window,
        app: &App,
        now: &Snapshot,
        delivery: Delivery,
    ) -> Result<Submitted, Error> {
        self.check_window(window)?;
        if self.closing || window.has_active_prompt() {
            return Err(Error::Busy);
        }
        if !self.gate.owns(&delivery.lease) {
            return Err(Error::Stale);
        }
        let current = delivery.review.target.basis.document();
        delivery.review.target.basis.verify(now)?;
        delivery.review.key.check()?;
        delivery.lease.check(&current)?;
        let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, delivery.png.into_bytes());
        delivery.review.key.check()?;
        self.publish_copy(window, app, current, delivery.lease.with(PreparedCopy { image, notice: None }))
    }
}

/// Only a live, sealed DocumentSession owner can obtain an operator.
pub struct Operator {
    request: Request,
    identity: Weak<CanvasSession>,
    local: PhantomData<Rc<()>>,
}

impl Operator {
    pub fn stamp(&self) -> Stamp {
        self.request.review.target.basis.stamp
    }

    pub fn reject(self, error: Error) -> Receipt {
        self.request.refuse(error)
    }

    /// Run only on the worker with no outstanding effects. Never retry a
    /// reviewed mask as a new layer. Record even a failed mutation attempt.
    pub fn run(self, session: &Arc<CanvasSession>, now: &Snapshot) -> Receipt {
        if !self.identity.ptr_eq(&Arc::downgrade(session)) {
            return self.reject(Error::Stale);
        }
        let Request { ticket, review, payload, lease } = self.request;
        let target = review.target;
        let check = || -> Result<(), Error> {
            if Target::observe(session, now, target.intent)? != target {
                return Err(Error::Stale);
            }
            review.key.check()?;
            Ok(lease.check(&target.basis.document())?)
        };
        let result = check().and_then(|()| match (target.intent, payload) {
            (Intent::Copy(source), Payload::Copy) => {
                let image = match source {
                    CopySource::Canvas => session.copy_canvas(),
                    CopySource::Layer => session.copy_layer(),
                }
                .ok_or(Error::NoImage)?;
                pixels::validate(&image)?;
                if (image.width, image.height) != target.basis.size {
                    return Err(Error::Stale);
                }
                let straight = menrva_core::copy_straight(&image);
                let bytes = menrva_core::picture_png(&straight, &session.copy_profile()).ok_or(Error::NoImage)?;
                let png = Png::new(bytes)?;
                png.static_bytes()?;
                check()?;
                Ok(Effect::Encoded(png))
            }
            (Intent::PasteExternal, Payload::External(png)) => {
                let image = pixels::decode(png)?;
                check()?;
                let placed = if target.into_mask {
                    session.paste_picture_into_mask(image).then_some(Placement::Mask)
                } else {
                    session.insert_image(image, false).map(Placement::Layer)
                };
                Ok(Effect::Attempted(placed.ok_or(Error::InsertionFailed)))
            }
            _ => Err(Error::Unsupported),
        });
        Receipt { ticket, review, result, lease }
    }
}

enum Effect {
    Encoded(Png),
    Attempted(Result<Placement, Error>),
}

#[must_use]
pub struct Delivery {
    png: Png,
    review: Review,
    lease: Pending<()>,
}

#[must_use]
pub struct Receipt {
    ticket: Ticket,
    review: Review,
    result: Result<Effect, Error>,
    lease: Pending<()>,
}

#[must_use]
pub enum Outcome {
    Refused(Error),
    Encoded(Delivery),
    Attempted(Result<Placement, Error>),
}

impl Receipt {
    pub fn ticket(&self) -> Ticket {
        self.ticket
    }

    pub fn attempted_paste(&self) -> bool {
        matches!(self.result, Ok(Effect::Attempted(_)))
    }

    /// Keep admission through reporting. Cancellation racing an attempted
    /// insertion cannot turn that result into permission to retry.
    pub fn report<R>(self, report: impl FnOnce(Outcome, bool) -> R) -> R {
        let revoked =
            self.lease.check(&self.review.target.basis.document()).is_err() || self.review.key.check().is_err();
        match self.result {
            Err(error) => report(Outcome::Refused(error), revoked),
            Ok(Effect::Attempted(placed)) => report(Outcome::Attempted(placed), revoked),
            Ok(Effect::Encoded(_)) if revoked => report(Outcome::Refused(Error::Stale), true),
            Ok(Effect::Encoded(png)) => {
                report(Outcome::Encoded(Delivery { png, review: self.review, lease: self.lease }), false)
            }
        }
    }
}

#[cfg(test)]
mod contracts {
    use super::*;

    #[test]
    fn only_owned_payloads_need_to_cross_the_worker_channel() {
        fn transferable<T: Send + 'static>() {}
        transferable::<Review>();
        transferable::<Request>();
        transferable::<Receipt>();
        transferable::<Delivery>();
    }
}

#[cfg(test)]
mod portable_tests {
    use super::{custody::Slot, pixels};
    use crate::platform_services::{
        Error,
        admission::{Gate, Revision},
        png::Png,
    };
    use menrva_core::ThumbnailImage;
    use std::{
        fs,
        io::{self, Read, Seek, Write},
    };

    fn png() -> Result<Vec<u8>, Error> {
        let image = ThumbnailImage { width: 2, height: 1, rgba: vec![252, 128, 16, 128, 1, 207, 77, 255] };
        menrva_core::picture_png(&image, &[]).ok_or(Error::NoImage)
    }

    #[test]
    fn review_belongs_to_one_worker_and_survives_only_until_replaced() -> Result<(), Error> {
        let mut a = Slot::default();
        let mut b = Slot::default();
        let old = a.issue(4);
        let foreign = b.issue(4);
        let next = a.issue(4);
        assert_eq!(old.check(), Err(Error::Stale));
        assert_eq!(a.take(&old), Err(Error::Stale));
        assert_eq!(a.take(&foreign), Err(Error::Stale));
        assert_eq!(a.take(&next)?, 4);
        assert_eq!(a.take(&next), Err(Error::Stale));
        next.check()?;
        a.invalidate();
        assert_eq!(next.check(), Err(Error::Stale));
        drop(b);
        assert_eq!(foreign.check(), Err(Error::Stale));
        Ok(())
    }

    #[test]
    fn owned_pixels_survive_source_replacement_and_cancel_blocks_delivery() -> Result<(), Error> {
        fn storage(e: io::Error) -> Error {
            Error::Storage(e.to_string())
        }
        let file = std::env::temp_dir().join(format!("menrva-worker-clipboard-{}.png", std::process::id()));
        let source = png()?;
        let mut out = fs::OpenOptions::new().read(true).write(true).create_new(true).open(&file).map_err(storage)?;
        let saved = (|| -> io::Result<_> {
            out.write_all(&source)?;
            out.rewind()?;
            let mut read = Vec::new();
            out.read_to_end(&mut read)?;
            out.set_len(0)?;
            Ok(read)
        })();
        drop(out);
        fs::remove_file(file).map_err(storage)?;
        let state = Revision::Canvas { session: 9, edits: 2, saved: None };
        let mut gate = Gate::default();
        let held = gate.begin(state).ok_or(Error::Busy)?.with(Png::new(saved.map_err(storage)?)?);
        let work = std::thread::spawn(move || {
            held.process(&state, |png| {
                let image = pixels::decode(png)?;
                assert_eq!((image.width, image.height), (2, 1));
                assert_eq!(image.rgba, [252, 128, 16, 128, 1, 207, 77, 255]);
                Ok::<_, Error>(image)
            })
        });
        let result = work.join().map_err(|_| Error::Disconnected)??;
        gate.cancel();
        assert!(gate.begin(state).is_none());
        let mut applied = false;
        assert!(result.finish(&gate, &state, |_| applied = true).is_err());
        assert!(!applied);
        assert!(!gate.busy());
        Ok(())
    }

    #[test]
    fn corrupt_or_ambiguous_png_and_mismatched_pixels_never_reach_paste() -> Result<(), Error> {
        let good = png()?;
        let mut bad = good.clone();
        let data = bad.windows(4).position(|s| s == b"IDAT").ok_or(Error::NoImage)?;
        *bad.get_mut(data + 4).ok_or(Error::NoImage)? ^= 0xff;
        assert!(matches!(pixels::decode(Png::new(bad)?), Err(Error::Core(_))));
        let mut tail = good.clone();
        *tail.last_mut().ok_or(Error::NoImage)? ^= 1;
        assert!(pixels::decode(Png::new(tail)?).is_err());
        let mut trailing = good.clone();
        trailing.extend_from_slice(&good);
        assert!(pixels::decode(Png::new(trailing)?).is_err());
        let mut animated = good.clone();
        animated.get_mut(data..data + 4).ok_or(Error::NoImage)?.copy_from_slice(b"acTL");
        assert!(pixels::decode(Png::new(animated)?).is_err());
        let mut oversized = good;
        oversized.get_mut(16..20).ok_or(Error::NoImage)?.copy_from_slice(&16385u32.to_be_bytes());
        assert!(Png::new(oversized).is_err());
        for len in [0, 7, 9] {
            let image = ThumbnailImage { width: 2, height: 1, rgba: vec![0; len] };
            assert!(pixels::validate(&image).is_err());
        }
        Ok(())
    }
}
