//! Reference transport for the GPUI experiment. The serialized session owner
//! runs SessionSource. Only NativeViewport touches the window. The two GPU
//! devices never exchange textures or submission indices.

use std::{
    sync::{Arc, Weak},
    time::Instant,
};

use crate::{
    dispatch::SessionToken,
    frame_publisher::{Captured, FramePublisher, FrameTask, PublishError, REFERENCE, Reply, Wake},
    staging::{StageError, StagingPool},
    viewport::{
        Completion, CounterExhausted, Extent, FrameProducer, FrameRequest, FrameTicket, Geometry, GeometryError,
        LogicalRect, ReadyFrame, TargetLimits,
    },
};
use gpui::{Bounds, Pixels, RenderImage, Window};
use menrva_core::CanvasSession;
use menrva_engine::profile::Profile;
use menrva_gpu::{Gpu, GpuError};

/// Mirrors GPUI 0.3.0 Window::snap_bounds, including half ties towards zero.
/// The same admitted rectangle must also be passed to the input mapper.
fn geometry(
    origin: (f32, f32),
    size: (f32, f32),
    scale: f32,
    limits: TargetLimits,
) -> Result<Option<Geometry>, GeometryError> {
    let (x, y) = origin;
    let (w, h) = size;
    if ![x, y, w, h, scale, x + w, y + h].into_iter().all(f32::is_finite) || w < 0.0 || h < 0.0 || scale <= 0.0 {
        return Err(GeometryError::Invalid);
    }
    let edge = |v: f32| {
        let v = v * scale;
        f64::from((v.abs() - 0.5).ceil().copysign(v))
    };
    let (left, right, top, bottom) = (edge(x), edge(x + w), edge(y), edge(y + h));
    if ![left, right, top, bottom].into_iter().all(f64::is_finite) {
        return Err(GeometryError::Invalid);
    }
    if left == right || top == bottom {
        return Ok(None);
    }
    let scale = f64::from(scale);
    Geometry::new(
        LogicalRect {
            left: left / scale,
            top: top / scale,
            width: (right - left) / scale,
            height: (bottom - top) / scale,
        },
        scale,
        limits,
    )
    .map(Some)
}

#[derive(Debug)]
pub enum SourceError {
    SessionAlreadyBound,
    CanvasUnavailable,
    WrongOwner,
    TargetTooLarge,
    NoDraw,
    Validation,
    DeviceLost,
    Staging(StageError),
    Gpu(GpuError),
}

// This module has no toolkit dependency. A copy-only receipt from a pooled
// target is insufficient, even when frames_drawn has advanced.
mod device {
    use super::{
        Captured, Extent, FrameRequest, Gpu, REFERENCE, ReadyFrame, SourceError, StageError, StagingPool, TargetLimits,
        Wake,
    };
    use crate::staging::{Encoding, ReadbackLayout, RenderEvidence, RenderReceipt, RowOrder, StagingJob};
    use menrva_gpu::wgpu;

    pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

    pub fn check(gpu: &Gpu, errors: u64) -> Result<(), SourceError> {
        if gpu.is_lost() {
            Err(SourceError::DeviceLost)
        } else if gpu.errors() != errors {
            Err(SourceError::Validation)
        } else {
            Ok(())
        }
    }

