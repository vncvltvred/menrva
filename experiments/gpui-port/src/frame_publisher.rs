//! Single-flight delivery from a serialized canvas owner to a UI scene.
//! Acknowledgement here means that the scene accepted the image. It does not
//! measure compositor completion or allow early reuse of imported textures.

use std::{sync::Arc, time::Instant};

use crate::{
    staging::{CpuFrame, PresentationLease, RenderReceipt},
    viewport::{
        Completion, CounterExhausted, Extent, FrameProducer, FrameRequest, FrameTicket, Geometry, Presentation,
        ReadyFrame, Route, TargetFormat, Viewport,
    },
};

pub const REFERENCE: Presentation = Presentation { format: TargetFormat::Rgba8UnormSrgb, route: Route::StagedReadback };

/// Absolute time, so a slow readback doesn't extend the session's deadline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wake {
    pub due: Option<Instant>,
    pub wants_frame: bool,
}

pub struct Captured {
    pub pixels: CpuFrame,
    pub wake: Wake,
}

/// Non-cloneable. The host must return even a refused or cancelled job.
#[must_use]
pub struct FrameTask<S>(FrameRequest<S>);

/// Return on the UI thread. No native image has been built yet.
#[must_use]
pub struct Reply<E> {
    ticket: FrameTicket,
    result: Result<ReadyFrame<Captured>, E>,
}

impl<S> FrameTask<S> {
    pub fn ticket(&self) -> FrameTicket {
        self.0.ticket()
    }

    pub fn run<P: FrameProducer<S, Frame = Captured>>(self, source: &mut P) -> Reply<P::Error> {
        Reply { ticket: self.ticket(), result: source.produce(self.0) }
    }

