//! CPU controls run by default. The ignored native test requires a real
//! Menrva device. It deliberately has no missing-adapter success path.

const W: u32 = 65;
const H: u32 = 37;
const BYTES: usize = (W * H * 4) as usize;
const GUARD: u8 = 0xa5;

type Check<T = ()> = Result<T, String>;

fn art() -> Vec<u8> {
    let mut rgba = Vec::with_capacity(BYTES);
    for y in 0..H {
        for x in 0..W {
            let pixel = match (x, y) {
                (0..=12, 0..=12) => [255, 0, 0, 255],
                (52.., 0..=12) => [0, 255, 0, 255],
                (0..=12, 24..) => [0, 0, 255, 255],
                (52.., 24..) => [255, 255, 0, 255],
                _ => [
                    201,
                    (x * 3) as u8,
                    (y * 5) as u8,
                    match (x + y) % 7 {
                        0 => 0,
                        1 => 1,
                        2 => 63,
                        3 => 127,
                        4 => 128,
                        5 => 254,
                        _ => 255,
                    },
                ],
            };
            rgba.extend(pixel);
        }
    }
    rgba
}

// Straight image input to intrinsic layer bytes. No Menrva conversion helpers.
fn premultiplied(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[r, g, b, a]| {
            let channel = |v| (f64::from(v) * f64::from(a) / 255.).round() as u8;
            [channel(r), channel(g), channel(b), a]
        })
        .collect()
}

/// Use a full guard row on either side of the actual WGPU copy. The
/// reference reader never calls Menrva read_texture or the staging swizzle.
struct Rows {
    row: usize,
    pitch: usize,
    count: usize,
}

impl Rows {
    fn new(width: u32, height: u32) -> Check<Self> {
        if !(1..=256).contains(&width) || !(1..=256).contains(&height) {
            return Err("outside bounded test extent".into());
        }
        let row = width as usize * 4;
        Ok(Self { row, pitch: row.div_ceil(256) * 256, count: height as usize })
    }

    fn bytes(&self) -> usize {
        self.pitch * (self.count + 2)
    }

    fn compare(&self, mapped: &[u8], staged: &[u8]) -> Check {
        if mapped.len() != self.bytes() || staged.len() != self.row * self.count {
            return Err("wrong copy length".into());
        }
        let mut rows = mapped.chunks_exact(self.pitch);
        for guard in [rows.next(), rows.next_back()] {
            if guard.is_none_or(|line| line.iter().any(|&b| b != GUARD)) {
                return Err("out-of-range copy".into());
            }
        }
        for (y, (line, bgra)) in rows.zip(staged.chunks_exact(self.row)).enumerate() {
            let visible = line.get(..self.row).ok_or("short row")?;
            for (x, ([r, g, b, a], pixel)) in visible.as_chunks::<4>().0.iter().zip(bgra.as_chunks::<4>().0).enumerate()
            {
                if *a != 255 || *pixel != [*b, *g, *r, 255] {
                    return Err(format!("display mismatch at ({x},{y}) for {pixel:?} vs [{r},{g},{b},{a}]"));
                }
            }
        }
        Ok(())
    }
}

#[test]
fn straight_and_retained_alpha_controls() {
    let straight = art();
    let retained = premultiplied(&straight);
    assert_eq!(straight.len(), BYTES);
    assert_eq!(retained.len(), BYTES);
    assert_eq!(premultiplied(&[201, 99, 1, 128, 123, 45, 6, 0]), [101, 50, 1, 128, 0, 0, 0, 0]);
    for a in [0, 1, 63, 127, 128, 254, 255] {
        assert!(retained.as_chunks::<4>().0.iter().any(|[_, _, _, alpha]| *alpha == a));
    }
    assert_ne!(straight, retained);
}