    /// Conservative even on a backend which reads multiple strips. Leave room
    /// for Menrva's eight-byte per-copy marker at every possible strip size.
    pub(super) fn stride(extent: Extent, limits: TargetLimits, buffer_limit: u64) -> Result<usize, SourceError> {
        let Extent { width, height } = extent;
        let row = u64::from(width) * 4;
        let bytes = row.checked_mul(u64::from(height)).ok_or(SourceError::TargetTooLarge)?;
        let padded = row.next_multiple_of(u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT));
        let marked = padded.checked_mul(u64::from(height)).and_then(|n| n.checked_add(8));
        if width == 0
            || height == 0
            || width.max(height) > limits.max_edge
            || bytes > limits.max_bytes
            || bytes > isize::MAX as u64
            || padded > u64::from(u32::MAX)
            || marked.is_none_or(|n| n > buffer_limit)
        {
            return Err(SourceError::TargetTooLarge);
        }
        usize::try_from(row).map_err(|_| SourceError::TargetTooLarge)
    }

    pub struct Target {
        pub view: wgpu::TextureView,
        texture: wgpu::Texture,
        extent: Extent,
        job: StagingJob,
    }

    impl Target {
        pub fn prepare<S>(
            gpu: &Gpu,
            request: &FrameRequest<S>,
            limits: TargetLimits,
            pool: &StagingPool,
        ) -> Result<Self, SourceError> {
            if request.presentation != REFERENCE {
                return Err(SourceError::Staging(StageError::WrongLayout));
            }
            let extent = request.geometry.extent();
            let stride = stride(extent, limits, gpu.device.limits().max_buffer_size)?;
            let job = pool
                .begin(
                    request,
                    ReadbackLayout {
                        extent,
                        stride,
                        format: REFERENCE.format,
                        encoding: Encoding::SrgbEncoded,
                        row_order: RowOrder::TopDown,
                    },
                )
                .map_err(SourceError::Staging)?;
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Menrva GPUI reference target"),
                size: wgpu::Extent3d { width: extent.width, height: extent.height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            // Deliberately pay one extra round trip on this reference route.
            // There is no public access to the session's render encoder.
            let mut encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("Menrva transparent witness") });
            drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Menrva reset display alpha"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            }));
            gpu.submit_proved(encoder).map_err(SourceError::Gpu)?;
            Ok(Self { view, texture, extent, job })
        }

        pub fn read(
            self,
            gpu: &Gpu,
            errors: u64,
            ticket: crate::viewport::FrameTicket,
            before: u64,
            after: u64,
            wake: Wake,
        ) -> Result<ReadyFrame<Captured>, SourceError> {
            if before.checked_add(1) != Some(after) {
                return Err(SourceError::NoDraw);
            }
            check(gpu, errors)?;
            let bytes = menrva_gpu::read_texture(gpu, &self.texture, self.extent.width, self.extent.height)
                .map_err(SourceError::Gpu)?;
            check(gpu, errors)?;
            // Sole writer after the proven transparent clear is session.draw.
            // Every output pixel has to have changed alpha. Never synthesize
            // opaque bytes. Staging also verifies exact size and channel order.
            verify_output(&bytes, self.job.expected_bytes())?;
            let ready = self
                .job
                .finish(
                    bytes,
                    RenderReceipt {
                        ticket,
                        frames_before: before,
                        frames_after: after,
                        evidence: RenderEvidence::TargetRenderAndCopy,
                        device_lost: false,
                    },
                )
                .map_err(SourceError::Staging)?;
            Ok(ReadyFrame {
                ticket: ready.ticket,
                extent: ready.extent,
                presentation: ready.presentation,
                payload: Captured { pixels: ready.payload, wake },
            })
        }
    }

    pub(super) fn verify_output(bytes: &[u8], expected: usize) -> Result<(), SourceError> {
        if bytes.len() != expected || expected == 0 || !expected.is_multiple_of(4) {
            return Err(SourceError::Staging(StageError::BadLength));
        }
        if bytes.iter().skip(3).step_by(4).any(|&alpha| alpha != 255) {
            return Err(SourceError::Staging(StageError::NonOpaque));
        }
        Ok(())
    }
}

/// Construct on the same serialized owner that applies input and commands.
/// The caller must supply a session which has never been bound to a GPU.
/// In particular never retry use_gpu on a session whose first bind failed.
pub struct SessionSource {
    session: Arc<CanvasSession>,
    gpu: Gpu,
    limits: TargetLimits,
    pool: StagingPool,
    shown: Option<Geometry>,
    started: Instant,
    errors: u64,
}

