//! A bound belongs to one allocation. Removing the entry drops the bound, even when the
//! texture goes to the spare pool or the same layer ID comes straight back. Only a new layer
//! cleared by the canvas can start with a bound. No lookup by layer version or blank flag.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{ClearedTogether, IRect, LAYER_FORMAT, LayerGpu, LayerId, texture_among};
use crate::StaleTextures;

struct Resident {
    layer: LayerGpu,
    // Outside this union all four channels are zero while known. Never shrink it.
    written: IRect,
    // Even a shared reference can yield a cloned view for a later GPU write. Such a
    // borrow permanently revokes the bound. Updating or using it requires exclusive
    // canvas access during rendering, so no concurrent borrow can race a draw.
    known: AtomicBool,
}

impl Resident {
    fn untracked(&self) -> &LayerGpu {
        self.known.store(false, Ordering::Relaxed);
        &self.layer
    }
}

/// Keep the map private. By default all existing and future operations lose the bound
/// before they can access either handle, including copies whose completion is uncertain.
#[derive(Default)]
pub(super) struct Layers(HashMap<LayerId, Resident>);

impl Layers {
    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn keys(&self) -> impl Iterator<Item = &LayerId> {
        self.0.keys()
    }

    pub(super) fn contains_key(&self, id: &LayerId) -> bool {
        self.0.contains_key(id)
    }

    pub(super) fn get(&self, id: &LayerId) -> Option<&LayerGpu> {
        self.0.get(id).map(Resident::untracked)
    }

    pub(super) fn values(&self) -> impl Iterator<Item = &LayerGpu> {
        self.0.values().map(Resident::untracked)
    }

    pub(super) fn remove(&mut self, id: &LayerId) -> Option<LayerGpu> {
        self.0.remove(id).map(|r| r.layer)
    }

    /// Uploads, restores, swaps and spares may have contents or outstanding aliases.
    pub(super) fn insert(&mut self, id: LayerId, layer: LayerGpu) {
        self.0.insert(id, Resident { layer, written: IRect::EMPTY, known: AtomicBool::new(false) });
    }

    /// The clears are submitted before the layer's first use by sync_layers. Require the
    /// explicit clear path and the expected allocation. No imported handle can enter here.
    pub(super) fn allocate(&mut self, id: LayerId, clears: &ClearedTogether<'_>, width: u32, height: u32) {
        let texture = texture_among(clears, "layer", width, height, LAYER_FORMAT);
        let view = texture.create_view(&Default::default());
        let known = clears.gpu().stale_textures() == StaleTextures::Cleared
            && texture.width() == width
            && texture.height() == height;
        self.0.insert(
            id,
            Resident { layer: LayerGpu { texture, view }, written: IRect::EMPTY, known: AtomicBool::new(known) },
        );
    }

    /// Internal sampled bindings and copy sources only. Never export this handle.
    pub(super) fn source(&self, id: &LayerId) -> Option<&LayerGpu> {
        self.0.get(id).map(|r| &r.layer)
    }

    /// Record the actual scissor before the load-preserving commit. Even a refused
    /// submission can only leave the union too large. Never re-enable a lost bound.
    pub(super) fn commit_pass<'e>(
        &mut self,
        encoder: &'e mut wgpu::CommandEncoder,
        id: &LayerId,
        rect: IRect,
    ) -> Option<wgpu::RenderPass<'e>> {
        let r = self.0.get_mut(id)?;
        if *r.known.get_mut() {
            r.written = r.written.union(rect);
        }
        let mut pass = super::render_pass(encoder, "commit", &r.layer.view, wgpu::LoadOp::Load);
        super::scissor(&mut pass, rect);
        Some(pass)
    }

    /// Return the view and its bound together, from this resident entry only.
    pub(super) fn bounded(&self, id: &LayerId) -> Option<(&wgpu::TextureView, IRect)> {
        let r = self.0.get(id)?;
        r.known.load(Ordering::Relaxed).then_some((&r.layer.view, r.written))
    }
}

