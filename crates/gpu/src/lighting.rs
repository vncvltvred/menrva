//! The light a 3D model is lit by, from an environment panorama: its irradiance (as spherical
//! harmonics, for diffuse light and the backdrop), a radiance cube prefiltered for rough
//! reflections (each level rougher), and the split-sum table for the reflections' strength.

use menrva_engine::environment::{Equirect, brdf_table, to_half};

use crate::Gpu;

/// The radiance cube's side and levels (the last 2 texels across).
const CUBE_SIDE: u32 = 256;
pub(crate) const CUBE_LEVELS: u32 = 8;
/// In half floats, so bright light keeps its strength (where the GPU draws into them: else 8 bits
/// a channel, each texel's colour over a multiplier in its alpha, up to `CUBE_RGBM` times white).
const CUBE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const CUBE_RGBM: f64 = 16.0;

/// The constants the shaders reading the cube take on `gpu`: how far its 8 bits a channel reach
/// (0: in half floats).
pub(crate) fn radiance_constants(gpu: &Gpu) -> [(&'static str, f64); 1] {
    [("RGBM", if gpu.draws_half_floats() { 0.0 } else { CUBE_RGBM })]
}
/// The BRDF table's side and samples per cell.
const TABLE_SIDE: usize = 64;
const TABLE_SAMPLES: u32 = 256;
/// Panoramas are prefiltered from at most this wide.
const PANORAMA_WIDTH: u32 = 1024;

/// An environment ready to light with.
pub struct Lighting {
    pub(crate) cube_view: wgpu::TextureView,
    _cube: wgpu::Texture,
    pub(crate) table_view: wgpu::TextureView,
    _table: wgpu::Texture,
    /// The irradiance's nine coefficients (RGB, a fourth unused).
    pub(crate) sh: [[f32; 4]; 9],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PrefilterUniform {
    face: u32,
    side: f32,
    roughness: f32,
    texels: f32,
}

impl Lighting {
    /// The light of `panorama` (linear RGB).
    pub fn new(gpu: &Gpu, panorama: &Equirect) -> Lighting {
        let device = &gpu.device;
        let panorama = panorama.at_most(PANORAMA_WIDTH);
        let sh = panorama.irradiance_sh().map(|c| [c[0], c[1], c[2], 0.0]);

        // the panorama with its own smaller levels, for the prefilter to read coarser where a
        // sample stands for more of the sphere
        let mut levels = vec![panorama.clone()];
        while let Some(last) = levels.last()
            && (last.width > 1 || last.height > 1)
        {
            levels.push(last.halved());
        }
        let source = gpu.texture(&wgpu::TextureDescriptor {
            label: Some("environment panorama"),
            size: wgpu::Extent3d { width: panorama.width, height: panorama.height, depth_or_array_layers: 1 },
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (level, e) in levels.iter().enumerate() {
            let halves: Vec<u16> =
                e.pixels.iter().flat_map(|p| [to_half(p[0]), to_half(p[1]), to_half(p[2]), to_half(1.0)]).collect();
            gpu.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &source,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(&halves),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(e.width * 8),
                    rows_per_image: Some(e.height),
                },
                wgpu::Extent3d { width: e.width, height: e.height, depth_or_array_layers: 1 },
            );
        }
        let source_view = source.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("environment panorama"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        // the radiance cube, level by level and face by face
        let cube_format = if gpu.draws_half_floats() { CUBE } else { wgpu::TextureFormat::Rgba8Unorm };
        let cube = gpu.texture(&wgpu::TextureDescriptor {
            label: Some("environment radiance"),
            size: wgpu::Extent3d { width: CUBE_SIDE, height: CUBE_SIDE, depth_or_array_layers: 6 },
            mip_level_count: CUBE_LEVELS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: cube_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("prefilter"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("prefilter"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/prefilter.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("prefilter"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("prefilter"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_prefilter"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &radiance_constants(gpu),
                    ..Default::default()
                },
                targets: &[Some(wgpu::ColorTargetState {
                    format: cube_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let texels = (panorama.width * panorama.height) as f32;
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("prefilter") });
        for level in 0..CUBE_LEVELS {
            let side = (CUBE_SIDE >> level).max(1);
            let roughness = level as f32 / (CUBE_LEVELS - 1) as f32;
            for face in 0..6u32 {
                let uniform = crate::canvas::buffer_init(
                    device,
                    "prefilter",
                    bytemuck::bytes_of(&PrefilterUniform { face, side: side as f32, roughness, texels }),
                    wgpu::BufferUsages::UNIFORM,
                );
                let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("prefilter"),
                    layout: &layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&source_view) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
                    ],
                });
                let target = cube.create_view(&wgpu::TextureViewDescriptor {
                    label: Some("environment radiance face"),
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    base_array_layer: face,
                    array_layer_count: Some(1),
                    ..Default::default()
                });
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("prefilter"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &bind, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        gpu.queue.submit([encoder.finish()]);
        let cube_view = cube.create_view(&wgpu::TextureViewDescriptor {
            label: Some("environment radiance"),
            dimension: Some(wgpu::TextureViewDimension::Cube),
            ..Default::default()
        });

        // the split-sum table: scale and bias by n.v across and roughness down
        let table_data: Vec<u16> =
            brdf_table(TABLE_SIDE, TABLE_SAMPLES).iter().flat_map(|v| [to_half(v[0]), to_half(v[1])]).collect();
        let side = TABLE_SIDE as u32;
        let table = gpu.texture_with_data(
            &wgpu::TextureDescriptor {
                label: Some("brdf table"),
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rg16Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            bytemuck::cast_slice(&table_data),
        );
        let table_view = table.create_view(&wgpu::TextureViewDescriptor::default());
        Lighting { cube_view, _cube: cube, table_view, _table: table, sh }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Independent angular GGX PDF (Walter et al. eq. 33) and the existing
    /// filtered-importance-sampling footprint, against a diagnostic panorama
    /// whose levels, not its texel positions, carry known distinct colours.
    fn diagnostic_prefilter(level: u32, clipped: bool) -> [f64; 3] {
        if level == 0 {
            return [0.0, 0.0, 0.25];
        }
        let roughness = f64::from(level) / f64::from(CUBE_LEVELS - 1);
        let a2 = roughness.powi(4);
        let texels = f64::from(PANORAMA_WIDTH * (PANORAMA_WIDTH / 2));
        let mut red = 0.0;
        let mut green = 0.0;
        let mut total = 0.0;
        for i in 0..96u32 {
            let u = f64::from(i.reverse_bits()) / 4294967296.0;
            let tan2 = a2 * u / (1.0 - u);
            let cos2 = 1.0 / (1.0 + tan2);
            let nl = 2.0 * cos2 - 1.0;
            if nl <= 0.0 {
                continue;
            }
            let denom = std::f64::consts::PI * cos2.powi(2) * (a2 + tan2).powi(2);
            let d = a2 / if clipped { denom.max(1e-6) } else { denom };
            let sample = 1.0 / (96.0 * d / 4.0 + 1e-4);
            let texel = 4.0 * std::f64::consts::PI / texels;
            let lod = (0.5 * (sample / texel).log2() + 1.0).max(0.0);
            // Only level 1 is red, all coarser levels are green, and level 0
            // is neither. Blue is constant in every level. Linear mip sampling
            // interpolates the two adjacent levels (clamps beyond the last).
            red += (1.0 - (lod - 1.0).abs()).max(0.0) * nl;
            green += (lod - 1.0).clamp(0.0, 1.0) * nl;
            total += nl;
        }
        [red / total, green / total, 0.25]
    }

    #[test]
    fn actual_prefilter_ggx_pdf_reads_the_intended_panorama_levels() {
        let correct = diagnostic_prefilter(1, false);
        let former = diagnostic_prefilter(1, true);
        assert!((correct[0] - 0.0558260787).abs() < 1e-8, "{correct:?}");
        assert!((correct[1] - 0.9441739213).abs() < 1e-8, "{correct:?}");
        assert_eq!(former, [0.0, 1.0, 0.25]);
        for level in 2..CUBE_LEVELS {
            assert_eq!(diagnostic_prefilter(level, false), diagnostic_prefilter(level, true));
        }
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE PREFILTER PDF: no headless GPU (angular reference passed)");
        };
        let device = &gpu.device;
        // Same maximum 2:1 source size and half-float source storage as the
        // normal panorama path. The deliberately coded mip levels isolate
        // which level is fetched; this is not a claim about a real panorama.
        let width = PANORAMA_WIDTH;
        let height = width / 2;
        let levels = width.ilog2() + 1;
        let source = gpu.texture(&wgpu::TextureDescriptor {
            label: Some("prefilter PDF diagnostic panorama"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for level in 0..levels {
            let w = (width >> level).max(1);
            let h = (height >> level).max(1);
            let texel = [
                to_half(if level == 1 { 1.0 } else { 0.0 }),
                to_half(if level >= 2 { 1.0 } else { 0.0 }),
                to_half(0.25),
                to_half(1.0),
            ];
            let data = texel.repeat((w * h) as usize);
            gpu.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &source,
                    mip_level: level,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(&data),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 8), rows_per_image: Some(h) },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
        }
        let source_view = source.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("prefilter PDF diagnostic sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("actual prefilter shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/prefilter.wgsl").into()),
        });
        // Both actual cube encodings, where the hardware permits a half-float
        // render target. Execute the actual fragment entry point, not a copy
        // of its arithmetic in a test shader. The automatic layout binds the
        // same PrefilterUniform, panorama and filtering sampler.
        let encodings = [(wgpu::TextureFormat::Rgba8Unorm, CUBE_RGBM), (CUBE, 0.0)];
        for (format, rgbm) in encodings {
            if rgbm == 0.0 && !gpu.draws_half_floats() {
                continue;
            }
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("prefilter PDF diagnostic pipeline"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_full"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_prefilter"),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &[("RGBM", rgbm)],
                        ..Default::default()
                    },
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
            let layout = pipeline.get_bind_group_layout(0);
            for level in 0..CUBE_LEVELS {
                let side = (CUBE_SIDE >> level).max(1);
                let roughness = level as f32 / (CUBE_LEVELS - 1) as f32;
                let expected = diagnostic_prefilter(level, false);
                // The real face dimensions and pixel coordinates are used.
                // Scissor just the four central texels: the encoded levels
                // are constant in direction; all six face frames must agree.
                let at = side / 2 - 1;
                let target = gpu.texture(&wgpu::TextureDescriptor {
                    label: Some("prefilter PDF diagnostic face"),
                    size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
                let row = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
                let read = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("prefilter PDF diagnostic readback"),
                    size: u64::from(row) * 2,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                for face in 0..6 {
                    let uniform = crate::canvas::buffer_init(
                        device,
                        "prefilter PDF diagnostic",
                        bytemuck::bytes_of(&PrefilterUniform {
                            face,
                            side: side as f32,
                            roughness,
                            texels: (width * height) as f32,
                        }),
                        wgpu::BufferUsages::UNIFORM,
                    );
                    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("prefilter PDF diagnostic"),
                        layout: &layout,
                        entries: &[
                            wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(&source_view),
                            },
                            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
                        ],
                    });
                    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("prefilter PDF diagnostic pass"),
                    });
                    {
                        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("prefilter PDF diagnostic"),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: &target_view,
                                depth_slice: None,
                                resolve_target: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                    store: wgpu::StoreOp::Store,
                                },
                            })],
                            depth_stencil_attachment: None,
                            timestamp_writes: None,
                            occlusion_query_set: None,
                            multiview_mask: None,
                        });
                        pass.set_pipeline(&pipeline);
                        pass.set_bind_group(0, &bind, &[]);
                        pass.set_scissor_rect(at, at, 2, 2);
                        pass.draw(0..3, 0..1);
                    }
                    gpu.copy_texture_to_buffer(
                        &mut encoder,
                        wgpu::TexelCopyTextureInfo {
                            texture: &target,
                            mip_level: 0,
                            origin: wgpu::Origin3d { x: at, y: at, z: 0 },
                            aspect: wgpu::TextureAspect::All,
                        },
                        wgpu::TexelCopyBufferInfo {
                            buffer: &read,
                            layout: wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(row),
                                rows_per_image: Some(2),
                            },
                        },
                        wgpu::Extent3d { width: 2, height: 2, depth_or_array_layers: 1 },
                    );
                    gpu.queue.submit([encoder.finish()]);
                    let (tx, rx) = std::sync::mpsc::channel();
                    read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                        let _ = tx.send(r);
                    });
                    crate::poll(device, wgpu::PollType::wait_indefinitely()).unwrap();
                    rx.try_recv().unwrap().unwrap();
                    {
                        let bytes = read.slice(..).get_mapped_range().unwrap();
                        let bpp = if rgbm == 0.0 { 8 } else { 4 };
                        for y in 0..2 {
                            for x in 0..2 {
                                let start = y * row as usize + x * bpp;
                                let pixel = &bytes[start..start + bpp];
                                if rgbm == 0.0 {
                                    let half = |i: usize| u16::from_le_bytes([pixel[2 * i], pixel[2 * i + 1]]);
                                    assert_eq!(half(3), to_half(1.0));
                                    for (i, want) in expected.iter().enumerate() {
                                        // All expected values are nonnegative and at most one;
                                        // positive IEEE half bit patterns preserve their order.
                                        let lo = to_half((want - 0.004).max(0.0) as f32);
                                        let hi = to_half((want + 0.004).min(1.0) as f32);
                                        assert!(
                                            (lo..=hi).contains(&half(i)),
                                            "face {face}, level {level}, channel {i}: half {} not in {lo}..={hi}",
                                            half(i)
                                        );
                                    }
                                } else {
                                    let m = f64::from(pixel[3]) / 255.0 * rgbm;
                                    assert!(m > 0.0);
                                    for (i, want) in expected.iter().enumerate() {
                                        let found = f64::from(pixel[i]) / 255.0 * m;
                                        assert!(
                                            (found - want).abs() < 0.008,
                                            "face {face}, level {level}, channel {i}: {found} vs {want}"
                                        );
                                    }
                                }
                            }
                        }
                    }
                    read.unmap();
                }
            }
        }
        assert_eq!(gpu.errors(), 0);
        eprintln!("ACTUAL PREFILTER PDF NATIVE EXECUTED: all admitted levels and faces, correct minimum-roughness LOD");
    }
}