impl SessionSource {
    pub fn bind_unshown(
        session: Arc<CanvasSession>,
        gpu: Gpu,
        mut limits: TargetLimits,
        pool: StagingPool,
        started: Instant,
    ) -> Result<Self, SourceError> {
        if session.canvas_made() {
            return Err(SourceError::SessionAlreadyBound);
        }
        limits.max_edge = limits.max_edge.min(gpu.max_texture_size());
        let errors = gpu.errors();
        device::check(&gpu, errors)?;
        session.use_gpu(gpu.clone());
        device::check(&gpu, errors)?;
        if !session.canvas_made() {
            return Err(SourceError::CanvasUnavailable);
        }
        Ok(Self { session, gpu, limits, pool, shown: None, started, errors })
    }

    /// Send this binding to the UI owner. No document copy or second binding.
    pub fn binding(&self) -> Binding {
        Binding {
            generation: Arc::new(()),
            session: Arc::clone(&self.session),
            gpu: self.gpu.clone(),
            limits: self.limits,
            errors: self.errors,
        }
    }
}

impl FrameProducer<CanvasSession> for SessionSource {
    type Frame = Captured;
    type Error = SourceError;

    fn produce(&mut self, request: FrameRequest<CanvasSession>) -> Result<ReadyFrame<Captured>, SourceError> {
        if !Arc::ptr_eq(&self.session, &request.session) {
            return Err(SourceError::WrongOwner);
        }
        device::check(&self.gpu, self.errors)?;
        if !self.session.canvas_made() {
            return Err(SourceError::CanvasUnavailable);
        }
        let target = device::Target::prepare(&self.gpu, &request, self.limits, &self.pool)?;
        device::check(&self.gpu, self.errors)?;
        let geometry = request.geometry;
        let Extent { width, height } = geometry.extent();
        if self.shown.map(Geometry::display_scale) != Some(geometry.display_scale()) {
            self.session.set_display_scale(geometry.display_scale());
        }
        if let Some(previous) = self.shown {
            if previous.extent() != geometry.extent() {
                self.session.resize_window(width, height);
            }
        } else {
            self.session.show_in(width, height);
        }
        self.shown = Some(geometry);
        let before = self.session.frames_drawn();
        let next = self.session.draw(&target.view, device::FORMAT, (width, height), Profile::Srgb, self.started);
        let due = next.and_then(|delay| Instant::now().checked_add(delay));
        let after = self.session.frames_drawn();
        let wake = Wake { due, wants_frame: self.session.wants_frame() };
        target.read(&self.gpu, self.errors, request.ticket(), before, after, wake)
    }
}

/// Identifies a single installed renderer for cross-turn observations.
/// Holding a witness never pins a session, payload, GPU or texture.
#[derive(Clone, Debug)]
pub struct BindingWitness {
    token: SessionToken,
    generation: Weak<()>,
}

impl BindingWitness {
    /// Early rejection on the serialized owner. Also validate the study
    /// itself there, then check NativeViewport::accepts_publication at delivery.
    pub fn live(&self, token: SessionToken) -> bool {
        token == self.token && self.generation.strong_count() != 0
    }

    fn matches(&self, token: SessionToken, generation: &Arc<()>) -> bool {
        token == self.token && self.generation.ptr_eq(&Arc::downgrade(generation))
    }
}

pub struct Binding {
    // Only this non-cloneable binding owns the strong generation marker.
    generation: Arc<()>,
    session: Arc<CanvasSession>,
    gpu: Gpu,
    limits: TargetLimits,
    errors: u64,
}

#[derive(Debug)]
pub enum ViewError {
    Counter(CounterExhausted),
    Geometry(GeometryError),
    Source(SourceError),
    Image,
    Scene(String),
    Moved,
    Detached,
}