#[test]
fn oracle_rejects_wrong_row_order_channels_alpha_bounds_and_size() -> Check {
    for (w, pitch) in [(63, 256), (64, 256), (65, 512)] {
        assert_eq!(Rows::new(w, H)?.pitch, pitch);
    }
    assert!(Rows::new(0, 1).is_err());
    assert!(Rows::new(u32::MAX, 1).is_err());
    let rows = Rows::new(1, 2)?;
    let mut mapped = vec![GUARD; rows.bytes()];
    for (row, pixel) in mapped.chunks_exact_mut(rows.pitch).skip(1).zip([[1, 2, 3, 255], [4, 5, 6, 255]]) {
        row.get_mut(..4).ok_or("row")?.copy_from_slice(&pixel);
    }
    let good = [3, 2, 1, 255, 6, 5, 4, 255];
    rows.compare(&mapped, &good)?;
    for bad in [[6, 5, 4, 255, 3, 2, 1, 255], [1, 2, 3, 255, 4, 5, 6, 255], [3, 2, 1, 255, 6, 5, 4, 254]] {
        assert!(rows.compare(&mapped, &bad).is_err());
    }
    assert!(rows.compare(&mapped, &[0; 7]).is_err());
    assert!(rows.compare(&mapped, &[0; 9]).is_err());
    for at in [0, rows.bytes() - 1, 2 * rows.pitch + 3] {
        let byte = mapped.get_mut(at).ok_or("mutation")?;
        let old = *byte;
        *byte = 0;
        assert!(rows.compare(&mapped, &good).is_err());
        *mapped.get_mut(at).ok_or("restore")? = old;
    }
    Ok(())
}

#[cfg(feature = "native-viewport")]
mod native {
    use super::*;
    use gpui::{
        AtlasKey, AtlasState, AtlasTextureId, Bounds, HeadlessAtlasBackend, ImageId, Pixels, RenderImage,
        RenderImageParams, point, px, size,
    };
    use menrva_core::{CanvasSession, ThumbnailImage};
    use menrva_engine::profile::Profile;
    use menrva_gpu::{Gpu, wgpu};
    use menrva_gpui_experiment::{
        frame_publisher::{FramePublisher, PublishError},
        native_viewport::{NativeViewport, SessionSource, SourceError, ViewError},
        staging::{StageError, StagingPool},
        viewport::{Completion, Extent, GeometryError, TargetLimits},
    };
    use std::{
        sync::{Arc, mpsc},
        time::{Duration, Instant},
    };

    type Frames = FramePublisher<CanvasSession, RenderImage>;
    const LIMITS: TargetLimits = TargetLimits { max_edge: 256, max_bytes: 256 * 256 * 4 };

    fn detail(e: impl std::fmt::Debug) -> String {
        format!("{e:?}")
    }

    fn bounds(width: u32) -> Bounds<Pixels> {
        Bounds::new(point(px(0.), px(0.)), size(px(width as f32), px(H as f32)))
    }

    fn backing(session: &CanvasSession, expected: &[u8]) -> Check {
        assert_eq!(expected.len(), BYTES);
        for (name, snapshot) in [("canvas", session.copy_canvas()), ("layer", session.copy_layer())] {
            let image = snapshot.ok_or_else(|| format!("missing {name}"))?;
            assert_eq!((image.width, image.height), (W, H));
            assert_eq!(image.rgba.len(), BYTES);
            if let Some(i) = image.rgba.iter().zip(expected).position(|(a, b)| a != b) {
                return Err(format!("{name} mismatch at byte {i}"));
            }
        }
        Ok(())
    }

