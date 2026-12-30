//! Viewport-local coordinates and bounded frame ownership. The shared CanvasSession,
//! not this adapter, owns document zoom, rotation, layers, history, and input.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

/// A rectangle in toolkit logical points, in window coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogicalRect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// Backend admission limits, including a per-target byte budget for 4-byte pixels.
/// The backend must supply its actual device limits; no silent resolution reduction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetLimits {
    pub max_edge: u32,
    pub max_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeometryError {
    Invalid,
    TooLarge,
}

/// Geometry is admitted before allocating. Extents round to nearest physical pixel;
/// zero-sized or over-budget targets are not repaired into arbitrary 1-pixel frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    bounds: LogicalRect,
    display_scale: f32,
    extent: Extent,
}

impl Geometry {
    pub fn new(bounds: LogicalRect, display_scale: f64, limits: TargetLimits) -> Result<Self, GeometryError> {
        let right = bounds.left + bounds.width;
        let bottom = bounds.top + bounds.height;
        if ![bounds.left, bounds.top, bounds.width, bounds.height, right, bottom, display_scale]
            .into_iter()
            .all(f64::is_finite)
            || bounds.width <= 0.0
            || bounds.height <= 0.0
            || right <= bounds.left
            || bottom <= bounds.top
            || display_scale <= 0.0
            || display_scale > f64::from(f32::MAX)
            || (display_scale as f32) == 0.0
        {
            return Err(GeometryError::Invalid);
        }
        let side = |logical: f64| {
            let physical = (logical * display_scale).round();
            if !physical.is_finite() || physical > f64::from(limits.max_edge) {
                return Err(GeometryError::TooLarge);
            }
            if physical < 1.0 {
                return Err(GeometryError::Invalid);
            }
            // Core pen events take f32 pixel positions. Beyond 2^24, adjacent
            // integral positions would not remain distinguishable.
            if physical > 16_777_216.0 {
                return Err(GeometryError::TooLarge);
            }
            Ok(physical as u32)
        };
        let extent = Extent { width: side(bounds.width)?, height: side(bounds.height)? };
        let bytes = u64::from(extent.width)
            .checked_mul(u64::from(extent.height))
            .and_then(|count| count.checked_mul(4))
            .ok_or(GeometryError::TooLarge)?;
        if bytes > limits.max_bytes {
            return Err(GeometryError::TooLarge);
        }
        Ok(Self { bounds, display_scale: display_scale as f32, extent })
    }

    pub fn bounds(self) -> LogicalRect {
        self.bounds
    }

    pub fn extent(self) -> Extent {
        self.extent
    }

    /// Pass this to CanvasSession::set_display_scale; it is the real display
    /// density, not the view zoom or either rounded target scale.
    pub fn display_scale(self) -> f32 {
        self.display_scale
    }

    /// New presses must be inside the half-open viewport. GPUI window points
    /// become viewport-local target pixels, not document pixel positions.
    pub fn hit(self, x: f64, y: f64) -> Option<(f32, f32)> {
        // Compare in window coordinates. Subtracting a fractional origin can
        // move an exact edge inside or reject the last interior point.
        let scale = f64::from(self.display_scale);
        let end = |origin: f64, span: f64, pixels: u32| {
            // Native bounds divide the snapped origin and span separately.
            // Recover the original far edge only if both round-trip exactly.
            let start = (origin * scale).round();
            let length = f64::from(pixels);
            if start / scale == origin && length / scale == span { (start + length) / scale } else { origin + span }
        };
        let LogicalRect { left, top, width, height } = self.bounds;
        if !(left..end(left, width, self.extent.width)).contains(&x)
            || !(top..end(top, height, self.extent.height)).contains(&y)
        {
            return None;
        }
        // Narrowing to f32 can round the last inside point up to the exclusive
        // right/bottom edge. Keep an admitted press inside those edges.
        let (x, y) = self.captured(x, y)?;
        Some((x.min((self.extent.width as f32).next_down()), y.min((self.extent.height as f32).next_down())))
    }