#[cfg(test)]
thread_local! {
    pub(super) static FADE_PARTS: std::cell::Cell<Vec<IRect>> = const { std::cell::Cell::new(Vec::new()) };
}

#[cfg(test)]
mod tests {
    use crate::canvas::{TEXTURE_SIZE, copy_at, extent, read_texture};
    use crate::{
        Canvas, CanvasPaper, FillPreview, Gpu, StaleTextures, StrokeStyle, StrokeTool, work_said::passes_begun,
    };
    use menrva_engine::document::{BlendMode, Document};
    use menrva_engine::geom::{IRect, Vec2};
    use menrva_engine::stroke::Stamp;

    const W: u32 = 127;
    const H: u32 = 89;

    fn device() -> Option<Gpu> {
        let required = std::env::var_os("PROCRAFT_REQUIRE_SOFTWARE_VULKAN").is_some();
        let gpu = match Gpu::headless() {
            Ok(gpu) => gpu,
            Err(e) => {
                assert!(!required, "software Vulkan unavailable: {e}");
                eprintln!("skipped: no headless GPU: {e}");
                return None;
            }
        };
        if required {
            let info = gpu.adapter.get_info();
            assert_eq!(info.backend, wgpu::Backend::Vulkan);
            assert_eq!(info.device_type, wgpu::DeviceType::Cpu);
            assert_eq!(gpu.stale_textures(), StaleTextures::Cleared);
        }
        if gpu.stale_textures() != StaleTextures::Cleared {
            eprintln!("skipped: resident bounds require explicit clears");
            return None;
        }
        Some(gpu)
    }

    fn picture(gpu: &Gpu) -> (Canvas, Document) {
        let mut doc = Document::new(W, H);
        doc.background = [0.0; 3];
        let mut canvas = Canvas::new(gpu, &doc).unwrap();
        doc.add_layer();
        canvas.set_dim_others(0.7);
        canvas.render(gpu, &mut doc, None);
        assert_eq!(bounds(&canvas, &doc), Some(IRect::EMPTY));
        (canvas, doc)
    }

    fn bounds(c: &Canvas, d: &Document) -> Option<IRect> {
        c.layers.bounded(&d.current()).map(|(_, r)| r)
    }

    fn overlay(c: &Canvas, d: &Document, rect: IRect) -> Option<IRect> {
        c.trace_overlay(d, d.layer(d.current()).unwrap(), rect, c.background_uniform(d).solid).map(|o| o.rect)
    }

    fn stroke(gpu: &Gpu, c: &mut Canvas, d: &mut Document, x: f32, y: f32) {
        c.begin_stroke(d.current(), StrokeStyle::new(StrokeTool::Paint, [0.1, 0.8, 0.3], 0.75));
        c.add_stamps(&[Stamp::round(Vec2::new(x, y), 4.0, 1.0)]);
        c.render(gpu, d, None);
        assert!(overlay(c, d, c.full()).is_none());
        c.end_stroke();
        c.render(gpu, d, None);
    }

    fn trace(gpu: &Gpu, c: &Canvas) -> Vec<u8> {
        read_texture(gpu, &c.trace.as_ref().unwrap().texture, W, H).unwrap()
    }

    fn redraw(gpu: &Gpu, c: &mut Canvas, d: &mut Document) -> (Vec<u8>, Vec<u8>, u64) {
        c.invalidate();
        let before = passes_begun();
        c.render(gpu, d, None);
        let count = passes_begun() - before;
        (trace(gpu, c), c.read_composite(gpu).unwrap(), count)
    }

