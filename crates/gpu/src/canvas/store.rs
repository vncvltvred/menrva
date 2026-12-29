//! What a brush keeps with a layer between strokes: the layer's store. A stroke whose style asks
//! for one ([`StrokeStyle::store`]) paints into planes the layer's size, kept beside the layer's
//! pixels, rather than into the pixels themselves, and the layer is drawn from them: what its
//! strokes leave goes on mattering to the strokes after.
//!
//! The one kind there is, [`STORE_LIT`], keeps two planes: the paint laid there (its colours before
//! they are lit) and a height (a grey, as opaque as the paint is thick there). Each stamp of such a
//! stroke lays its paint into the first, as a smudge's stamp does (picking up from it, not from the
//! layer), then its tip's grey over the second; the layer is then drawn from the two where the
//! stamps reached: the paint at the lightness the height says ([`Canvas::draw_lit`]).
//!
//! The planes are held as layers' pixels are, each under an id of its own that no document uses,
//! so they go through the history, the parking of layers and a save as a layer does. A stroke into
//! the store keeps the layer and both planes as they were where it reached, in one undo step. A
//! transform or a flip moves the planes with the layer. Any other change to the layer's pixels
//! (another brush's stroke, a fill, an adjustment, liquify, a merge, clearing it) dries the paint:
//! the store goes, the layer staying as it shows, and that change's undo step keeps the store to
//! bring back with it. A layer without a store costs nothing.

use crate::Gpu;
use menrva_engine::document::LayerId;
use menrva_engine::geom::{IRect, Vec2};
use menrva_engine::stroke::PickUp;

use super::{
    Canvas, LAYER_FORMAT, LayerGpu, PREMULTIPLIED_OVER, Pipelines, QUAD_REACH, StampInstance, Step, StrokeStyle,
    blended_pipeline, copy_at, extent, render_pass, scissor, texture,
};

/// A store keeping the paint laid and a height that lights it (see the module).
pub const STORE_LIT: u32 = 1;
/// Experimental bounded virtual deposited amount plus unlit paint; not real pigment chemistry.
pub const STORE_OIL_RELIEF: u32 = 2;
const OIL_PIXELS_MAX: u64 = 2048 * 2048;

/// The ids planes take, counted on from here: no document numbers a layer so high.
pub(super) const PLANE_IDS: u64 = 1 << 62;

/// What a layer keeps besides its pixels for the brushes that paint into it (see the module): its
/// kind and its planes, each held as a layer's pixels are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerStore {
    pub kind: u32,
    pub planes: Vec<LayerId>,
    pub material: Option<menrva_engine::material_binding::MaterialBinding>,
}

impl LayerStore {
    /// How many planes a store of `kind` keeps: none for a kind there isn't.
    pub fn planes_of(kind: u32) -> usize {
        match kind {
            STORE_LIT | STORE_OIL_RELIEF => 2,
            super::STORE_OIL_MATERIAL | super::STORE_OIL_BOUND => super::OIL_MATERIAL_PLANES,
            _ => 0,
        }
    }
}

/// A stroke laying paint into its layer's store: the store's planes (the paint, the height) and,
/// when the stroke made the store it paints into, the one the layer had before.
#[derive(Clone, Debug)]
pub(super) struct StoreStroke {
    pub(super) planes: [LayerId; 2],
    pub(super) kind: u32,
    pub(super) oil_drawn: IRect,
    pub(super) made: Option<Option<LayerStore>>,
}

/// What a store's planes are drawn with, made the first time a stroke wants them: a stamp's grey
/// over the height, and the layer from its planes (and what that pass reads).
pub(super) struct StorePipelines {
    height: wgpu::RenderPipeline,
    lit: wgpu::RenderPipeline,
    lit_layout: wgpu::BindGroupLayout,
    oil: std::sync::OnceLock<OilPipelines>,
}

struct OilPipelines {
    amount: wgpu::RenderPipeline,
    relief: wgpu::RenderPipeline,
}

/// A stamp's grey laid over a store's height, as the shader reads it (see `store.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct HeightInstance {
    a: [f32; 4],
    b: [f32; 4],
    c: [f32; 4],
    d: [f32; 4],
    e: [f32; 4],
}

const HEIGHT_ATTRIBUTES: [wgpu::VertexAttribute; 5] =
    wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4];

impl Pipelines {
    fn store(&self, device: &wgpu::Device) -> &StorePipelines {
        self.store.get_or_init(|| {
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("store"),
                source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/store.wgsl").into()),
            });
            let plane = |binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            };
            let lit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("store planes"),
                entries: &[plane(5), plane(6)],
            });
            let layout = |label, group: &wgpu::BindGroupLayout| {
                device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some(label),
                    bind_group_layouts: &[Some(group)],
                    immediate_size: 0,
                })
            };
            let height = crate::render_pipeline(
                device,
                &wgpu::RenderPipelineDescriptor {
                    label: Some("store height"),
                    layout: Some(&layout("store height", &self.brush_layout)),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs_height"),
                        compilation_options: Default::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: size_of::<HeightInstance>() as u64,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: &HEIGHT_ATTRIBUTES,
                        })],
                    },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some("fs_height"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: LAYER_FORMAT,
                            blend: Some(PREMULTIPLIED_OVER),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: self.cache.as_ref(),
                },
            );
            let lit = blended_pipeline(
                device,
                self.cache.as_ref(),
                &layout("store lit", &lit_layout),
                &module,
                "store lit",
                ("vs_lit", "fs_lit"),
                LAYER_FORMAT,
                None,
            );
            StorePipelines { height, lit, lit_layout, oil: std::sync::OnceLock::new() }
        })
    }
}