    /// Only for a job that never started.
    pub fn cancel<E>(self, reason: E) -> Reply<E> {
        Reply { ticket: self.ticket(), result: Err(reason) }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum PublishError<E, C> {
    Producer(E),
    Image(C),
}

pub struct FramePublisher<S, T> {
    viewport: Viewport<S, PresentationLease<T>>,
    geometry: Option<Geometry>,
    current_job: Option<FrameTicket>,
    acknowledged: Option<FrameTicket>,
    wake: Option<Wake>,
}

impl<S, T> FramePublisher<S, T> {
    pub fn new() -> Result<Self, CounterExhausted> {
        Ok(Self {
            viewport: Viewport::new(REFERENCE)?,
            geometry: None,
            current_job: None,
            acknowledged: None,
            wake: None,
        })
    }

    fn invalidate(&mut self) {
        self.current_job = None;
        self.acknowledged = None;
        self.wake = None;
    }

    /// Also use for a device change, even if the session has the same address.
    /// Detaching hides the image immediately. An old job still owns the one
    /// producer slot until its reply arrives.
    pub fn attach(&mut self, session: Option<Arc<S>>) -> Result<(), CounterExhausted> {
        self.viewport.attach(session)?;
        self.invalidate();
        Ok(())
    }

    pub fn set_geometry(&mut self, geometry: Option<Geometry>) -> Result<(), CounterExhausted> {
        if geometry != self.geometry {
            self.viewport.set_geometry(geometry)?;
            self.geometry = geometry;
            self.invalidate();
        }
        Ok(())
    }

    pub fn geometry(&self) -> Option<Geometry> {
        self.geometry
    }

    pub fn request_redraw(&mut self) {
        self.viewport.request_redraw();
    }

    pub fn begin(&mut self) -> Result<Option<FrameTask<S>>, CounterExhausted> {
        let Some(request) = self.viewport.begin()? else { return Ok(None) };
        self.current_job = Some(request.ticket());
        self.wake = None;
        Ok(Some(FrameTask(request)))
    }

    /// Discard obsolete jobs before calling the potentially expensive image
    /// constructor. Preserve a valid prior presentation on transient failure.
    pub fn publish<E, C>(
        &mut self,
        reply: Reply<E>,
        image: impl FnOnce(Vec<u8>, Extent) -> Result<T, C>,
    ) -> Result<Completion, PublishError<E, C>> {
        let ticket = reply.ticket;
        if self.current_job != Some(ticket) {
            self.viewport.fail(ticket);
            return Ok(Completion::Stale);
        }
        self.current_job = None;
        let frame = reply.result.map_err(|error| {
            self.viewport.fail(ticket);
            PublishError::Producer(error)
        })?;
        if frame.ticket != ticket
            || frame.presentation != REFERENCE
            || self.geometry.map(Geometry::extent) != Some(frame.extent)
            || !frame.payload.pixels.matches(ticket, frame.extent, frame.presentation)
        {
            self.viewport.fail(ticket);
            return Ok(Completion::Invalid);
        }
        let payload = frame.payload.pixels.into_presentation(image).map_err(|error| {
            self.viewport.fail(ticket);
            PublishError::Image(error)
        })?;
        let status = self.viewport.complete(ReadyFrame {
            ticket,
            extent: frame.extent,
            presentation: frame.presentation,
            payload,
        });
        if status == Completion::Accepted {
            self.acknowledged = None;
            self.wake = Some(frame.payload.wake);
        }
        Ok(status)
    }

    pub fn wake(&self) -> Option<Wake> {
        self.wake
    }

    /// Return the producer's original draw receipt only for the current
    /// successfully painted lease. Never sample a newer session counter here.
    pub fn acknowledged_receipt(&self) -> Option<RenderReceipt> {
        let receipt = self.viewport.presented()?.payload.receipt();
        (self.acknowledged == Some(receipt.ticket)).then_some(receipt)
    }

    /// The current image's ticket only if its latest paint attempt succeeded.
    pub fn acknowledged(&self) -> Option<FrameTicket> {
        self.acknowledged_receipt().map(|receipt| receipt.ticket)
    }

    /// Paint only the latest accepted image. The consumer must take over its
    /// own storage before returning or retain the entire lease separately.
    pub fn paint<E>(&mut self, paint: impl FnOnce(&T) -> Result<(), E>) -> Result<Option<FrameTicket>, E> {
        let Some(frame) = self.viewport.presented() else { return Ok(None) };
        // A failed repaint revokes scene acceptance, but keeps the front and its lease.
        self.acknowledged = None;
        paint(frame.payload.payload())?;
        self.acknowledged = Some(frame.ticket);
        Ok(self.acknowledged())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        staging::{Encoding, ReadbackLayout, RenderEvidence, RowOrder, StageError, StagingPool},
        viewport::{LogicalRect, TargetLimits},
    };

    // Explicit synthetic stage input, never evidence of device execution.
    struct Bytes(StagingPool);

    impl FrameProducer<u8> for Bytes {
        type Frame = Captured;
        type Error = StageError;
        fn produce(&mut self, request: FrameRequest<u8>) -> Result<ReadyFrame<Captured>, StageError> {
            let extent = request.geometry.extent();
            let stride = extent.width as usize * 4;
            let job = self.0.begin(
                &request,
                ReadbackLayout {
                    extent,
                    stride,
                    format: REFERENCE.format,
                    encoding: Encoding::SrgbEncoded,
                    row_order: RowOrder::TopDown,
                },
            )?;
            let mut buffer = job.allocate()?;
            for (index, pixel) in buffer.pixels_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
                *pixel = [*request.session, index as u8, (index as u8).wrapping_mul(17), 255];
            }
            let frame = buffer.finish(RenderReceipt {
                ticket: request.ticket(),
                frames_before: 8,
                frames_after: 9,
                evidence: RenderEvidence::TargetRenderAndCopy,
                device_lost: false,
            })?;
            Ok(ReadyFrame {
                ticket: frame.ticket,
                extent: frame.extent,
                presentation: frame.presentation,
                payload: Captured { pixels: frame.payload, wake: Wake { due: None, wants_frame: true } },
            })
        }
    }

    fn rect(width: u32, height: u32) -> Result<Geometry, crate::viewport::GeometryError> {
        Geometry::new(
            LogicalRect { left: 0., top: 0., width: width.into(), height: height.into() },
            1.,
            TargetLimits { max_edge: 4096, max_bytes: 32 << 20 },
        )
    }

    fn keep(v: Vec<u8>, _: Extent) -> Result<Vec<u8>, ()> {
        Ok(v)
    }

    type TestResult = Result<(), String>;
    fn problem(e: impl std::fmt::Debug) -> String {
        format!("{e:?}")
    }

    #[test]
    fn odd_rows_are_exact_through_scene_and_ack_requires_success() -> TestResult {
        let mut p = FramePublisher::new().map_err(problem)?;
        p.attach(Some(Arc::new(43))).map_err(problem)?;
        let mut source = Bytes(StagingPool::new(2, 4 << 20));
        for (width, height) in [(1, 1), (63, 7), (64, 5), (65, 3), (1025, 257)] {
            p.set_geometry(Some(rect(width, height).map_err(problem)?)).map_err(problem)?;
            let task = p.begin().map_err(problem)?.ok_or("missing job")?;
            let ticket = task.ticket();
            let reply = task.run(&mut source);
            assert_eq!(p.publish(reply, keep), Ok(Completion::Accepted));
            assert_eq!(p.wake(), Some(Wake { due: None, wants_frame: true }));
            assert_eq!(p.paint(|_| Err("upload")), Err("upload"));
            assert_eq!(p.acknowledged(), None);
            let mut oracle = Vec::new();
            for y in 0..height {
                for x in 0..width {
                    let n = y * width + x;
                    oracle.extend([((17 * n) % 256) as u8, (n % 256) as u8, 43, 255]);
                }
            }
            assert_eq!(
                p.paint(|actual| {
                    assert_eq!(*actual, oracle);
                    Ok::<_, ()>(())
                }),
                Ok(Some(ticket))
            );
            assert_eq!(p.acknowledged(), Some(ticket));
            assert_eq!(source.0.in_use().bytes, oracle.len());
        }
        p.set_geometry(None).map_err(problem)?;
        assert_eq!(p.acknowledged(), None);
        assert_eq!(source.0.in_use().frames, 0);
        Ok(())
    }

    #[test]
    fn failed_repaint_revokes_ack_but_keeps_the_same_front() -> TestResult {
        let mut p = FramePublisher::new().map_err(problem)?;
        let mut source = Bytes(StagingPool::new(1, 8));
        p.attach(Some(Arc::new(43))).map_err(problem)?;
        p.set_geometry(Some(rect(2, 1).map_err(problem)?)).map_err(problem)?;
        let task = p.begin().map_err(problem)?.ok_or("missing frame")?;
        let ticket = task.ticket();
        let reply = task.run(&mut source);
        let address = reply.result.as_ref().map_err(problem)?.payload.pixels.bgra().as_ptr();
        assert_eq!(p.publish(reply, keep), Ok(Completion::Accepted));
        let inspect = |pixels: &Vec<u8>| {
            assert_eq!(pixels.as_ptr(), address);
            assert_eq!(pixels.as_slice(), [0, 0, 43, 255, 17, 1, 43, 255]);
            Ok::<_, ()>(())
        };
        assert_eq!(p.paint(inspect), Ok(Some(ticket)));
        assert_eq!(p.acknowledged(), Some(ticket));
        assert_eq!(p.paint(|_| Err("scene rejected")), Err("scene rejected"));
        assert_eq!(p.acknowledged(), None);
        assert_eq!(source.0.in_use(), crate::staging::InUse { frames: 1, bytes: 8 });
        assert_eq!(p.wake(), Some(Wake { due: None, wants_frame: true }));
        assert!(p.begin().map_err(problem)?.is_none());
        assert_eq!(p.paint(inspect), Ok(Some(ticket)));
        assert_eq!(p.acknowledged(), Some(ticket));
        p.attach(None).map_err(problem)?;
        assert_eq!(source.0.in_use(), crate::staging::InUse { frames: 0, bytes: 0 });
        Ok(())
    }

    #[test]
    fn current_envelope_cannot_publish_another_viewports_same_size_pixels() -> TestResult {
        let setup = |red| {
            let mut view = FramePublisher::<u8, Vec<u8>>::new().map_err(problem)?;
            view.attach(Some(Arc::new(red))).map_err(problem)?;
            view.set_geometry(Some(rect(2, 1).map_err(problem)?)).map_err(problem)?;
            Ok::<_, String>(view)
        };
        let (mut a, mut b) = (setup(43)?, setup(71)?);
        let mut source = Bytes(StagingPool::new(3, 24));
        let first = a.begin().map_err(problem)?.ok_or("first")?;
        let ticket = first.ticket();
        assert_eq!(a.publish(first.run(&mut source), keep), Ok(Completion::Accepted));
        assert_eq!(a.acknowledged_receipt(), None);
        assert_eq!(a.paint(|_| Ok::<_, ()>(())), Ok(Some(ticket)));
        let receipt = a.acknowledged_receipt().ok_or("no draw receipt")?;
        assert_eq!(receipt.ticket, ticket);
        assert_eq!((receipt.frames_before, receipt.frames_after), (8, 9));

        a.request_redraw();
        let mut current = a.begin().map_err(problem)?.ok_or("next")?.run(&mut source);
        let mut other = b.begin().map_err(problem)?.ok_or("other")?.run(&mut source);
        std::mem::swap(
            &mut current.result.as_mut().map_err(problem)?.payload.pixels,
            &mut other.result.as_mut().map_err(problem)?.payload.pixels,
        );
        a.request_redraw();
        assert_eq!(a.publish(current, |_, _| Err("wrong upload")), Ok(Completion::Invalid));
        assert_eq!(b.publish(other, |_, _| Err("wrong upload")), Ok(Completion::Invalid));
        assert_eq!(source.0.in_use().frames, 1);
        assert_eq!(a.wake(), None);
        assert_eq!(a.acknowledged_receipt(), Some(receipt));
        assert_eq!(a.paint(|_| Err("repaint refused")), Err("repaint refused"));
        assert_eq!(a.acknowledged_receipt(), None);
        assert_eq!(a.paint(|_| Ok::<_, ()>(())), Ok(Some(ticket)));
        assert_eq!(a.acknowledged_receipt(), Some(receipt));
        let next = a.begin().map_err(problem)?.ok_or("lost redraw")?;
        let replacement = next.ticket();
        assert_eq!(a.publish(next.run(&mut source), keep), Ok(Completion::Accepted));
        assert_eq!(a.acknowledged_receipt(), None);
        assert_eq!(a.paint(|_| Ok::<_, ()>(())), Ok(Some(replacement)));
        assert_ne!(replacement, ticket);
        a.attach(None).map_err(problem)?;
        assert_eq!(a.acknowledged_receipt(), None);
        assert_eq!(source.0.in_use().frames, 0);
        Ok(())
    }

    #[test]
    fn late_reply_after_resize_loss_or_switch_never_constructs_image() -> TestResult {
        let mut p = FramePublisher::new().map_err(problem)?;
        let mut source = Bytes(StagingPool::new(2, 2048));
        p.attach(Some(Arc::new(1))).map_err(problem)?;
        for i in 0..1000 {
            p.set_geometry(Some(rect(11, 7).map_err(problem)?)).map_err(problem)?;
            p.request_redraw();
            let old = p.begin().map_err(problem)?.ok_or("old")?.run(&mut source);
            match i % 3 {
                0 => p.set_geometry(Some(rect(12, 7).map_err(problem)?)).map_err(problem)?,
                1 => p.attach(Some(Arc::new(2))).map_err(problem)?,
                _ => {
                    p.attach(None).map_err(problem)?;
                    p.attach(Some(Arc::new(3))).map_err(problem)?;
                }
            }
            assert!(p.begin().map_err(problem)?.is_none());
            let mut called = false;
            assert_eq!(
                p.publish(old, |v, e| {
                    called = true;
                    keep(v, e)
                }),
                Ok(Completion::Stale)
            );
            assert!(!called);
            assert_eq!(source.0.in_use().frames, 0);
            let latest = p.begin().map_err(problem)?.ok_or("new")?.run(&mut source);
            assert_eq!(p.publish(latest, keep), Ok(Completion::Accepted));
            assert_eq!(source.0.in_use().frames, 1);
        }
        p.attach(None).map_err(problem)?;
        assert!(p.begin().map_err(problem)?.is_none());
        assert_eq!(source.0.in_use().bytes, 0);
        Ok(())
    }

    #[test]
    fn coalesces_latest_limits_pending_and_releases_failure_permits() -> TestResult {
        let mut p = FramePublisher::new().map_err(problem)?;
        p.attach(Some(Arc::new(4))).map_err(problem)?;
        p.set_geometry(Some(rect(2, 3).map_err(problem)?)).map_err(problem)?;
        let mut source = Bytes(StagingPool::new(2, 48));
        let first = p.begin().map_err(problem)?.ok_or("first")?;
        for _ in 0..1000 {
            p.request_redraw();
        }
        assert_eq!(p.publish(first.run(&mut source), keep), Ok(Completion::Accepted));
        let next = p.begin().map_err(problem)?.ok_or("latest")?;
        let ticket = next.ticket();
        let reply = next.run(&mut source);
        assert_eq!(source.0.in_use().bytes, 48);
        assert_eq!(p.publish(reply, keep), Ok(Completion::Accepted));
        assert!(p.begin().map_err(problem)?.is_none());
        assert_eq!(p.paint(|_| Ok::<_, ()>(())), Ok(Some(ticket)));
        p.request_redraw();
        let cancelled = p.begin().map_err(problem)?.ok_or("cancel")?;
        assert_eq!(p.publish(cancelled.cancel(7), keep), Err(PublishError::Producer(7)));
        p.request_redraw();
        let reply = p.begin().map_err(problem)?.ok_or("retry")?.run(&mut source);
        assert_eq!(p.publish(reply, |_, _| Err(5)), Err(PublishError::Image(5)));
        assert_eq!(source.0.in_use().bytes, 24);
        assert_eq!(p.acknowledged(), Some(ticket));
        p.attach(None).map_err(problem)?;
        assert_eq!(source.0.in_use().frames, 0);
        Ok(())
    }

    #[test]
    fn malformed_extent_and_pressure_preserve_the_current_image() -> TestResult {
        let mut p = FramePublisher::new().map_err(problem)?;
        p.attach(Some(Arc::new(91))).map_err(problem)?;
        p.set_geometry(Some(rect(3, 1).map_err(problem)?)).map_err(problem)?;
        let mut source = Bytes(StagingPool::new(2, 23));
        let current = p.begin().map_err(problem)?.ok_or("first")?;
        let ticket = current.ticket();
        assert_eq!(p.publish(current.run(&mut source), keep), Ok(Completion::Accepted));
        p.request_redraw();
        let full = p.begin().map_err(problem)?.ok_or("full")?.run(&mut source);
        assert_eq!(p.publish(full, keep), Err(PublishError::Producer(StageError::BudgetExhausted)));
        assert_eq!(source.0.in_use().bytes, 12);
        let mut other = Bytes(StagingPool::new(1, 12));
        p.request_redraw();
        let mut broken = p.begin().map_err(problem)?.ok_or("broken")?.run(&mut other);
        broken.result.as_mut().map_err(problem)?.extent.width = 4;
        let mut converted = false;
        assert_eq!(
            p.publish(broken, |v, e| {
                converted = true;
                keep(v, e)
            }),
            Ok(Completion::Invalid)
        );
        assert!(!converted);
        assert_eq!(other.0.in_use().frames, 0);
        assert_eq!(p.paint(|_| Ok::<_, ()>(())), Ok(Some(ticket)));
        p.attach(None).map_err(problem)?;
        assert_eq!(source.0.in_use().frames, 0);
        Ok(())
    }
}