    /// Once a pointer has been captured, forward representable positions
    /// outside the viewport as well. Capture itself belongs to the host.
    /// Preserve target proportions including sub-pixel extent rounding.
    pub fn captured(self, x: f64, y: f64) -> Option<(f32, f32)> {
        let x = ((x - self.bounds.left) / self.bounds.width * f64::from(self.extent.width)) as f32;
        let y = ((y - self.bounds.top) / self.bounds.height * f64::from(self.extent.height)) as f32;
        (x.is_finite() && y.is_finite()).then_some((x, y))
    }
}

/// The initial parity path specifies sRGB-encoded color and an opaque target.
/// The producer and UI compositor must agree on texture view format, color,
/// alpha mode, and orientation; no document-profile relabeling is allowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetFormat {
    Rgba8UnormSrgb,
    Bgra8UnormSrgb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// CPU staging is a measured parity reference only, not a production stroke path.
    StagedReadback,
    /// Requires a separately qualified platform import and ownership/fence implementation.
    NativeInterop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Presentation {
    pub format: TargetFormat,
    pub route: Route,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameTicket {
    owner: u64,
    generation: u64,
    serial: u64,
}

/// A producer holds the real shared session Arc, not a cloned document model.
/// A single job can be outstanding; the host owns scheduling and GPU waits.
pub struct FrameRequest<S> {
    pub session: Arc<S>,
    pub geometry: Geometry,
    pub presentation: Presentation,
    ticket: FrameTicket,
}

impl<S> FrameRequest<S> {
    pub fn ticket(&self) -> FrameTicket {
        self.ticket
    }
}

/// Ready payload: the producer has already completed the rendering/import
/// synchronization required by its route. The payload must own the consumer
/// resource lease through the UI renderer's actual GPU completion.
pub struct ReadyFrame<F> {
    pub ticket: FrameTicket,
    pub extent: Extent,
    pub presentation: Presentation,
    pub payload: F,
}

/// Integration seam for a backend owning a device-compatible render target or
/// an explicitly imported native resource. Implementations must follow
/// CanvasSession::use_gpu/show_in/draw, confirm a fresh frames_drawn receipt,
/// and report completion only after the route's producer fence. On failure,
/// the host calls Viewport::fail rather than silently presenting old bytes.
pub trait FrameProducer<S> {
    type Frame;
    type Error;
    fn produce(&mut self, request: FrameRequest<S>) -> Result<ReadyFrame<Self::Frame>, Self::Error>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    Accepted,
    Stale,
    Invalid,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CounterExhausted;

/// One current session, at most one producer job, and at most one accepted
/// presentation lease. Geometry/session/device changes hide invalidated
/// presentations immediately, while old jobs must still finish or be explicitly
/// failed before a replacement job starts. This prevents an unbounded queue.
pub struct Viewport<S, F> {
    session: Option<Arc<S>>,
    geometry: Option<Geometry>,
    presentation: Presentation,
    owner: u64,
    generation: u64,
    serial: u64,
    dirty: bool,
    in_flight: Option<FrameTicket>,
    presented: Option<ReadyFrame<F>>,
}

impl<S, F> Viewport<S, F> {
    pub fn new(presentation: Presentation) -> Result<Self, CounterExhausted> {
        static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);
        let mut owner = NEXT_OWNER.load(Ordering::Relaxed);
        loop {
            let next = owner.checked_add(1).ok_or(CounterExhausted)?;
            match NEXT_OWNER.compare_exchange_weak(owner, next, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => break,
                Err(current) => owner = current,
            }
        }
        Ok(Self {
            session: None,
            geometry: None,
            presentation,
            owner,
            generation: 0,
            serial: 0,
            dirty: false,
            in_flight: None,
            presented: None,
        })
    }

    fn invalidate(&mut self) -> Result<(), CounterExhausted> {
        self.generation = self.generation.checked_add(1).ok_or(CounterExhausted)?;
        self.presented = None;
        self.dirty = true;
        Ok(())
    }

    pub fn attach(&mut self, session: Option<Arc<S>>) -> Result<(), CounterExhausted> {
        self.invalidate()?;
        self.session = session;
        Ok(())
    }

    /// None represents a hidden, minimized or otherwise unavailable viewport.
    pub fn set_geometry(&mut self, geometry: Option<Geometry>) -> Result<(), CounterExhausted> {
        if geometry != self.geometry {
            self.invalidate()?;
            self.geometry = geometry;
        }
        Ok(())
    }

    /// Call even if the extent stays the same after device loss or route change.
    /// Backends must retire actual GPU imports safely; the controller only
    /// invalidates their presentation identity and releases its own lease.
    pub fn reset_presentation(&mut self, presentation: Presentation) -> Result<(), CounterExhausted> {
        self.invalidate()?;
        self.presentation = presentation;
        Ok(())
    }

    /// Host calls this for CanvasSession::wants_frame or its draw() deadline.
    /// Ordinary updates preserve the last current-generation presentation.
    pub fn request_redraw(&mut self) {
        self.dirty = true;
    }

    pub fn begin(&mut self) -> Result<Option<FrameRequest<S>>, CounterExhausted> {
        if !self.dirty || self.in_flight.is_some() {
            return Ok(None);
        }
        let (Some(session), Some(geometry)) = (self.session.as_ref(), self.geometry) else {
            return Ok(None);
        };
        self.serial = self.serial.checked_add(1).ok_or(CounterExhausted)?;
        let ticket = FrameTicket { owner: self.owner, generation: self.generation, serial: self.serial };
        self.in_flight = Some(ticket);
        self.dirty = false;
        Ok(Some(FrameRequest { session: Arc::clone(session), geometry, presentation: self.presentation, ticket }))
    }

    /// Call only with a producer completion, not just a submitted command.
    /// A stale/duplicate response cannot clear another job's in-flight slot.
    pub fn complete(&mut self, frame: ReadyFrame<F>) -> Completion {
        if self.in_flight != Some(frame.ticket) {
            return Completion::Stale;
        }
        self.in_flight = None;
        if frame.ticket.generation != self.generation {
            return Completion::Stale;
        }
        if self.geometry.is_none_or(|g| frame.extent != g.extent()) || frame.presentation != self.presentation {
            return Completion::Invalid;
        }
        self.presented = Some(frame);
        Completion::Accepted
    }

    /// Failure (including a cancelled job that has actually stopped) releases
    /// the one producer slot. No automatic hot retry: host recovery or the
    /// engine's next redraw request must explicitly re-arm the controller.
    pub fn fail(&mut self, ticket: FrameTicket) -> Completion {
        if self.in_flight != Some(ticket) {
            return Completion::Stale;
        }
        self.in_flight = None;
        if ticket.generation != self.generation { Completion::Stale } else { Completion::Failed }
    }

    /// Current-generation presentation only. The host must retain an imported
    /// texture independently until GPUI's consumer GPU commands finish.
    pub fn presented(&self) -> Option<&ReadyFrame<F>> {
        self.presented.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Check<T = ()> = Result<T, String>;

    fn detail(error: impl std::fmt::Debug) -> String {
        format!("{error:?}")
    }

    const LIMITS: TargetLimits = TargetLimits { max_edge: 8192, max_bytes: 64 * 1024 * 1024 };
    const PRESENTATION: Presentation =
        Presentation { format: TargetFormat::Rgba8UnormSrgb, route: Route::StagedReadback };

    fn geometry(width: f64, height: f64, scale: f64) -> Check<Geometry> {
        Geometry::new(LogicalRect { left: 21.5, top: 72.125, width, height }, scale, LIMITS).map_err(detail)
    }

    fn ready(req: &FrameRequest<&'static str>, value: u32) -> ReadyFrame<u32> {
        ReadyFrame {
            ticket: req.ticket(),
            extent: req.geometry.extent(),
            presentation: req.presentation,
            payload: value,
        }
    }

    fn attached() -> Check<Viewport<&'static str, u32>> {
        let mut viewport = Viewport::new(PRESENTATION).map_err(detail)?;
        viewport.attach(Some(Arc::new("document A"))).map_err(detail)?;
        viewport.set_geometry(Some(geometry(100.0, 60.0, 1.5)?)).map_err(detail)?;
        Ok(viewport)
    }

    fn begin(v: &mut Viewport<&'static str, u32>) -> Check<FrameRequest<&'static str>> {
        v.begin().map_err(detail)?.ok_or_else(|| "expected a frame request".into())
    }

    #[test]
    fn fractional_dpi_and_relative_mapping() -> Check {
        let g = geometry(100.2, 60.3, 1.25)?;
        assert_eq!(g.extent(), Extent { width: 125, height: 75 });
        assert_eq!(g.display_scale(), 1.25);
        assert_eq!(g.hit(21.5, 72.125), Some((0.0, 0.0)));
        assert_eq!(g.hit(71.6, 102.275), Some((62.5, 37.5)));
        assert!(g.hit(121.71, 72.125).is_none());
        assert!(g.hit(21.49, 72.125).is_none());
        assert!(g.hit(f64::NAN, 72.125).is_none());
        let last = g.hit((21.5 + 100.2_f64).next_down(), 72.125).ok_or("last interior point missed")?;
        assert!(last.0 < 125.0);
        assert!(g.captured(20.0, 72.125).is_some_and(|(x, _)| x < 0.0));
        assert!(g.captured(1e300, 0.0).is_none());
        Ok(())
    }

    #[test]
    fn snapped_press_edges_are_half_open_before_mapping() -> Check {
        // NativeViewport supplies separately divided origins and spans.
        // The final two cases round origin + span above and below the edge.
        for (start, end) in [(200., 801.), (-4., 3.), (1., 5.)] {
            for scale in [1., 1.25, 1.5, 1.75, 2., 2.5, 3.] {
                let origin = start / scale;
                let span = (end - start) / scale;
                let bounds = LogicalRect { left: origin, top: origin, width: span, height: span };
                let g = Geometry::new(bounds, scale, LIMITS).map_err(detail)?;
                let edge = end / scale;
                assert_eq!(g.hit(origin, origin), Some((0., 0.)));
                assert_eq!(g.hit(origin.next_down(), origin), None);
                assert_eq!(g.hit(origin, origin.next_down()), None);
                assert_eq!(g.hit(edge, origin), None);
                assert_eq!(g.hit(origin, edge), None);
                let last = ((end - start) as f32).next_down();
                assert_eq!(g.hit(edge.next_down(), edge.next_down()), Some((last, last)));
                assert_eq!(g.captured(edge, edge), Some(((end - start) as f32, (end - start) as f32)));
            }
        }
        Ok(())
    }

    #[test]
    fn reject_invisible_and_over_budget_targets() {
        let rect = |width| LogicalRect { left: 0.0, top: 0.0, width, height: 8192.0 };
        for width in [0.0, -1.0, f64::INFINITY, f64::NAN] {
            assert_eq!(Geometry::new(rect(width), 1.0, LIMITS), Err(GeometryError::Invalid));
        }
        assert_eq!(Geometry::new(rect(9000.0), 1.0, LIMITS), Err(GeometryError::TooLarge));
        assert_eq!(Geometry::new(rect(8192.0), 1.0, LIMITS), Err(GeometryError::TooLarge));
        assert_eq!(Geometry::new(rect(0.1), 1.0, LIMITS), Err(GeometryError::Invalid));
        assert_eq!(Geometry::new(rect(100.0), 0.0, LIMITS), Err(GeometryError::Invalid));
    }

    #[test]
    fn resize_invalidates_presentation_and_discards_stale_completion() -> Check {
        let mut v = attached()?;
        let first = begin(&mut v)?;
        assert_eq!(v.complete(ready(&first, 1)), Completion::Accepted);
        v.request_redraw();
        let old = begin(&mut v)?;
        v.set_geometry(Some(geometry(150.0, 60.0, 1.5)?)).map_err(detail)?;
        assert!(v.presented().is_none());
        assert!(v.begin().map_err(detail)?.is_none());
        assert_eq!(v.complete(ready(&old, 2)), Completion::Stale);
        let next = begin(&mut v)?;
        assert_eq!(v.complete(ready(&old, 2)), Completion::Stale);
        assert!(v.begin().map_err(detail)?.is_none());
        assert_eq!(v.complete(ready(&next, 3)), Completion::Accepted);
        assert_eq!(v.presented().map(|frame| frame.payload), Some(3));
        Ok(())
    }

    #[test]
    fn replacement_keeps_old_job_session_alive_but_never_shows_its_frame() -> Check {
        let mut v = attached()?;
        let old = begin(&mut v)?;
        v.attach(Some(Arc::new("document B"))).map_err(detail)?;
        assert_eq!(*old.session, "document A");
        assert!(v.begin().map_err(detail)?.is_none());
        assert_eq!(v.complete(ready(&old, 1)), Completion::Stale);
        let current = begin(&mut v)?;
        assert_eq!(*current.session, "document B");
        assert_eq!(v.complete(ready(&current, 2)), Completion::Accepted);
        v.attach(None).map_err(detail)?;
        assert!(v.presented().is_none());
        assert!(v.begin().map_err(detail)?.is_none());
        Ok(())
    }

    #[test]
    fn redraw_coalesces_and_failed_job_needs_explicit_retry() -> Check {
        let mut v = attached()?;
        let pending = begin(&mut v)?;
        for _ in 0..1000 {
            v.request_redraw();
            assert!(v.begin().map_err(detail)?.is_none());
        }
        assert_eq!(v.complete(ready(&pending, 1)), Completion::Accepted);
        let next = begin(&mut v)?;
        assert_eq!(v.fail(next.ticket()), Completion::Failed);
        assert!(v.begin().map_err(detail)?.is_none());
        assert_eq!(v.presented().map(|frame| frame.payload), Some(1));
        v.request_redraw();
        assert!(v.begin().map_err(detail)?.is_some());
        Ok(())
    }

    #[test]
    fn hidden_and_device_reset_reject_old_and_mismatched_targets() -> Check {
        let mut v = attached()?;
        let pending = begin(&mut v)?;
        v.set_geometry(None).map_err(detail)?;
        assert_eq!(v.fail(pending.ticket()), Completion::Stale);
        assert!(v.begin().map_err(detail)?.is_none());
        v.set_geometry(Some(geometry(100.0, 60.0, 1.5)?)).map_err(detail)?;
        let pending = begin(&mut v)?;
        v.reset_presentation(Presentation { format: TargetFormat::Bgra8UnormSrgb, route: Route::NativeInterop })
            .map_err(detail)?;
        assert_eq!(v.complete(ready(&pending, 1)), Completion::Stale);
        let new = begin(&mut v)?;
        let mut mismatched = ready(&new, 2);
        mismatched.presentation = PRESENTATION;
        assert_eq!(v.complete(mismatched), Completion::Invalid);
        assert!(v.presented().is_none());
        Ok(())
    }

    #[test]
    fn crossing_windows_cannot_submit_a_matching_generation_and_serial() -> Check {
        let mut a = attached()?;
        let mut b = attached()?;
        let job_a = begin(&mut a)?;
        let job_b = begin(&mut b)?;
        assert_eq!(a.complete(ready(&job_b, 1)), Completion::Stale);
        assert!(a.begin().map_err(detail)?.is_none());
        assert_eq!(a.complete(ready(&job_a, 2)), Completion::Accepted);
        let mut wrong_extent = ready(&job_b, 3);
        wrong_extent.extent.width -= 1;
        assert_eq!(b.complete(wrong_extent), Completion::Invalid);
        assert!(b.presented().is_none());
        Ok(())
    }

    #[test]
    fn generation_exhaustion_fails_closed() -> Check {
        let mut v = attached()?;
        v.generation = u64::MAX;
        assert_eq!(v.attach(None), Err(CounterExhausted));
        assert_eq!(v.session.as_deref(), Some(&"document A"));
        Ok(())
    }
}