impl Pipelines {
    fn oil_store(&self, device: &wgpu::Device) -> &OilPipelines {
        let store = self.store(device);
        store.oil.get_or_init(|| {
            // Compile the independently proven exact shader variation only when oil is actually
            // selected. Existing STORE_LIT shader/module and old render paths remain unchanged.
            let base = include_str!("../shaders/store.wgsl");
            let source = base.replacen(
                "@fragment\nfn fs_height(i: HeightOut) -> @location(0) vec4<f32> {",
                "fn height_sample(i: HeightOut) -> vec4<f32> {",
                1,
            ) + include_str!("../shaders/oil_relief_probe.wgsl");
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("oil relief store"),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
            let layout = |label, group: &wgpu::BindGroupLayout| {
                device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some(label),
                    bind_group_layouts: &[Some(group)],
                    immediate_size: 0,
                })
            };
            let add = wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            };
            let amount = crate::render_pipeline(
                device,
                &wgpu::RenderPipelineDescriptor {
                    label: Some("oil amount"),
                    layout: Some(&layout("oil amount", &self.brush_layout)),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs_height"),
                        compilation_options: Default::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: size_of::<HeightInstance>() as u64,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: &HEIGHT_ATTRIBUTES,
                        })],
                    },
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some("fs_oil_amount"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: LAYER_FORMAT,
                            blend: Some(wgpu::BlendState { color: add, alpha: add }),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: self.cache.as_ref(),
                },
            );
            let relief = blended_pipeline(
                device,
                self.cache.as_ref(),
                &layout("oil relief", &store.lit_layout),
                &module,
                "oil relief",
                ("vs_lit", "fs_oil_relief"),
                LAYER_FORMAT,
                None,
            );
            OilPipelines { amount, relief }
        })
    }
}

/// Exact actual stamp box shared by deposition and its neighbouring normal samples.
pub(super) fn oil_rect(s: &StampInstance, full: IRect) -> IRect {
    let center = Vec2::new(s.center[0], s.center[1]);
    let r = IRect::around(center, (s.radius + QUAD_REACH) * s.roundness.max(1.0) * std::f32::consts::SQRT_2)
        .intersect(full);
    if r.is_empty() || s.radius <= 0.0 {
        return IRect::EMPTY;
    }
    IRect::new(r.x0.saturating_sub(1), r.y0.saturating_sub(1), r.x1.saturating_add(1), r.y1.saturating_add(1))
        .intersect(full)
}

pub(super) fn oil_document(doc: &menrva_engine::document::Document) -> bool {
    doc.profile == menrva_engine::profile::Profile::Srgb && doc.icc.is_none()
}

impl Canvas {
    /// Begins the explicit bounded native oil backend on a real current plain layer.
    /// The caller supplies an already admitted brush mask; no arbitrary stock brush is changed.
    /// Use add_oil_dabs for actual dabs. This entry does not itself alter any pixels.
    pub fn begin_oil_relief(&mut self, doc: &menrva_engine::document::Document, mut style: StrokeStyle) -> bool {
        let layer = doc.current();
        let plain = doc.layer(layer).is_some_and(|l| {
            l.kind == menrva_engine::document::LayerKind::Paint && !l.drawn_from_data() && !l.alpha_lock
        });
        if !oil_document(doc)
            || !plain
            || doc.is_locked(layer)
            || doc.unseen(layer).is_some()
            || self.full().area() > OIL_PIXELS_MAX
            || style.shape.is_none()
            || style.full_shape.is_none()
            || style.preserve_alpha
            || style.preview
            || style.sample
            || style.from_image
            || style.grain.is_some()
            || style.color.iter().any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
            || !style.opacity.is_finite()
            || !(0.0..=1.0).contains(&style.opacity)
            || self.stores.get(&layer).is_some_and(|s| s.kind != STORE_OIL_RELIEF)
            || self.stores.iter().any(|(id, s)| *id != layer && super::is_oil_kind(s.kind))
        {
            return false;
        }
        style = style.dry();
        style.tool = super::StrokeTool::Smudge;
        style.rendering = menrva_engine::brush::Rendering::BuildUp;
        style.store = STORE_OIL_RELIEF;
        style.blend = 0;
        style.alpha_threshold = -1.0;
        style.wet_edges = 0.0;
        style.burnt_edges = 0.0;
        style.laid_in_place = false;
        style.mixes = false;
        style.luminance = false;
        style.pull = 0.0;
        self.begin_stroke(layer, style);
        true
    }

    /// Explicit first-party native builder adapter. Each raw stamp queued through the
    /// ordinary Canvas stroke path receives this immutable pickup, including restart/finish.
    pub fn begin_configured_oil_relief(
        &mut self,
        doc: &menrva_engine::document::Document,
        style: StrokeStyle,
        deposit: f32,
        paint_share: f32,
    ) -> bool {
        if !deposit.is_finite()
            || !(0.0..=1.0).contains(&deposit)
            || !paint_share.is_finite()
            || !(0.0..=1.0).contains(&paint_share)
            || (deposit > 0.0 && paint_share <= 0.0)
        {
            return false;
        }
        if !self.begin_oil_relief(doc, style) {
            return false;
        }
        let Some(active) = self.active.as_mut() else {
            return false;
        };
        active.oil_pick =
            Some(PickUp { paint_share, height: Some(deposit), over: true, here: true, ..PickUp::default() });
        true
    }