/// One successful image paint, sampled synchronously in its GPUI callback.
/// A repaint can change the mask without changing the ticket. This record
/// describes only that call. It grants no input or presentation authority.
#[derive(Debug)]
#[non_exhaustive]
pub struct PaintObservation {
    pub receipt: crate::staging::RenderReceipt,
    pub window: gpui::WindowId,
    pub geometry: Geometry,
    /// Platform report for the window as a whole, independent of the image.
    pub window_visibility: gpui::WindowVisibility,
    /// Intersection with the active GPUI content mask in device pixels.
    /// An empty rectangle means clipped out. None means indeterminate.
    /// Nonempty bounds cannot establish opacity, occlusion or compositor delivery.
    pub mask_overlap: Option<Bounds<gpui::ScaledPixels>>,
}

// GPUI 0.3.0 paint_image first intersects the two supplied bounds, even
// when identical. Its sprite has the identity transform. Window::snap_bounds
// rounds ties toward zero, while cover_bounds expands nonempty masks outward.
fn mask_overlap(bounds: Bounds<f32>, mask: Bounds<f32>, scale: f32) -> Option<Bounds<f32>> {
    let finite = |b: Bounds<f32>| {
        [b.left(), b.top(), b.right(), b.bottom(), b.size.width, b.size.height].into_iter().all(f32::is_finite)
    };
    if !scale.is_finite() || scale <= 0. || !finite(bounds) || !finite(mask) {
        return None;
    }
    let image = bounds.intersect(&bounds);
    if image.is_empty() {
        return Some(Bounds::default());
    }
    let round = |v: f32| (v.abs() - 0.5).ceil().copysign(v);
    let snap = |b: Bounds<f32>, near: fn(f32) -> f32, far: fn(f32) -> f32| {
        let start = gpui::point(near(b.left() * scale), near(b.top() * scale));
        let end = if b.is_empty() {
            start
        } else {
            gpui::point(far(b.right() * scale).max(start.x), far(b.bottom() * scale).max(start.y))
        };
        Bounds::from_corners(start, end)
    };
    let sprite = snap(image, round, round);
    let cover = snap(mask, f32::floor, f32::ceil);
    (finite(sprite) && finite(cover)).then(|| sprite.intersect(&cover))
}

pub struct NativeViewport {
    publisher: FramePublisher<CanvasSession, Arc<RenderImage>>,
    binding: Option<Binding>,
}