    fn independent_display(
        gpu: &Gpu,
        session: &CanvasSession,
        started: Instant,
        extent: Extent,
        staged: &[u8],
    ) -> Check {
        let Extent { width, height } = extent;
        let rows = Rows::new(width, height)?;
        let extent = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("independent display target"),
            size: extent,
            format,
            dimension: wgpu::TextureDimension::D2,
            mip_level_count: 1,
            sample_count: 1,
            usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let prior = session.frames_drawn();
        session.draw(&target.create_view(&Default::default()), format, (width, height), Profile::Srgb, started);
        assert_eq!(prior.checked_add(1), Some(session.frames_drawn()));
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("guarded independent copy"),
            size: rows.bytes() as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        gpu.queue.write_buffer(&buffer, 0, &vec![GUARD; rows.bytes()]);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: rows.pitch as u64,
                    bytes_per_row: Some(rows.pitch as u32),
                    rows_per_image: Some(height),
                },
            },
            extent,
        );
        gpu.submit_proved(encoder).map_err(detail)?;
        let (tx, rx) = mpsc::sync_channel(1);
        buffer.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = tx.send(r);
        });
        gpu.wait().map_err(detail)?;
        rx.recv_timeout(Duration::from_secs(10)).map_err(detail)?.map_err(detail)?;
        let result = rows.compare(&buffer.get_mapped_range(..).map_err(detail)?, staged);
        buffer.unmap();
        result
    }

    // GPUI's own CPU atlas tracks image/index keys and logical texture
    // bytes. It never uploads a texture. Window eviction is a separate gate.
    #[derive(Default)]
    struct AtlasProbe {
        atlas: AtlasState<HeadlessAtlasBackend>,
        previous: Option<(ImageId, AtlasTextureId)>,
        seen: std::collections::HashSet<ImageId>,
    }

    fn key(image_id: ImageId, frame_index: usize) -> AtlasKey {
        RenderImageParams { image_id, frame_index }.into()
    }

    impl AtlasProbe {
        fn retire(&mut self) -> Check {
            if let Some((id, texture)) = self.previous.take() {
                let old = key(id, 0);
                self.atlas.remove(&old);
                assert_eq!(self.atlas.texture_bytes(texture), 0);
                assert!(!self.atlas.contains(&old));
                assert!(self.atlas.get_or_insert_with(old, &mut || Ok(None)).map_err(detail)?.is_none());
            }
            Ok(())
        }

        fn observe(&mut self, image: &RenderImage) -> Check {
            assert!(self.seen.insert(image.id), "reused image ID on a new revision");
            assert_eq!(image.frame_count(), 1);
            assert!(image.as_bytes(1).is_none());
            let bytes = image.as_bytes(0).ok_or("missing frame zero")?;
            let now = key(image.id, 0);
            assert!(!self.atlas.contains(&now));
            let tile = self
                .atlas
                .get_or_insert_with(now.clone(), &mut || Ok(Some((image.size(0), std::borrow::Cow::Borrowed(bytes)))))
                .map_err(detail)?
                .ok_or("missing tile")?;
            assert_eq!(self.atlas.texture_bytes(tile.texture_id), bytes.len());
            // A hit may bypass the builder. An absent frame must never alias zero.
            assert!(self.atlas.get_or_insert_with(key(image.id, 1), &mut || Ok(None)).map_err(detail)?.is_none());
            self.retire()?;
            let hit =
                self.atlas.get_or_insert_with(now, &mut || Ok(None)).map_err(detail)?.ok_or("current tile lost")?;
            assert_eq!(hit.texture_id, tile.texture_id);
            self.previous = Some((image.id, tile.texture_id));
            Ok(())
        }
    }

    fn transfer(v: Vec<u8>, e: Extent) -> Check<RenderImage> {
        assert_eq!(v.len(), (e.width * e.height * 4) as usize);
        assert_eq!(v.capacity(), v.len());
        let ptr = v.as_ptr();
        let buffer = image::RgbaImage::from_raw(e.width, e.height, v).ok_or("invalid BGRA shape")?;
        let display = RenderImage::new(vec![image::Frame::new(buffer)]);
        assert_eq!(display.as_bytes(0).ok_or("missing BGRA")?.as_ptr(), ptr);
        Ok(display)
    }

    #[test]
    fn gpui_headless_keys_separate_revisions_and_frame_indices() -> Check {
        let mut keys = AtlasProbe::default();
        for (width, bgra) in [(1, [0, 0, 255, 255]), (1, [255, 0, 0, 255]), (3, [0, 0, 255, 255])] {
            let image = transfer(bgra.repeat(width), Extent { width: width as u32, height: 1 })?;
            assert_eq!(image.as_bytes(0), Some(bgra.repeat(width).as_slice()));
            keys.observe(&image)?;
        }
        assert_eq!(keys.seen.len(), 3);
        keys.retire()
    }

    fn frame(
        frames: &mut Frames,
        atlas: &mut AtlasProbe,
        source: &mut SessionSource,
        session: &CanvasSession,
        gpu: &Gpu,
        started: Instant,
    ) -> Check<Vec<u8>> {
        let extent = frames.geometry().ok_or("missing geometry")?.extent();
        frames.request_redraw();
        let task = frames.begin().map_err(detail)?.ok_or("no task")?;
        let ticket = task.ticket();
        let answer = task.run(source);
        let accepted = frames
            .publish(answer, |v, e| {
                assert_eq!(extent, e);
                transfer(v, e)
            })
            .map_err(detail)?;
        assert_eq!(accepted, Completion::Accepted);
        assert!(frames.acknowledged().is_none());
        let mut snapshot = Vec::new();
        frames
            .paint(|image| {
                atlas.observe(image)?;
                let bytes = image.as_bytes(0).ok_or("no BGRA frame")?;
                independent_display(gpu, session, started, extent, bytes)?;
                snapshot.extend_from_slice(bytes);
                Ok::<_, String>(())
            })?
            .ok_or("no presentation")?;
        assert_eq!(frames.acknowledged(), Some(ticket));
        Ok(snapshot)
    }

    fn history(
        frames: &mut Frames,
        atlas: &mut AtlasProbe,
        source: &mut SessionSource,
        session: &CanvasSession,
        gpu: &Gpu,
        started: Instant,
    ) -> Check {
        // The first real task calls show_in on the session bound by use_gpu.
        // prepare_offscreen is export-only and must not initialize an editor.
        let fresh = frame(frames, atlas, source, session, gpu, started)?;
        assert!(session.canvas_made());
        session.fit_view();
        let straight = art();
        let expected = premultiplied(&straight);
        let blank = vec![0u8; BYTES];
        assert!(session.set_background_visible(false));
        session.insert_image(ThumbnailImage { width: W, height: H, rgba: straight }, false).ok_or("insert failed")?;
        backing(session, &expected)?;
        let initial = frame(frames, atlas, source, session, gpu, started)?;
        assert_ne!(fresh, initial);
        for (x, y, bgra) in [
            (6, 6, [0, 0, 255, 255]),
            (58, 6, [0, 255, 0, 255]),
            (6, 30, [255, 0, 0, 255]),
            (58, 30, [0, 255, 255, 255]),
        ] {
            let i = (y * W as usize + x) * 4;
            assert_eq!(initial.get(i..i + 4), Some(bgra.as_slice()), "orientation at ({x},{y})");
        }
        session.clear_layer();
        backing(session, &blank)?;
        let cleared = frame(frames, atlas, source, session, gpu, started)?;
        assert_ne!(initial, cleared);
        // Names are optional and localized. The pixels prove which step moved.
        drop(session.undo());
        backing(session, &expected)?;
        assert_eq!(frame(frames, atlas, source, session, gpu, started)?, initial);
        drop(session.redo());
        backing(session, &blank)?;
        assert_eq!(frame(frames, atlas, source, session, gpu, started)?, cleared);
        drop(session.undo());
        backing(session, &expected)?;
        Ok(())
    }

    fn lifecycle(
        view: &mut NativeViewport,
        first: &mut SessionSource,
        second: &mut SessionSource,
        session: &CanvasSession,
        other: &CanvasSession,
        pool: &StagingPool,
    ) -> Check {
        // One current image from the history check occupies half the shared
        // budget. Another 66x37 frame would exceed it by 148 bytes.
        view.attach(Some(second.binding())).map_err(detail)?;
        view.resize(bounds(W + 1), 1.).map_err(detail)?.ok_or("larger view")?;
        let count = other.frames_drawn();
        let job = view.begin().map_err(detail)?.ok_or("pressure")?;
        assert!(matches!(
            view.publish(job.run(second)),
            Err(ViewError::Source(SourceError::Staging(StageError::BudgetExhausted)))
        ));
        assert_eq!(other.frames_drawn(), count);
        assert_eq!(pool.in_use().bytes, BYTES);

        view.attach(Some(first.binding())).map_err(detail)?;
        view.resize(bounds(W), 1.).map_err(detail)?.ok_or("first view")?;
        let late = view.begin().map_err(detail)?.ok_or("resize task")?.run(first);
        assert_eq!(pool.in_use().bytes, 2 * BYTES);
        let moved = Bounds::new(point(px(1.), px(1.)), size(px(43.), px(24.5)));
        let changed = view.resize(moved, 1.5).map_err(detail)?.ok_or("DPI view")?;
        // Ties round toward zero at 1.5. Right and bottom land at 66,38.
        assert_eq!(changed.extent(), Extent { width: W, height: H });
        assert_eq!(changed.display_scale(), 1.5);
        assert_eq!(changed.hit(2. / 3., 2. / 3.), Some((0., 0.)));
        assert_eq!(changed.hit(45., 26.), None);
        assert!(view.begin().map_err(detail)?.is_none());
        assert_eq!(view.publish(late).map_err(detail)?, Completion::Stale);
        assert_eq!(pool.in_use().bytes, BYTES);

        let old = view.begin().map_err(detail)?.ok_or("switch task")?.run(first);
        view.attach(Some(second.binding())).map_err(detail)?;
        assert!(view.begin().map_err(detail)?.is_none());
        view.resize(bounds(W), 1.).map_err(detail)?.ok_or("replacement view")?;
        assert!(view.begin().map_err(detail)?.is_none());
        assert_eq!(view.publish(old).map_err(detail)?, Completion::Stale);
        let count = session.frames_drawn();
        let wrong = view.begin().map_err(detail)?.ok_or("wrong owner")?.run(first);
        assert!(matches!(view.publish(wrong), Err(ViewError::Source(SourceError::WrongOwner))));
        assert_eq!(session.frames_drawn(), count);

        view.request_redraw();
        let current = view.begin().map_err(detail)?.ok_or("replacement")?;
        for _ in 0..64 {
            view.request_redraw();
        }
        assert_eq!(view.publish(current.run(second)).map_err(detail)?, Completion::Accepted);
        assert_eq!(pool.in_use().bytes, 2 * BYTES);
        // Published does not mean a window painted it.
        assert!(view.acknowledged().is_none());
        assert!(view.resize(bounds(0), 1.).map_err(detail)?.is_none());
        assert!(view.begin().map_err(detail)?.is_none());
        assert_eq!(pool.in_use().bytes, BYTES);
        assert!(matches!(view.resize(bounds(257), 1.), Err(ViewError::Geometry(GeometryError::TooLarge))));
        assert!(matches!(view.resize(bounds(65), f32::NAN), Err(ViewError::Geometry(GeometryError::Invalid))));
        assert!(view.begin().map_err(detail)?.is_none());
        view.attach(None).map_err(detail)?;
        assert!(matches!(view.begin(), Err(ViewError::Detached)));
        Ok(())
    }

    #[test]
    #[ignore = "requires the real Menrva headless device, core and GPUI graph"]
    fn session_history_display_and_late_frames() -> Check {
        let gpu = Gpu::headless().map_err(detail)?;
        let info = gpu.adapter.get_info();
        eprintln!("adapter {:?} {:?} {}", info.backend, info.device_type, info.name);
        let errors = gpu.errors();
        let pool = StagingPool::new(2, 2 * BYTES);
        let started = Instant::now();
        let session = CanvasSession::new(W, H);
        let mut source = SessionSource::bind_unshown(Arc::clone(&session), gpu.clone(), LIMITS, pool.clone(), started)
            .map_err(detail)?;
        assert!(matches!(
            SessionSource::bind_unshown(Arc::clone(&session), gpu.clone(), LIMITS, pool.clone(), started),
            Err(SourceError::SessionAlreadyBound)
        ));
        let mut view = NativeViewport::new().map_err(detail)?;
        view.attach(Some(source.binding())).map_err(detail)?;
        let mut frames = Frames::new().map_err(detail)?;
        frames.attach(Some(Arc::clone(&session))).map_err(detail)?;
        let initial = view.resize(bounds(W), 1.).map_err(detail)?.ok_or("initial layout")?;
        frames.set_geometry(Some(initial)).map_err(detail)?;

        let count = session.frames_drawn();
        let task = frames.begin().map_err(detail)?.ok_or("cancel")?;
        let cancelled = frames.publish(task.cancel("pre-dispatch"), transfer);
        assert_eq!(cancelled, Err(PublishError::Producer("pre-dispatch")));
        assert_eq!(session.frames_drawn(), count);
        assert_eq!(pool.in_use().bytes, 0);

        let mut atlas = AtlasProbe::default();
        history(&mut frames, &mut atlas, &mut source, &session, &gpu, started)?;
        for width in [63, 64, 65] {
            let g = view.resize(bounds(width), 1.).map_err(detail)?.ok_or("aligned layout")?;
            frames.set_geometry(Some(g)).map_err(detail)?;
            let bytes = frame(&mut frames, &mut atlas, &mut source, &session, &gpu, started)?;
            assert_eq!(bytes.len(), (width * H * 4) as usize);
            assert_eq!(pool.in_use().bytes, bytes.len());
        }

        let other = CanvasSession::new(W, H);
        let mut second = SessionSource::bind_unshown(Arc::clone(&other), gpu.clone(), LIMITS, pool.clone(), started)
            .map_err(detail)?;
        lifecycle(&mut view, &mut source, &mut second, &session, &other, &pool)?;
        assert_eq!(atlas.seen.len(), 8);
        frames.request_redraw();
        let late = frames.begin().map_err(detail)?.ok_or("pending detach")?.run(&mut source);
        assert_eq!(pool.in_use().frames, 2);
        frames.attach(None).map_err(detail)?;
        atlas.retire()?;
        let mut converted = false;
        assert_eq!(
            frames
                .publish(late, |v, e| {
                    converted = true;
                    transfer(v, e)
                })
                .map_err(detail)?,
            Completion::Stale
        );
        assert!(!converted);
        assert!(frames.paint(|image| atlas.observe(image))?.is_none());
        assert_eq!(atlas.seen.len(), 8);
        assert_eq!(pool.in_use().frames, 0);
        assert_eq!(pool.in_use().bytes, 0);
        backing(session.as_ref(), &premultiplied(&art()))?;
        gpu.wait().map_err(detail)?;
        assert_eq!(gpu.errors(), errors);
        assert!(!gpu.is_lost());
        Ok(())
    }
}