    /// Places actual picked dabs in a previously admitted relief stroke. Amount is an
    /// expressly virtual deposit hint; dabs' real alpha carries pressure and flow.
    pub fn add_oil_dabs(&mut self, dabs: &[menrva_engine::stroke::Stamp], deposit: f32, paint_share: f32) -> bool {
        if self.stroke_style().is_none_or(|s| s.store != STORE_OIL_RELIEF)
            || self.active.as_ref().is_some_and(|a| a.oil_pick.is_some())
            || !deposit.is_finite()
            || !(0.0..=1.0).contains(&deposit)
            || !paint_share.is_finite()
            || !(0.0..=1.0).contains(&paint_share)
            || (deposit > 0.0 && paint_share <= 0.0)
            || dabs.len() > 4096
            || dabs.iter().any(|d| {
                !d.center.is_finite()
                    || !d.radius.is_finite()
                    || d.radius <= 0.0
                    || !d.alpha.is_finite()
                    || !(0.0..=1.0).contains(&d.alpha)
                    || d.pick_up.is_some()
                    || d.tip != 0
                    || !d.angle.is_finite()
                    || !d.roundness.is_finite()
                    || !(0.01..=1.0).contains(&d.roundness)
            })
        {
            return false;
        }
        let prepared: Vec<_> = dabs
            .iter()
            .map(|d| menrva_engine::stroke::Stamp {
                pick_up: Some(PickUp {
                    paint_share,
                    height: Some(deposit),
                    over: true,
                    here: true,
                    ..PickUp::default()
                }),
                ..*d
            })
            .collect();
        self.add_stamps(&prepared);
        true
    }

    /// Whether any active/pending/history operation has a live oil owner that would
    /// require its exact sRGB encoding to continue or be restored.
    pub fn has_oil_state(&self) -> bool {
        self.stores.values().any(|s| super::is_oil_kind(s.kind))
            || self.stroke_style().is_some_and(|s| s.store == STORE_OIL_RELIEF)
            || self
                .undo
                .iter()
                .chain(&self.redo)
                .any(|step| step.stores.iter().any(|(_, s)| s.as_ref().is_some_and(|s| super::is_oil_kind(s.kind))))
            || self.ops.iter().any(|op| match op {
                super::Op::Stamps { style, .. } => style.store == STORE_OIL_RELIEF,
                super::Op::Commit(stroke) => stroke.style.store == STORE_OIL_RELIEF,
                _ => false,
            })
    }
    /// The layers that keep a store, each with its store, in the order of their ids.
    pub fn stores(&self) -> Vec<(LayerId, LayerStore)> {
        let mut out: Vec<(LayerId, LayerStore)> = self.stores.iter().map(|(l, s)| (*l, s.clone())).collect();
        out.sort_by_key(|(l, _)| l.0);
        out
    }

    /// The store layer `id` keeps, if it keeps one.
    pub fn store(&self, id: LayerId) -> Option<&LayerStore> {
        self.stores.get(&id)
    }

    /// Gives layer `layer` a store of `kind` whose planes' pixels are `planes` (premultiplied RGBA8,
    /// the canvas's size each), as an artwork opened kept it: no undo step. False, giving it none,
    /// where they don't hold up (a kind there isn't, planes of another size or number, no layer).
    pub fn put_store(&mut self, gpu: &crate::Gpu, layer: LayerId, kind: u32, planes: &[Vec<u8>]) -> bool {
        if kind == super::STORE_OIL_MATERIAL {
            return self.put_oil_material_store(gpu, layer, planes);
        }
        if kind == super::STORE_OIL_BOUND {
            return false;
        }
        if self.stores.get(&layer).is_some_and(|s| super::is_material_kind(s.kind)) {
            return false;
        }
        let size = self.width as usize * self.height as usize * 4;
        let known = self.layers.contains_key(&layer) || self.parked.contains_key(&layer);
        if !known || planes.len() != LayerStore::planes_of(kind) || planes.iter().any(|p| p.len() != size) {
            return false;
        }
        if kind == STORE_OIL_RELIEF
            && (self.full().area() > OIL_PIXELS_MAX
                || self.stores.iter().any(|(id, s)| *id != layer && super::is_oil_kind(s.kind))
                || planes.get(1).is_none_or(|p| {
                    let (pixels, remainder) = p.as_chunks::<4>();
                    !remainder.is_empty() || pixels.iter().any(|&[r, g, b, a]| r != a || g != a || b != a)
                }))
        {
            return false;
        }
        let ids: Vec<LayerId> = planes.iter().map(|_| self.next_plane()).collect();
        for (id, pixels) in ids.iter().zip(planes) {
            if self.upload_layer(gpu, *id, pixels).is_err() {
                for id in &ids {
                    self.layers.remove(id);
                }
                return false;
            }
        }
        self.stores.insert(layer, LayerStore { kind, planes: ids, material: None });
        true
    }

    fn next_plane(&mut self) -> LayerId {
        self.next_plane += 1;
        LayerId(PLANE_IDS + self.next_plane)
    }