fn image(bytes: Vec<u8>, extent: Extent) -> Result<Arc<RenderImage>, ViewError> {
    // GPUI's image::Frame container carries BGRA in this API. from_raw takes
    // ownership without interpreting channels. Alpha is exactly 255.
    let buffer = image::RgbaImage::from_raw(extent.width, extent.height, bytes).ok_or(ViewError::Image)?;
    Ok(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

fn snapped(bounds: Bounds<Pixels>, scale: f32, limits: TargetLimits) -> Result<Option<Geometry>, GeometryError> {
    geometry(
        (bounds.origin.x.into(), bounds.origin.y.into()),
        (bounds.size.width.into(), bounds.size.height.into()),
        scale,
        limits,
    )
}

impl NativeViewport {
    pub fn new() -> Result<Self, ViewError> {
        Ok(Self { publisher: FramePublisher::new().map_err(ViewError::Counter)?, binding: None })
    }

    /// Pass None on close, GPUI device loss, or before a recovery transition.
    /// A later binding must go through layout again, even at the old size.
    pub fn attach(&mut self, binding: Option<Binding>) -> Result<(), ViewError> {
        self.publisher.attach(binding.as_ref().map(|b| Arc::clone(&b.session))).map_err(ViewError::Counter)?;
        self.binding = binding;
        self.retire_layout()
    }

    /// Call when the shell withdraws its layout, before waiting for input
    /// cancellation or close review. This drops the front, acknowledgement
    /// and wake without touching the device or revoking the document binding.
    /// Return the one outstanding reply as usual. It cannot build an image.
    pub fn retire_layout(&mut self) -> Result<(), ViewError> {
        self.publisher.set_geometry(None).map_err(ViewError::Counter)
    }

    fn limits(&mut self) -> Result<TargetLimits, ViewError> {
        let binding = self.binding.as_ref().ok_or(ViewError::Detached)?;
        if let Err(error) = device::check(&binding.gpu, binding.errors) {
            self.attach(None)?;
            return Err(ViewError::Source(error));
        }
        Ok(binding.limits)
    }

    /// Supply the verified token and weak owner from the connected broker.
    /// This checks the binding only. Studio still gates visibility on paint.
    pub fn publication_binding(
        &mut self,
        token: SessionToken,
        owner: &Weak<CanvasSession>,
    ) -> Result<BindingWitness, ViewError> {
        let binding = self.binding.as_ref().ok_or(ViewError::Detached)?;
        if !owner.ptr_eq(&Arc::downgrade(&binding.session)) {
            return Err(ViewError::Source(SourceError::WrongOwner));
        }
        let generation = Arc::downgrade(&binding.generation);
        self.limits()?;
        Ok(BindingWitness { token, generation })
    }

    /// Recheck immediately before installing a read-only publication in the UI.
    /// Ordinary redraws keep this binding. For screen-relative pixels also
    /// require the original nonempty acknowledged frame ticket and layout.
    pub fn accepts_publication(&mut self, token: SessionToken, witness: &BindingWitness) -> Result<bool, ViewError> {
        let Some(binding) = &self.binding else { return Ok(false) };
        if !witness.matches(token, &binding.generation) {
            return Ok(false);
        }
        self.limits()?;
        Ok(true)
    }

    /// Call at layout, after the previous input geometry's cancellation barrier.
    pub fn resize(&mut self, bounds: Bounds<Pixels>, scale: f32) -> Result<Option<Geometry>, ViewError> {
        let admitted = snapped(bounds, scale, self.limits()?);
        self.publisher.set_geometry(admitted.unwrap_or(None)).map_err(ViewError::Counter)?;
        admitted.map_err(ViewError::Geometry)
    }

    pub fn request_redraw(&mut self) {
        self.publisher.request_redraw();
    }

    pub fn begin(&mut self) -> Result<Option<FrameTask<CanvasSession>>, ViewError> {
        self.limits()?;
        self.publisher.begin().map_err(ViewError::Counter)
    }

    pub fn publish(&mut self, reply: Reply<SourceError>) -> Result<Completion, ViewError> {
        // Always drain the reply, even if this device has since been lost.
        let loss = self.binding.as_ref().and_then(|b| device::check(&b.gpu, b.errors).err());
        if loss.is_some() {
            self.attach(None)?;
        }
        match self.publisher.publish(reply, image) {
            Ok(result) => match loss {
                Some(error) => Err(ViewError::Source(error)),
                None => Ok(result),
            },
            Err(PublishError::Image(e)) => Err(e),
            Err(PublishError::Producer(e)) => {
                if matches!(
                    e,
                    SourceError::DeviceLost
                        | SourceError::Validation
                        | SourceError::Gpu(_)
                        | SourceError::CanvasUnavailable
                ) {
                    self.attach(None)?;
                }
                Err(ViewError::Source(e))
            }
        }
    }

    pub fn wake(&self) -> Option<Wake> {
        self.publisher.wake()
    }

    /// Session draw and copy metadata for the last accepted paint of this
    /// front. GPUI device completion and compositor feedback are separate.
    pub fn acknowledged_receipt(&self) -> Option<crate::staging::RenderReceipt> {
        self.publisher.acknowledged_receipt()
    }

    pub fn acknowledged(&self) -> Option<FrameTicket> {
        self.publisher.acknowledged()
    }

    /// Opt-in diagnostic entry point for the same paint. Call once in place
    /// of paint. No observation survives here for later callbacks to reuse.
    pub fn paint_observed(
        &mut self,
        window: &mut Window,
        bounds: Bounds<Pixels>,
    ) -> Result<Option<PaintObservation>, ViewError> {
        let Some(ticket) = self.paint(window, bounds)? else { return Ok(None) };
        let receipt = self
            .acknowledged_receipt()
            .filter(|r| r.ticket == ticket)
            .ok_or_else(|| ViewError::Scene("missing matching draw receipt".into()))?;
        let geometry = self.publisher.geometry().ok_or(ViewError::Moved)?;
        let overlap =
            mask_overlap(bounds.map(f32::from), window.content_mask().bounds.map(f32::from), geometry.display_scale());
        Ok(Some(PaintObservation {
            receipt,
            window: window.window_handle().window_id(),
            geometry,
            window_visibility: window.visibility(),
            mask_overlap: overlap.map(|area| area.map(gpui::ScaledPixels)),
        }))
    }

    /// Call once from a GPUI paint callback, without extra scaling or tint.
    /// The atlas takes its own upload bytes. Request eviction as soon as the
    /// image is no longer in a rendered or next scene.
    pub fn paint(&mut self, window: &mut Window, bounds: Bounds<Pixels>) -> Result<Option<FrameTicket>, ViewError> {
        let admitted = snapped(bounds, window.scale_factor(), self.limits()?);
        if admitted.is_err() {
            self.retire_layout()?;
        }
        let layout = admitted.map_err(ViewError::Geometry)?;
        if layout != self.publisher.geometry() {
            self.retire_layout()?;
            return Err(ViewError::Moved);
        }
        self.publisher.paint(|data| {
            window
                .paint_image(bounds, bounds, Default::default(), Arc::clone(data), 0, false)
                .map_err(|e| ViewError::Scene(e.to_string()))?;
            window.drop_image(Arc::clone(data)).map_err(|e| ViewError::Scene(e.to_string()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: TargetLimits = TargetLimits { max_edge: 8192, max_bytes: 64 << 20 };

    #[test]
    fn gpui_rounds_edges_independently_and_hidden_is_not_one_pixel() -> Result<(), String> {
        for (x, w, scale, width) in
            [(0.5, 4.5, 1., 5), (1., 4., 1.5, 6), (-0.5, 1., 1., 0), (0., 0., 2., 0), (2., 0.125, 2., 0)]
        {
            let g = geometry((x, 0.), (w, 3.), scale, LIMITS).map_err(|e| format!("{e:?}"))?;
            assert_eq!(g.map(|g| g.extent().width).unwrap_or(0), width);
        }
        assert_eq!(geometry((0., 0.), (f32::NAN, 2.), 1., LIMITS), Err(GeometryError::Invalid));
        assert_eq!(geometry((0., 0.), (8193., 2.), 1., LIMITS), Err(GeometryError::TooLarge));
        Ok(())
    }

    #[test]
    fn mask_overlap_distinguishes_culling_from_a_single_device_pixel() -> Result<(), String> {
        let rect = |x, y, w, h| Bounds::new(gpui::point(x, y), gpui::size(w, h));
        let image = rect(1., 1., 4., 4.);
        let overlap = |mask| mask_overlap(image, mask, 1.5).ok_or("invalid clip");
        // The image snaps to [1, 7) on both axes. A touching mask is empty.
        assert!(overlap(rect(5., 1., 2., 4.))?.is_empty());
        assert!(overlap(rect(1., 5., 4., 2.))?.is_empty());
        assert!(overlap(rect(2.25, 2.25, 0., 1.))?.is_empty());
        assert!(overlap(rect(2.25, 2.25, 1., -0.5))?.is_empty());
        assert_eq!(overlap(rect(4.5, 4.5, 1., 1.))?, rect(6., 6., 1., 1.));
        assert_eq!(overlap(image)?, rect(1., 1., 6., 6.));
        assert!(mask_overlap(image, rect(f32::NAN, 0., 3., 4.), 1.).is_none());
        assert!(mask_overlap(image, image, f32::MAX).is_none());
        Ok(())
    }

    #[test]
    fn proof_needs_room_and_every_pixel_written() {
        let e = Extent { width: 65, height: 3 };
        assert!(device::stride(e, LIMITS, 3 * 512 + 7).is_err());
        assert_eq!(device::stride(e, LIMITS, 3 * 512 + 8).ok(), Some(260));
        assert!(device::stride(e, TargetLimits { max_bytes: 779, ..LIMITS }, 3 * 512 + 8).is_err());
        assert!(device::stride(Extent { width: u32::MAX, height: u32::MAX }, LIMITS, u64::MAX).is_err());
        let mut data = [1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255];
        assert!(device::verify_output(&data, 12).is_ok());
        assert!(device::verify_output(&data, 8).is_err());
        for alpha in 0..255 {
            for channel in data.iter_mut().skip(3).step_by(4).take(1) {
                *channel = alpha;
            }
            assert!(matches!(device::verify_output(&data, 12), Err(SourceError::Staging(StageError::NonOpaque))));
        }
        assert!(device::verify_output(&[0; 12], 12).is_err());
        assert!(device::verify_output(&[1, 2, 3, 255, 4, 5, 6, 0], 8).is_err());
    }

    #[test]
    fn gpui_image_preserves_bgra_allocation_and_identity() -> Result<(), ViewError> {
        let bytes = vec![14, 27, 254, 255, 76, 101, 35, 255];
        let ptr = bytes.as_ptr();
        let extent = Extent { width: 2, height: 1 };
        let first = image(bytes, extent)?;
        let actual = first.as_bytes(0).ok_or(ViewError::Image)?;
        assert_eq!(actual, &[14, 27, 254, 255, 76, 101, 35, 255]);
        assert_eq!(actual.as_ptr(), ptr);
        assert_ne!(first.id, image(actual.to_vec(), extent)?.id);
        Ok(())
    }
}

// Requires the real shared core, a working headless adapter and the GPUI
// dependency graph. A missing adapter is a failure when explicitly selected.
#[cfg(test)]
mod native_tests {
    use super::*;
    use menrva_gpu::wgpu;

    #[test]
    #[ignore = "requires a qualified headless Menrva device and the native graph"]
    fn retiring_layout_during_draw_preserves_binding_and_drains_before_relayout() -> Result<(), String> {
        fn report(error: impl std::fmt::Debug) -> String {
            format!("{error:?}")
        }
        let session = CanvasSession::new(37, 23);
        let pool = StagingPool::new(2, 37 * 23 * 8);
        let mut source = SessionSource::bind_unshown(
            session,
            Gpu::headless().map_err(report)?,
            TargetLimits { max_edge: 37, max_bytes: 37 * 23 * 4 },
            pool.clone(),
            Instant::now(),
        )
        .map_err(report)?;
        let mut view = NativeViewport::new().map_err(report)?;
        let binding = source.binding();
        let original = Arc::downgrade(&binding.generation);
        view.attach(Some(binding)).map_err(report)?;
        let bounds = Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), gpui::size(gpui::px(37.), gpui::px(23.)));
        view.resize(bounds, 1.).map_err(report)?.ok_or("no layout")?;
        let first = view.begin().map_err(report)?.ok_or("missing first draw")?;
        assert_eq!(view.publish(first.run(&mut source)).map_err(report)?, Completion::Accepted);
        view.request_redraw();
        let job = view.begin().map_err(report)?.ok_or("missing late draw")?;
        let late = job.run(&mut source);
        assert_eq!(pool.in_use().frames, 2);
        view.retire_layout().map_err(report)?;
        view.retire_layout().map_err(report)?;
        assert_eq!(original.strong_count(), 1);
        assert_eq!(pool.in_use().frames, 1);
        assert!(view.wake().is_none());
        assert!(view.acknowledged().is_none());
        assert!(view.begin().map_err(report)?.is_none());
        view.resize(bounds, 1.).map_err(report)?.ok_or("no replacement layout")?;
        assert!(view.begin().map_err(report)?.is_none());
        assert_eq!(view.publish(late).map_err(report)?, Completion::Stale);
        assert_eq!(pool.in_use().frames, 0);
        let fresh = view.begin().map_err(report)?.ok_or("credit not returned")?;
        assert_eq!(view.publish(fresh.run(&mut source)).map_err(report)?, Completion::Accepted);
        view.attach(None).map_err(report)?;
        assert_eq!(original.strong_count(), 0);
        assert_eq!(pool.in_use().frames, 0);
        Ok(())
    }

    #[test]
    #[ignore = "requires a qualified headless Menrva device and the native graph"]
    fn session_to_gpui_matches_direct_display_bytes() -> Result<(), String> {
        fn report(error: impl std::fmt::Debug) -> String {
            format!("{error:?}")
        }
        let gpu = Gpu::headless().map_err(report)?;
        let info = gpu.adapter.get_info();
        eprintln!("Menrva adapter {:?} {:?} {}", info.backend, info.device_type, info.name);
        let session = CanvasSession::new(37, 23);
        let limits = TargetLimits { max_edge: 1024, max_bytes: 4 << 20 };
        let pool = StagingPool::new(2, 8 << 20);
        let started = Instant::now();
        let mut source = SessionSource::bind_unshown(Arc::clone(&session), gpu.clone(), limits, pool.clone(), started)
            .map_err(report)?;
        let mut viewport = NativeViewport::new().map_err(report)?;
        viewport.attach(Some(source.binding())).map_err(report)?;
        for (width, height) in [(257_u32, 139_u32), (317, 131)] {
            let bounds = gpui::Bounds::new(
                gpui::point(gpui::px(0.), gpui::px(0.)),
                gpui::size(gpui::px(width as f32), gpui::px(height as f32)),
            );
            viewport.resize(bounds, 1.).map_err(report)?.ok_or("hidden")?;
            let task = viewport.begin().map_err(report)?.ok_or("no task")?;
            let ticket = task.ticket();
            let draw_before = session.frames_drawn();
            assert_eq!(viewport.publish(task.run(&mut source)).map_err(report)?, Completion::Accepted);
            assert_eq!(viewport.acknowledged_receipt(), None);
            // A second direct session draw of the unchanged static document.
            // No staging or reference swizzle in the oracle path.
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("independent static display"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                view_formats: &[],
            });
            let before = session.frames_drawn();
            session.draw(
                &texture.create_view(&Default::default()),
                wgpu::TextureFormat::Rgba8UnormSrgb,
                (width, height),
                Profile::Srgb,
                started,
            );
            assert_eq!(before.checked_add(1), Some(session.frames_drawn()));
            let raw = menrva_gpu::read_texture(&gpu, &texture, width, height).map_err(report)?;
            assert_eq!(raw.len(), (width * height * 4) as usize);
            viewport
                .publisher
                .paint(|rendered| {
                    let bytes = rendered.as_bytes(0).ok_or("missing image")?;
                    assert_eq!(bytes.len(), raw.len());
                    for (i, ([r, g, b, a], target)) in
                        raw.as_chunks::<4>().0.iter().zip(bytes.as_chunks::<4>().0).enumerate()
                    {
                        assert_eq!(*a, 255, "alpha at pixel {i}");
                        assert_eq!(*target, [*b, *g, *r, *a], "pixel {i}");
                    }
                    Ok::<_, String>(())
                })?
                .ok_or("no image")?;
            // The oracle advanced the session again before the paint. The
            // accepted image still identifies the original display draw.
            let receipt = viewport.acknowledged_receipt().ok_or("missing display receipt")?;
            assert_eq!(receipt.ticket, ticket);
            assert_eq!((receipt.frames_before, receipt.frames_after), (draw_before, before));
            device::check(&gpu, source.errors).map_err(report)?;
            assert_eq!(pool.in_use().frames, 1);
        }
        viewport.attach(None).map_err(report)?;
        assert_eq!(pool.in_use().frames, 0);
        Ok(())
    }
}