    #[test]
    fn native_resident_union_matches_full_stack_after_each_stroke() {
        let Some(gpu) = device() else { return };
        let (mut c, mut d) = picture(&gpu);
        let id = d.current();
        let full = c.full();
        let paper = CanvasPaper {
            tile: vec![255; TEXTURE_SIZE * TEXTURE_SIZE],
            strength: 0.0,
            scale: 1.0,
            depth: 0.0,
            tooth: 0.0,
            colour: None,
        };
        let mut last = IRect::EMPTY;
        for (x, y) in [(24.0, 29.0), (95.0, 57.0), (0.5, 6.0)] {
            stroke(&gpu, &mut c, &mut d, x, y);
            let area = bounds(&c, &d).unwrap();
            assert_eq!(area, last.union(c.last_stroke().unwrap().0.intersect(full)));
            assert_eq!(overlay(&c, &d, full), Some(area));
            assert!(!area.is_empty() && area.area() < full.area());
            let pixels = c.read_layer(&gpu, id).unwrap();
            let mut painted = 0;
            assert_eq!(pixels.len(), (W * H * 4) as usize);
            for (i, &pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
                if pixel != [0; 4] {
                    let (x, y) = ((i % W as usize) as i32, (i / W as usize) as i32);
                    assert!(x >= area.x0 && x < area.x1 && y >= area.y0 && y < area.y1);
                    painted += 1;
                }
            }
            assert!(painted > 0);
            eprintln!("resident writes {area:?}, {painted} nonzero pixels, full {}", full.area());
            last = area;
            for (visible, colour, opacity, dim) in
                [(true, [1.0; 3], 1.0, 0.7), (true, [0.0, 1.0, 0.0], 0.53, 0.4), (false, [0.5; 3], 0.17, 1.0)]
            {
                d.background_visible = visible;
                d.background = colour;
                assert!(d.set_opacity(id, opacity));
                c.set_dim_others(dim);
                // Flat paper forces a separate full layer pass without changing any channel.
                c.set_paper(&gpu, Some(&paper));
                assert!(overlay(&c, &d, full).is_none());
                let (reference, original, passes) = redraw(&gpu, &mut c, &mut d);
                c.set_paper(&gpu, None);
                let (actual, composite, fewer) = redraw(&gpu, &mut c, &mut d);
                assert!(actual == reference && composite == original);
                assert_eq!(fewer + 1, passes);
            }
        }
        assert!(overlay(&c, &d, IRect::new(1, 2, 10, 20)).is_none());
        d.background_visible = true;
        assert!(overlay(&c, &d, full).is_none());
        d.background = [1.0; 3];
        c.set_resident_budget(64 << 20);
        assert!(overlay(&c, &d, full).is_none());
        c.set_resident_budget(0);
        assert!(overlay(&c, &d, full).is_some());
        c.set_fill_preview(Some(FillPreview { layer: id, colour: [0.0; 3], alpha_lock: false }));
        assert!(overlay(&c, &d, full).is_none());
        c.set_fill_preview(None);
        assert!(d.set_clipped(id, true));
        assert!(overlay(&c, &d, full).is_none());
        assert!(d.set_clipped(id, false));
        assert!(d.set_blend(id, BlendMode::Multiply));
        assert!(overlay(&c, &d, full).is_none());
        assert!(d.set_blend(id, BlendMode::Normal));
        let mut grouped = d.clone();
        grouped.group_chosen().unwrap();
        assert!(overlay(&c, &grouped, full).is_none());
        d.add_mask(id).unwrap();
        d.set_current(id);
        assert!(overlay(&c, &d, full).is_none());
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_blank_marker_and_recycled_textures_cannot_establish_bounds() {
        let Some(gpu) = device() else { return };
        let (mut c, mut d) = picture(&gpu);
        let id = d.current();
        stroke(&gpu, &mut c, &mut d, 25.0, 33.0);
        let (before, saved, fast) = redraw(&gpu, &mut c, &mut d);
        let pixels = c.read_layer(&gpu, id).unwrap();
        assert!(pixels.iter().any(|&b| b != 0));
        // This API is intended for a new layer. On an existing one the empty
        // upload writes no pixels but can mark a nonempty layer blank.
        c.upload_layer_painted(&gpu, id, &vec![0; pixels.len()], None).unwrap();
        eprintln!(
            "empty upload: blank={}, nonzero bytes={}",
            c.layer_is_blank(id),
            pixels.iter().filter(|&&b| b != 0).count()
        );
        assert!(bounds(&c, &d).is_none());
        assert!(c.read_layer(&gpu, id).unwrap() == pixels);
        let (after, composite, original) = redraw(&gpu, &mut c, &mut d);
        assert!(before == after && composite == saved);
        assert_eq!(fast + 1, original);

        // Recycle the same allocation under the same ID while an alias survives.
        let alias = c.layer_view(id).unwrap().texture().clone();
        let prior = c.layers.remove(&id).unwrap();
        c.keep_spare(prior.texture);
        c.sync_layers(&gpu, &d);
        assert!(bounds(&c, &d).is_none());
        assert_eq!(c.layers.source(&id).unwrap().texture, alias);
        stroke(&gpu, &mut c, &mut d, 61.0, 31.0);
        assert!(bounds(&c, &d).is_none());
        // A fresh allocation under that same ID starts its own lifetime.
        c.layers.remove(&id);
        c.sync_layers(&gpu, &d);
        assert_ne!(c.layers.source(&id).unwrap().texture, alias);
        assert_eq!(bounds(&c, &d), Some(IRect::EMPTY));
        stroke(&gpu, &mut c, &mut d, 61.0, 31.0);
        let area = bounds(&c, &d).unwrap();
        gpu.write_texture(
            copy_at(&alias, 0, 0),
            &[255; 4],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: None },
            extent(1, 1),
        );
        assert_eq!(&redraw(&gpu, &mut c, &mut d).0[..4], &[0, 0, 0, 255]);
        assert_eq!(bounds(&c, &d), Some(area));
        // A valid texture copy can carry RGB at zero alpha. An alpha-only box
        // would miss the green channel when the current layer blends over black.
        c.set_dim_others(1.0);
        gpu.write_texture(
            copy_at(&alias, 0, 0),
            &[0, 83, 0, 0],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: None },
            extent(1, 1),
        );
        assert!(c.copy_to_layer(&gpu, id, &alias));
        assert!(bounds(&c, &d).is_none());
        assert_eq!(&redraw(&gpu, &mut c, &mut d).0[..4], &[0, 83, 0, 255]);
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_untracked_writes_and_escaped_handles_revoke_the_bound() {
        let Some(gpu) = device() else { return };
        let mut red = Document::new(W, H);
        red.background = [1.0, 0.0, 0.0];
        let mut donor = Canvas::new(&gpu, &red).unwrap();
        donor.render(&gpu, &mut red, None);
        let source = &donor.composite_texture().clone();
        let expected = [255, 0, 0, 255].repeat((W * H) as usize);
        let (mut c, mut d) = picture(&gpu);
        let id = d.current();
        assert!(c.copy_to_layer(&gpu, id, source));
        assert!(bounds(&c, &d).is_none());
        assert!(redraw(&gpu, &mut c, &mut d).0 == expected);
        stroke(&gpu, &mut c, &mut d, 64.0, 48.0);
        assert!(bounds(&c, &d).is_none());
        assert_ne!(&trace(&gpu, &c)[..4], &[0; 4]);
        assert!(c.copy_to_layer(&gpu, id, source));
        assert!(redraw(&gpu, &mut c, &mut d).0 == expected);
        drop(c);
        drop(donor);
        #[derive(Debug, Clone, Copy)]
        enum Write {
            Scratch,
            Put,
            Undo,
            Restore,
            View,
            ReadView,
            Inventory,
        }
        use Write::{Inventory, Put, ReadView, Restore, Scratch, Undo, View};
        for kind in [Scratch, Put, Undo, Restore, View, ReadView, Inventory] {
            let (mut c, mut d) = picture(&gpu);
            let id = d.current();
            stroke(&gpu, &mut c, &mut d, 64.0, 48.0);
            assert!(overlay(&c, &d, c.full()).is_some());
            match kind {
                Scratch => assert!(c.copy_to_layer(&gpu, id, source)),
                Put => c.put_layer(id, expected.clone()),
                Undo => c.undo(),
                Restore => {
                    c.park_pixels(id, &expected).unwrap();
                    assert!(bounds(&c, &d).is_none());
                    assert!(c.restore(&gpu, id));
                }
                View | ReadView | Inventory => {
                    let alias = match kind {
                        View => c.layer_view(id).unwrap().texture().clone(),
                        ReadView => c.layer_to_read(&gpu, &mut d, id).unwrap().texture().clone(),
                        _ => {
                            let all = c.textures();
                            assert!(bounds(&c, &d).is_none());
                            let target = c.layer_view(id).unwrap().texture();
                            all.into_iter().find(|t| t == target).unwrap()
                        }
                    };
                    assert!(bounds(&c, &d).is_none());
                    // A later edit must not re-enable the bound while the alias survives.
                    stroke(&gpu, &mut c, &mut d, 78.0, 52.0);
                    assert!(bounds(&c, &d).is_none());
                    gpu.write_texture(
                        copy_at(&alias, 0, 0),
                        &[0, 83, 0, 0],
                        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: None },
                        extent(1, 1),
                    );
                }
            }
            c.set_dim_others(1.0);
            let (shown, _, _) = redraw(&gpu, &mut c, &mut d);
            assert!(bounds(&c, &d).is_none() && overlay(&c, &d, c.full()).is_none(), "case {kind:?}");
            match kind {
                Undo => {
                    assert!(shown.as_chunks::<4>().0.iter().all(|&p| p == [0, 0, 0, 255]));
                    c.redo();
                    assert!(redraw(&gpu, &mut c, &mut d).0 != shown);
                    assert!(bounds(&c, &d).is_none());
                }
                View | ReadView | Inventory => assert_eq!(&shown[..4], &[0, 83, 0, 255]),
                _ => assert!(shown == expected),
            }
        }
        assert_eq!(gpu.errors(), 0);
    }
    #[test]
    fn native_endpoint_background_is_the_identity_for_the_fade() {
        use crate::canvas::{LAYER_FORMAT, LayerUniform, UniformData, render_pass, scissor, texture};
        let Some(gpu) = device() else { return };
        let d = Document::new(64, 1);
        let c = Canvas::new(&gpu, &d).unwrap();
        let source = texture(&gpu, "solid source", 64, 1, LAYER_FORMAT);
        let view = source.create_view(&Default::default());
        let target = texture(&gpu, "faded source", 64, 1, LAYER_FORMAT);
        let dst = target.create_view(&Default::default());
        let b = &c.stroke_view;
        let bind = c.quad_masked(&gpu, [&view, b, b, b], b, b);
        let mut dims: Vec<f32> = (1u16..=255).map(|n| f32::from(n) / 255.0).collect();
        dims.extend([0.7, 0.125, 0.25, 0.5, 0.75, 0.9, f32::EPSILON, 1.0 - f32::EPSILON]);
        for code in 0u8..9 {
            let byte = |mask: u8| if code & mask != 0 { 255u8 } else { 0u8 };
            let rgba = if code == 8 { [0; 4] } else { [byte(1), byte(2), byte(4), 255] };
            let [r, g, b, a] = rgba.map(|v| f64::from(v) / 255.0);
            let clear = wgpu::Color { r, g, b, a };
            for batch in dims.chunks(64) {
                let mut data = UniformData::default();
                let mut encoder = gpu.device.create_command_encoder(&Default::default());
                drop(render_pass(&mut encoder, "solid", &view, wgpu::LoadOp::Clear(clear)));
                {
                    let mut pass = render_pass(&mut encoder, "fade", &dst, wgpu::LoadOp::Clear(clear));
                    pass.set_pipeline(&c.pipelines.trace_fade);
                    pass.set_bind_group(0, &bind, &[]);
                    for (x, dim) in (0i32..).zip(batch) {
                        let uniform = LayerUniform { opacity: 1.0 - dim, ..Default::default() };
                        scissor(&mut pass, IRect::new(x, 0, x + 1, 1));
                        pass.set_bind_group(1, &c.uniform_bind, &[data.push(&uniform)]);
                        pass.draw(0..3, 0..1);
                    }
                }
                c.write_uniforms(&gpu, &data);
                gpu.queue.submit([encoder.finish()]);
                let result = read_texture(&gpu, &target, 64, 1).unwrap();
                for (&actual, dim) in result.as_chunks::<4>().0.iter().zip(batch) {
                    assert_eq!(actual, rgba, "dim={dim}");
                }
            }
        }
        eprintln!("endpoint fade checks {}", dims.len() * 9);
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_fade_needs_a_fresh_full_composite_and_all_sources() {
        use menrva_engine::document::LayerFilter;
        let Some(gpu) = device() else { return };
        let (mut c, mut d) = picture(&gpu);
        let under = d.layers()[0].id;
        let current = d.current();
        stroke(&gpu, &mut c, &mut d, 64.0, 48.0);
        let eligible = |c: &Canvas, d: &Document| {
            let l = d.layer(d.current())?;
            let o = c.trace_overlay(d, l, c.full(), c.background_uniform(d).solid)?;
            c.trace_fade_parts(d, o, true)
        };
        assert!(eligible(&c, &d).is_some());
        assert!(eligible(&c, &d.resized(W + 1, H)).is_none());
        let mut other = d.clone();
        other.set_blend(under, BlendMode::Multiply);
        assert!(eligible(&c, &other).is_none());
        other = d.clone();
        other.set_visible(under, false);
        assert!(eligible(&c, &other).is_none());
        other = d.clone();
        other.add_filter_layer(LayerFilter::new("test", []), "filter");
        other.set_current(current);
        assert!(eligible(&c, &other).is_none());
        other = d.clone();
        other.add_mask(under).unwrap();
        other.set_current(current);
        assert!(eligible(&c, &other).is_none());
        c.set_cache_composites(true);
        assert!(eligible(&c, &d).is_none());
        c.set_cache_composites(false);
        super::FADE_PARTS.take();
        redraw(&gpu, &mut c, &mut d);
        assert!(!super::FADE_PARTS.take().is_empty());
        // Only the trace changes, then two dirty corners span the canvas.
        // Neither rebuilds the source texel in the opposite corner.
        let x = W - 1;
        let at = x as usize * 4;
        let alias = c.composite_view().texture().clone();
        gpu.write_texture(
            copy_at(&alias, x as i32, 0),
            &[255, 0, 0, 255],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: None },
            extent(1, 1),
        );
        c.set_dim_others(0.8);
        c.render(&gpu, &mut d, None);
        assert!(super::FADE_PARTS.take().is_empty());
        assert_eq!(&trace(&gpu, &c)[at..at + 4], &[51, 0, 0, 255]);
        c.dirty = IRect::new(0, 0, 2, 2);
        c.parted = vec![IRect::new(W as i32 - 2, H as i32 - 2, W as i32, H as i32)];
        c.render(&gpu, &mut d, None);
        assert_eq!(c.last_parts.len(), 2);
        assert!(super::FADE_PARTS.take().is_empty());
        assert_eq!(&trace(&gpu, &c)[at..at + 4], &[51, 0, 0, 255]);
        let (fresh, _, _) = redraw(&gpu, &mut c, &mut d);
        assert!(!super::FADE_PARTS.take().is_empty());
        assert_eq!(&fresh[at..at + 4], &[0, 0, 0, 255]);

        // A retained lower layer alias can write an invisible-alpha RGB texel.
        let alias = c.layer_to_read(&gpu, &mut d, under).unwrap().texture().clone();
        gpu.write_texture(
            copy_at(&alias, x as i32, 0),
            &[0, 125, 0, 0],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: None },
            extent(1, 1),
        );
        let (fallback, composite, _) = redraw(&gpu, &mut c, &mut d);
        assert!(super::FADE_PARTS.take().is_empty());
        assert_eq!(&composite[at..at + 4], &[0, 125, 0, 255]);
        assert_eq!(&fallback[at..at + 4], &[0, 25, 0, 255]);
        assert!(overlay(&c, &d, c.full()).is_some());
        assert!(eligible(&c, &d).is_none());
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_disjoint_fade_matches_full_trace_composite_and_window() {
        use crate::{Target, ViewStudy};
        use menrva_engine::view::View;
        let Some(gpu) = device() else { return };
        let (w, h) = (2048, 1536);
        let size = (1280, 800);
        let mut d = Document::new(w, h);
        let mut c = Canvas::new(&gpu, &d).unwrap();
        let under = d.current();
        c.begin_stroke(under, StrokeStyle::new(StrokeTool::Paint, [0.8, 0.3, 0.1], 1.0));
        c.add_stamps(&[Stamp::round(Vec2::new(1024.0, 768.0), 500.0, 1.0)]);
        c.end_stroke();
        d.add_layer();
        c.set_dim_others(0.7);
        c.render(&gpu, &mut d, None);
        c.begin_stroke(d.current(), StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0));
        let stamps: Vec<_> =
            (0u16..180).map(|j| Stamp::round(Vec2::new(150.0 + 9.0 * f32::from(j), 760.0), 40.0, 1.0)).collect();
        c.add_stamps(&stamps);
        c.end_stroke();
        c.render(&gpu, &mut d, None);
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("window"),
            size: extent(size.0, size.1),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let show = |c: &mut Canvas, d: &mut Document| {
            c.invalidate();
            super::FADE_PARTS.take();
            let before = passes_begun();
            c.render(
                &gpu,
                d,
                Some(Target {
                    view: &view,
                    format,
                    size,
                    to_screen: View::fit((w, h), size).to_screen(),
                    surround: [0.15; 3],
                    grid: None,
                    selection: None,
                    backdrop: None,
                    convert: None,
                    lut: None,
                    crisp_from: f32::INFINITY,
                    look: None,
                    study: ViewStudy::Off,
                    traced: true,
                }),
            );
            let count = passes_begun() - before;
            let trace = read_texture(&gpu, &c.trace.as_ref().unwrap().texture, w, h).unwrap();
            let composite = c.read_composite(&gpu).unwrap();
            let window = read_texture(&gpu, &target, size.0, size.1).unwrap();
            (super::FADE_PARTS.take(), [trace, composite, window], count)
        };
        // First use includes check_display and check_kept_view. Check the first
        // frame's pixels too, and compare pass counts at equal initialization.
        let (first_parts, first, cold) = show(&mut c, &mut d);
        let (parts, actual, passes) = show(&mut c, &mut d);
        assert_eq!(first_parts, parts);
        assert!(first == actual);
        drop(first);
        eprintln!("first window passes={cold}, initialized passes={passes}, identical bytes");
        assert!(parts.len() > 1 && parts.len() <= 5);
        for (i, r) in parts.iter().enumerate() {
            assert!(parts[..i].iter().all(|o| o.intersect(*r).is_empty()));
        }
        let area: u64 = parts.iter().map(|p| p.area()).sum();
        assert!(area < c.full().area());
        let mut nonclear = 0;
        for (i, &pixel) in actual[1].as_chunks::<4>().0.iter().enumerate() {
            if pixel != [255; 4] {
                nonclear += 1;
                let (x, y) = ((i % w as usize) as i32, (i / w as usize) as i32);
                assert!(parts.iter().any(|r| x >= r.x0 && x < r.x1 && y >= r.y0 && y < r.y1));
            }
        }
        assert!(nonclear > 0);
        assert!(c.layer_view(d.current()).is_some());
        let (none, reference, original) = show(&mut c, &mut d);
        assert!(none.is_empty());

        let mut errors = [0; 3];
        for ((a, b), e) in actual.iter().zip(reference.iter()).zip(&mut errors) {
            assert_eq!(a.len(), b.len());
            *e = a.iter().zip(b).filter(|(a, b)| a != b).count();
        }
        eprintln!(
            "fade {parts:?} area={area} full={} nonclear={nonclear} outside=0 counts={passes}/{original} mismatched trace/composite/window={errors:?}",
            w * h
        );
        assert_eq!(errors, [0; 3]);
        assert_eq!(passes + 1, original);
        assert_eq!(gpu.errors(), 0);
    }
}