    /// The store a stroke of `kind` on `layer` paints into: the one the layer keeps, if it is of
    /// that kind and its planes are here, else a new one, its paint the layer as it is and its
    /// height none (the store it had before kept with the stroke). None if it couldn't be made (the
    /// stroke then paints the layer itself).
    pub(super) fn store_for_stroke(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        layer: LayerId,
        kind: u32,
    ) -> Option<StoreStroke> {
        let device = &gpu.device;
        if kind != STORE_LIT && kind != STORE_OIL_RELIEF {
            return None;
        }
        if kind == STORE_OIL_RELIEF
            && (self.full().area() > OIL_PIXELS_MAX
                || self.stores.get(&layer).is_some_and(|s| s.kind != kind)
                || self.stores.iter().any(|(id, s)| *id != layer && super::is_oil_kind(s.kind)))
        {
            return None;
        }
        if let Some(s) = self.stores.get(&layer)
            && s.kind == kind
            && let [paint, height] = s.planes[..]
            && self.layers.contains_key(&paint)
            && self.layers.contains_key(&height)
        {
            return Some(StoreStroke { planes: [paint, height], made: None, kind, oil_drawn: IRect::EMPTY });
        }
        if kind == STORE_OIL_RELIEF && self.stores.contains_key(&layer) {
            return None;
        }
        let from = &self.layers.get(&layer)?.texture;
        let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let invalid = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let made = [
            texture(gpu, "store paint", self.width, self.height, LAYER_FORMAT),
            texture(gpu, "store height", self.width, self.height, LAYER_FORMAT),
        ];
        let invalid = pollster::block_on(invalid.pop());
        let memory = pollster::block_on(memory.pop());
        if let Some(e) = invalid.or(memory) {
            log::error!("a layer's store: {e}");
            return None;
        }
        let [paint, height] = made;
        gpu.copy_texture_to_texture(
            encoder,
            copy_at(from, 0, 0),
            copy_at(&paint, 0, 0),
            extent(self.width, self.height),
        );
        let height_view = height.create_view(&wgpu::TextureViewDescriptor::default());
        drop(render_pass(encoder, "store height clear", &height_view, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)));
        let ids = [self.next_plane(), self.next_plane()];
        let paint_view = paint.create_view(&wgpu::TextureViewDescriptor::default());
        self.layers.insert(ids[0], LayerGpu { texture: paint, view: paint_view });
        self.layers.insert(ids[1], LayerGpu { texture: height, view: height_view });
        let before = self.stores.insert(layer, LayerStore { kind, planes: ids.to_vec(), material: None });
        Some(StoreStroke { planes: ids, made: Some(before), kind, oil_drawn: IRect::EMPTY })
    }

    /// The open smudge stroke's `instances` (with what each picks up) laid into its layer's store
    /// after their paint: each one's tip's grey over the height, as opaque as it says, then the
    /// layer drawn from the planes wherever they reached. `brush`: the stroke's shapes.
    pub(super) fn lay_store(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        brush: &wgpu::BindGroup,
        (instances, picks): (&[StampInstance], &[Option<PickUp>]),
        style: &StrokeStyle,
    ) {
        let device = &gpu.device;
        let Some((layer, [paint, height], kind)) = self.smudge.as_ref().and_then(|s| {
            let store = s.store.as_ref()?;
            Some((s.layer, store.planes, store.kind))
        }) else {
            return;
        };
        let full = self.full();
        let (w, h) = (self.width as f32, self.height as f32);
        let mut laid = Vec::new();
        let mut rects = Vec::new();
        for (s, pick) in instances.iter().zip(picks) {
            let center = Vec2::new(s.center[0], s.center[1]);
            let bbox = IRect::around(center, (s.radius + QUAD_REACH) * s.roundness.max(1.0) * std::f32::consts::SQRT_2)
                .intersect(full);
            if bbox.is_empty() || s.radius <= 0.0 {
                continue;
            }
            rects.push(if kind == STORE_OIL_RELIEF { oil_rect(s, full) } else { bbox });
            // (the stroke's opacity in it, as in the paint it lays)
            let opacity = pick.and_then(|p| p.height).filter(|o| o.is_finite()).unwrap_or(0.0).clamp(0.0, 1.0)
                * style.opacity.clamp(0.0, 1.0);
            let opacity = if kind == STORE_OIL_RELIEF { opacity * s.alpha.clamp(0.0, 1.0) } else { opacity };
            if opacity <= 0.0 || style.shape.is_none() {
                continue;
            }
            let layer_of = style.shape.map_or(0, |shape| shape + s.shape()) as f32;
            laid.push(HeightInstance {
                a: [s.center[0], s.center[1], s.radius.max(0.5), s.roundness],
                b: [s.angle, s.flip[0], s.flip[1], layer_of],
                c: [opacity, s.lightness, style.tip_kind as u32 as f32, if style.shape_sharp { 1.0 } else { 0.0 }],
                d: [w, h, style.shape_lod_cap, 0.0],
                e: [bbox.x0 as f32, bbox.y0 as f32, bbox.x1 as f32, bbox.y1 as f32],
            });
        }
        if rects.is_empty() {
            return;
        }
        // what it changes there kept as it was first, for its undo step
        if !self.smudge_keep(gpu, encoder, &rects) {
            return;
        }
        let pipelines = self.pipelines.clone();
        let store = pipelines.store(device);
        if !laid.is_empty()
            && let Some(target) = self.layers.get(&height)
        {
            let buffer =
                super::buffer_init(device, "store heights", bytemuck::cast_slice(&laid), wgpu::BufferUsages::VERTEX);
            let mut pass = render_pass(encoder, "store heights", &target.view, wgpu::LoadOp::Load);
            pass.set_pipeline(if kind == STORE_OIL_RELIEF {
                &pipelines.oil_store(device).amount
            } else {
                &store.height
            });
            pass.set_bind_group(0, brush, &[]);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..6, 0..laid.len() as u32);
        }
        self.draw_lit(device, encoder, layer, [paint, height], &rects);
        if kind == STORE_OIL_RELIEF
            && let Some(store) = self.smudge.as_mut().and_then(|s| s.store.as_mut())
        {
            store.oil_drawn = rects.iter().fold(store.oil_drawn, |all, r| all.union(*r));
        }
    }

    /// Layer `layer` drawn from its store's planes (`planes`: the paint, the height) within `rects`.
    pub(super) fn draw_lit(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        layer: LayerId,
        [paint, height]: [LayerId; 2],
        rects: &[IRect],
    ) {
        let full = self.full();
        let rects: Vec<IRect> = rects.iter().map(|r| r.intersect(full)).filter(|r| !r.is_empty()).collect();
        let (Some(target), Some(paint), Some(height)) =
            (self.layers.get(&layer), self.layers.get(&paint), self.layers.get(&height))
        else {
            return;
        };
        if rects.is_empty() {
            return;
        }
        let store = self.pipelines.store(device);
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("store planes"),
            layout: &store.lit_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&paint.view) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&height.view) },
            ],
        });
        let mut pass = render_pass(encoder, "store lit", &target.view, wgpu::LoadOp::Load);
        pass.set_pipeline(if self.stores.get(&layer).is_some_and(|s| s.kind == STORE_OIL_RELIEF) {
            &self.pipelines.oil_store(device).relief
        } else {
            &store.lit
        });
        pass.set_bind_group(0, &bind, &[]);
        for rect in &rects {
            scissor(&mut pass, *rect);
            pass.draw(0..3, 0..1);
        }
        drop(pass);
        self.dirty = rects.iter().fold(self.dirty, |d, r| d.union(*r));
    }

    /// Explicit structural raster edit: move the exact oil descriptors,
    /// and therefore the existing plane custody, to this operation's
    /// history step. Removed owners must not remain active merely because
    /// their old visible layer and planes are still needed for undo.
    /// No pixel or store is copied, relabeled, transferred or reconstructed.
    pub(super) fn retire_oil_stores(
        &mut self,
        ids: impl IntoIterator<Item = LayerId>,
    ) -> Vec<(LayerId, Option<LayerStore>)> {
        if self.stores.is_empty() {
            return Vec::new();
        }
        let mut retired = Vec::new();
        for id in ids {
            if self.stores.get(&id).is_some_and(|s| super::is_oil_kind(s.kind)) {
                let old = self.stores.remove(&id);
                self.touched(id);
                retired.push((id, old));
            }
        }
        retired
    }

    /// The stores of the layers whose pixels `step` changes without changing their planes too:
    /// their paint dried as it shows, each store kept in the step to come back with it.
    pub(super) fn dry_changed(&mut self, step: &mut Step) {
        if self.stores.is_empty() {
            return;
        }
        let changed: std::collections::HashSet<LayerId> = step.pixels.iter().map(|s| s.layer).collect();
        let dried: Vec<LayerId> = self
            .stores
            .iter()
            .filter(|(layer, s)| changed.contains(layer) && !s.planes.iter().all(|p| changed.contains(p)))
            .map(|(layer, _)| *layer)
            .collect();
        for layer in dried {
            let store = self.stores.remove(&layer);
            if !step.stores.iter().any(|(l, _)| *l == layer) {
                step.stores.push((layer, store));
            }
        }
    }

    /// The stores a step keeps (each layer's as it was) put back, and those they replace given
    /// back, for the step back.
    pub(super) fn swap_stores(
        &mut self,
        kept: Vec<(LayerId, Option<LayerStore>)>,
    ) -> Vec<(LayerId, Option<LayerStore>)> {
        kept.into_iter()
            .map(|(layer, store)| {
                let now = match store {
                    Some(s) => self.stores.insert(layer, s),
                    None => self.stores.remove(&layer),
                };
                (layer, now)
            })
            .collect()
    }

    /// Layer `id`'s pixels change with no undo step: its paint dries, its store gone for good.
    pub(super) fn dry(&mut self, id: LayerId) {
        self.stores.remove(&id);
    }

    /// The planes of the stores of `layers` (theirs as well as the layers).
    pub(super) fn with_planes(&self, layers: &[LayerId]) -> Vec<LayerId> {
        let planes = layers
            .iter()
            .filter_map(|l| self.stores.get(l))
            .filter(|s| !super::is_material_kind(s.kind))
            .flat_map(|s| s.planes.iter().copied());
        layers.iter().copied().chain(planes).collect()
    }

    /// The layers being transformed that keep a store have its planes transformed with them (copied
    /// aside once, as they are); the layers whose planes are, to draw from them once transformed.
    pub(super) fn transform_stores_too(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Vec<(LayerId, [LayerId; 2])> {
        let moving: Vec<LayerId> = self
            .transforming
            .iter()
            .chain(&self.transform_more)
            .filter(|t| t.retained.is_none() || t.masked)
            .map(|t| t.layer)
            .collect();
        let mut lit = Vec::new();
        for layer in &moving {
            let Some(store) = self.stores.get(layer).filter(|s| matches!(s.kind, STORE_LIT | STORE_OIL_RELIEF)) else {
                continue;
            };
            let [paint, height] = store.planes[..] else { continue };
            for plane in [paint, height] {
                if !moving.contains(&plane)
                    && !self.transform_more.iter().any(|t| t.layer == plane)
                    && let Some(t) = self.copy_aside(gpu, encoder, plane)
                {
                    self.transform_more.push(t);
                }
            }
            if self.transform_more.iter().any(|t| t.layer == paint)
                && self.transform_more.iter().any(|t| t.layer == height)
            {
                lit.push((*layer, [paint, height]));
            }
        }
        lit
    }

    /// The planes the history and the open work refer to, kept with their layers: those of the
    /// stores the layers `keep` keep, and of those the steps keep.
    pub(super) fn planes_kept(&self, keep: &std::collections::HashSet<LayerId>) -> Vec<LayerId> {
        let mut planes: Vec<LayerId> = self
            .stores
            .iter()
            .filter(|(layer, _)| keep.contains(layer))
            .flat_map(|(_, s)| s.planes.iter().copied())
            .collect();
        for step in self.undo.iter().chain(self.redo.iter()) {
            planes.extend(step.stores.iter().filter_map(|(_, s)| s.as_ref()).flat_map(|s| s.planes.iter().copied()));
        }
        planes
    }
}
// Append as a cfg(test) child in crates/gpu/src/canvas/store.rs.
// Requires sibling crates/gpu/src/shaders/oil_relief_probe.wgsl described in packet.
// This is a GPU shader-owner experiment only. No production route or new store kind.
#[cfg(test)]
mod oil_relief_probe {
    use super::*;
    use crate::canvas::{StrokeTool, TipKind, read_texture};
    use menrva_engine::document::Document;

    fn pixel(px: &[u8], x: usize, y: usize) -> [u8; 4] {
        let i = (y * 32 + x) * 4;
        px[i..i + 4].try_into().unwrap()
    }

    // Independent f64 numerical oracle. No reliance on WGSL results.
    fn shade(dx: f64, dy: f64) -> f64 {
        let nz = (1.0 + 16.0 * (dx * dx + dy * dy)).sqrt();
        let lz = (1.0_f64 + 0.45 * 0.45 + 0.35 * 0.35).sqrt();
        let dot = (1.0 + 1.8 * dx + 1.4 * dy) / (nz * lz);
        ((0.45 + 0.55 * dot.max(0.0)) / (0.45 + 0.55 / lz)).clamp(0.45, 1.45)
    }

    fn expect_gray(c: u8, a: u8, f: f64) -> u8 {
        let s = f64::from(c) / f64::from(a);
        let l = if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) };
        let l = (l * f).clamp(0.0, 1.0);
        let rgb = if l <= 0.0031308 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
        (rgb * f64::from(a)).round() as u8
    }

    #[test]
    fn experimental_oil_amount_and_relief_actual_fragment_owner() {
        let gpu = match Gpu::headless() {
            Ok(gpu) => gpu,
            Err(e) => {
                eprintln!("SKIPPED OIL GPU PREREQUISITE: {e}");
                return;
            }
        };
        let device = &gpu.device;
        let mut doc = Document::new(32, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.render(&gpu, &mut doc, None);

        // Original production shader stays untouched. Adapt exact entry declaration ONLY
        // in this experimental GPU compilation to share its actual coverage sampler.
        let original = include_str!("../shaders/store.wgsl");
        let old = "@fragment\nfn fs_height(i: HeightOut) -> @location(0) vec4<f32> {";
        assert_eq!(original.matches(old).count(), 1);
        let source = original.replacen(old, "fn height_sample(i: HeightOut) -> vec4<f32> {", 1)
            + include_str!("../shaders/oil_relief_probe.wgsl");
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("experimental oil amount and relief"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });

        // Actual admitted mask through Canvas's existing tip-set route, not a hand-built
        // substitute shader sample. The selected texture is Canvas's normal selection owner.
        let mask = vec![255_u8; 32 * 32];
        let mut style = StrokeStyle::new(StrokeTool::Smudge, [0.5; 3], 1.0);
        canvas.use_tip_set(&gpu, &mut style, 0xfa61, 32, &[&mask], TipKind::Mask);
        assert_eq!(style.full_shape, Some(0xfa61));
        canvas.put_images_due(&gpu);
        let brush = canvas.full_grain_bind(device, &style).unwrap();
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("experimental oil amount"),
            bind_group_layouts: &[Some(&canvas.pipelines.brush_layout)],
            immediate_size: 0,
        });
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let amount_pipeline = crate::render_pipeline(
            device,
            &wgpu::RenderPipelineDescriptor {
                label: Some("oil amount proof"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_height"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<HeightInstance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &HEIGHT_ATTRIBUTES,
                    })],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_oil_amount"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: LAYER_FORMAT,
                        blend: Some(wgpu::BlendState { color: add, alpha: add }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            },
        );
        let amount = texture(&gpu, "oil test amount", 32, 32, LAYER_FORMAT);
        let amount_view = amount.create_view(&Default::default());
        let dab = HeightInstance {
            a: [16.0, 16.0, 7.0, 1.0],
            b: [0.0, 1.0, 1.0, 0.0],
            c: [0.4, 1.0, TipKind::Mask as u32 as f32, 1.0],
            d: [32.0, 32.0, 0.0, 0.0],
            e: [8.0, 8.0, 24.0, 24.0],
        };
        let buffer = crate::canvas::buffer_init(
            device,
            "oil proof instance",
            bytemuck::bytes_of(&dab),
            wgpu::BufferUsages::VERTEX,
        );
        let deposit = |clear: bool, count: u32| {
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("oil deposit proof") });
            {
                let op = if clear { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) } else { wgpu::LoadOp::Load };
                let mut pass = render_pass(&mut encoder, "oil deposition proof", &amount_view, op);
                pass.set_pipeline(&amount_pipeline);
                pass.set_bind_group(0, &brush, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                for _ in 0..count {
                    pass.draw(0..6, 0..1);
                }
            }
            gpu.queue.submit([encoder.finish()]);
            read_texture(&gpu, &amount, 32, 32).unwrap()
        };
        let first = deposit(true, 1);
        let next = deposit(false, 1);
        let full = deposit(false, 8);
        let a = pixel(&first, 16, 16);
        let b = pixel(&next, 16, 16);
        assert!((62..=65).contains(&a[0]), "first actual deposit: {a:?}");
        assert!(b[0].abs_diff(2 * a[0]) <= 1, "second actual deposit: {b:?}");
        assert_eq!(pixel(&full, 16, 16), [255; 4]);
        for px in [&first, &next, &full] {
            assert_eq!(pixel(px, 2, 2), [0; 4]);
            assert!(px.as_chunks::<4>().0.iter().all(|&[r, g, b, a]| r == a && g == a && b == a));
        }

        // Use actual store layout and new experimental renderer on real textures.
        let old_store = canvas.pipelines.store(device);
        let lit_layout = &old_store.lit_layout;
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("oil relief proof"),
            bind_group_layouts: &[Some(lit_layout)],
            immediate_size: 0,
        });
        let relief = blended_pipeline(
            device,
            None,
            &layout,
            &module,
            "oil relief proof",
            ("vs_lit", "fs_oil_relief"),
            LAYER_FORMAT,
            None,
        );
        let paint_id = menrva_engine::document::LayerId(801);
        let height_id = menrva_engine::document::LayerId(802);
        let paint = (0..32 * 32).flat_map(|i| if i == 0 { [0; 4] } else { [96, 96, 96, 128] }).collect::<Vec<u8>>();
        let known = (0..32 * 32)
            .flat_map(|i| {
                let v = if (10..22).contains(&(i % 32)) { 128 } else { 0 };
                [v; 4]
            })
            .collect::<Vec<u8>>();
        canvas.upload_layer(&gpu, paint_id, &paint).unwrap();
        canvas.upload_layer(&gpu, height_id, &known).unwrap();
        // Reacquire after mutation of canvas, retaining layouts in original pipeline owner.
        let lit_layout = &canvas.pipelines.store(device).lit_layout;
        let output = texture(&gpu, "oil test output", 32, 32, LAYER_FORMAT);
        let output_view = output.create_view(&Default::default());
        let draw = |height_view: &wgpu::TextureView| {
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("oil probe planes"),
                layout: lit_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(&canvas.layers.get(&paint_id).unwrap().view),
                    },
                    wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(height_view) },
                ],
            });
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("oil shade proof") });
            {
                let mut pass = render_pass(
                    &mut encoder,
                    "oil shade proof",
                    &output_view,
                    wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                );
                pass.set_pipeline(&relief);
                pass.set_bind_group(0, &bind, &[]);
                pass.draw(0..3, 0..1);
            }
            gpu.queue.submit([encoder.finish()]);
            read_texture(&gpu, &output, 32, 32).unwrap()
        };
        let actual = draw(&canvas.layers.get(&height_id).unwrap().view);
        assert_eq!(pixel(&actual, 0, 0), [0; 4]);
        assert_eq!(pixel(&actual, 16, 16), [96, 96, 96, 128]);
        let left = pixel(&actual, 9, 16);
        let right = pixel(&actual, 22, 16);
        let dx = 64.0 / 255.0;
        assert!(left[0].abs_diff(expect_gray(96, 128, shade(dx, 0.0))) <= 2, "{left:?}");
        assert!(right[0].abs_diff(expect_gray(96, 128, shade(-dx, 0.0))) <= 2, "{right:?}");
        assert!(left[0] > right[0], "opposite slope direction matters");
        assert!(actual.as_chunks::<4>().0.iter().all(|&[r, g, b, a]| r <= a && g <= a && b <= a));
        // The actual raster deposit, not just prepared scalar samples, affects relief.
        let produced = draw(&amount_view);
        assert_eq!(pixel(&produced, 2, 2), [96, 96, 96, 128]);
        assert_ne!(produced, paint);
        assert_eq!(canvas.read_layer(&gpu, paint_id).unwrap(), paint);
        assert_eq!(canvas.read_layer(&gpu, height_id).unwrap(), known);
        assert_eq!(gpu.errors(), 0, "oil proof GPU errors");
        eprintln!("OIL GPU PREREQUISITE EXECUTED: actual amount+relief fragment passes");
    }
}
// Append cfg(test) module to crates/gpu/src/canvas/store.rs after GPU probe and live transcriber.
#[cfg(test)]
mod live_oil_backend_tests {
    use super::*;
    use crate::canvas::{StrokeTool, TipKind};
    use menrva_engine::{document::Document, geom::Vec2, stroke::Stamp};

    fn read_three(gpu: &Gpu, canvas: &Canvas, layer: LayerId) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let store = canvas.store(layer).unwrap();
        assert_eq!(store.kind, STORE_OIL_RELIEF);
        let [paint, amount] = store.planes.as_slice() else { panic!("missing exact two planes") };
        (
            canvas.read_layer(gpu, layer).unwrap(),
            canvas.read_layer(gpu, *paint).unwrap(),
            canvas.read_layer(gpu, *amount).unwrap(),
        )
    }
    fn px(bytes: &[u8], x: usize, y: usize) -> [u8; 4] {
        let at = (y * 64 + x) * 4;
        bytes[at..at + 4].try_into().unwrap()
    }
    #[test]
    fn actual_native_oil_backend_dabs_relief_undo_and_refusals() {
        let gpu = match Gpu::headless() {
            Ok(gpu) => gpu,
            Err(e) => {
                eprintln!("SKIPPED LIVE OIL BACKEND: {e}");
                return;
            }
        };
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.render(&gpu, &mut doc, None);
        let layer = doc.current();
        let blank = canvas.read_layer(&gpu, layer).unwrap();
        let mut style = StrokeStyle::new(StrokeTool::Paint, [0.5; 3], 1.0);
        let mask = vec![255_u8; 32 * 32];
        canvas.use_tip_set(&gpu, &mut style, 0xfa62, 32, &[&mask], TipKind::Mask);
        // Native controlled pressure alpha: first mark at quarter, another at three quarters.
        let mut a = Stamp::round(Vec2::new(20.0, 32.0), 8.0, 1.0);
        a.alpha = 0.25;
        let mut b = Stamp::round(Vec2::new(44.0, 32.0), 8.0, 1.0);
        b.alpha = 0.75;
        assert!(canvas.begin_oil_relief(&doc, style));
        assert!(!canvas.add_oil_dabs(&[a], f32::NAN, 1.0));
        let mut forged = a;
        forged.pick_up = Some(PickUp { clear: true, ..PickUp::default() });
        assert!(!canvas.add_oil_dabs(&[forged], 0.8, 1.0));
        assert!(canvas.add_oil_dabs(&[a, b], 0.8, 1.0));
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let first = read_three(&gpu, &canvas, layer);
        assert!(!canvas.take_smudge_refused());
        assert_ne!(first.0, blank);
        let low = px(&first.2, 20, 32);
        let high = px(&first.2, 44, 32);
        assert!(low[0] > 0 && high[0] > low[0], "actual pressure deposit {low:?} vs {high:?}");
        assert_eq!(px(&first.2, 2, 2), [0; 4]);
        assert!(first.2.as_chunks::<4>().0.iter().all(|&[r, g, b, a]| r == a && g == a && b == a));
        assert_ne!(first.0, first.1, "visible layer must differ from unlit paint");
        assert!(
            first
                .0
                .as_chunks::<4>()
                .0
                .iter()
                .zip(first.1.as_chunks::<4>().0)
                .all(|(&[_, _, _, v], &[_, _, _, p])| v == p)
        );
        // A subsequent actual stroke changes material and reads the existing unlit owner,
        // never the baked shadow. This fixture proves persistent amount, not conserved mass.
        let mut second_style = style;
        second_style.color = [0.2, 0.5, 0.8];
        assert!(canvas.begin_oil_relief(&doc, second_style));
        assert!(canvas.add_oil_dabs(&[a], 0.8, 0.5));
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let second = read_three(&gpu, &canvas, layer);
        assert!(px(&second.2, 20, 32)[0] > low[0]);
        assert_ne!(second.1, first.1);
        assert_eq!(px(&second.2, 44, 32), high);
        canvas.undo();
        canvas.render(&gpu, &mut doc, None);
        assert_eq!(read_three(&gpu, &canvas, layer), first);
        canvas.redo();
        canvas.render(&gpu, &mut doc, None);
        assert_eq!(read_three(&gpu, &canvas, layer), second);
        // Actual flip rerenders fixed canvas illumination. Material mirrors exactly; the
        // rendered image need not be the ordinary pixel reflection.
        canvas.flip_layers(vec![layer], true);
        canvas.render(&gpu, &mut doc, None);
        let flipped = read_three(&gpu, &canvas, layer);
        for y in 0..64 {
            for x in 0..64 {
                assert_eq!(px(&flipped.1, x, y), px(&second.1, 63 - x, y));
                assert_eq!(px(&flipped.2, x, y), px(&second.2, 63 - x, y));
            }
        }
        canvas.undo();
        canvas.render(&gpu, &mut doc, None);
        assert_eq!(read_three(&gpu, &canvas, layer), second);
        // Non-sRGB document admission refuses rather than interpreting encoded P3 as sRGB.
        doc.profile = menrva_engine::profile::Profile::DisplayP3;
        assert!(!canvas.begin_oil_relief(&doc, style));
        doc.profile = menrva_engine::profile::Profile::Srgb;
        canvas.undo();
        canvas.render(&gpu, &mut doc, None);
        assert_eq!(read_three(&gpu, &canvas, layer), first);
        canvas.undo();
        canvas.render(&gpu, &mut doc, None);
        assert!(canvas.store(layer).is_none());
        assert_eq!(canvas.read_layer(&gpu, layer).unwrap(), blank);
        assert_eq!(gpu.errors(), 0);
        eprintln!("LIVE OIL NATIVE BACKEND EXECUTED: actual picked pressure dabs, two planes and history");
    }

    // Authored real neighbouring texels on either side of a tile seam. Requirement: a
    // relit normal outside deposit bounds cannot escape the actual undo snapshot.
    #[test]
    fn actual_oil_halo_undo_across_tile_boundary() {
        let gpu = match Gpu::headless() {
            Ok(g) => g,
            Err(e) => {
                eprintln!("SKIPPED OIL HALO: {e}");
                return;
            }
        };
        let mut doc = Document::new(520, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.render(&gpu, &mut doc, None);
        let layer = doc.current();
        let mut style = StrokeStyle::new(StrokeTool::Paint, [0.5; 3], 1.0);
        let tip = vec![255_u8; 32 * 32];
        canvas.use_tip_set(&gpu, &mut style, 0xfa63, 32, &[&tip], TipKind::Mask);
        assert!(canvas.begin_oil_relief(&doc, style));
        let broad = Stamp::round(Vec2::new(511.0, 16.0), 7.0, 1.0);
        assert!(canvas.add_oil_dabs(&[broad], 0.2, 1.0));
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let before = read_three(&gpu, &canvas, layer);
        assert!(canvas.begin_oil_relief(&doc, style));
        let fine = Stamp::round(Vec2::new(511.0, 16.0), 0.8, 1.0);
        assert!(canvas.add_oil_dabs(&[fine], 1.0, 1.0));
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let after = read_three(&gpu, &canvas, layer);
        assert_ne!(before.2, after.2);
        assert_ne!(before.0, after.0);
        // Stronger than checking only the brush centre: all bytes of visible and both
        // material planes must return. Save history later takes this exact Step.
        canvas.undo();
        canvas.render(&gpu, &mut doc, None);
        assert_eq!(read_three(&gpu, &canvas, layer), before);
        canvas.redo();
        canvas.render(&gpu, &mut doc, None);
        assert_eq!(read_three(&gpu, &canvas, layer), after);
        assert_eq!(gpu.errors(), 0);
        eprintln!("LIVE OIL HALO EXECUTED: actual cross-tile native history");
    }
}
