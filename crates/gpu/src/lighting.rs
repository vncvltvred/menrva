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

/// The fixed split-sum integration is only a function of N·V, roughness
/// and the constants above, not the panorama or a GPU. Keep the exact
/// former half-word conversion once per process (16 KiB); every device
/// still owns and uploads its own texture. No GPU resource is shared here.
fn brdf_half_words_in(cache: &std::sync::OnceLock<Box<[u16]>>) -> &[u16] {
    cache.get_or_init(|| {
        let words: Vec<u16> =
            brdf_table(TABLE_SIDE, TABLE_SAMPLES).iter().flat_map(|v| [to_half(v[0]), to_half(v[1])]).collect();
        words.into_boxed_slice()
    })
}

fn brdf_half_table() -> &'static [u16] {
    static WORDS: std::sync::OnceLock<Box<[u16]>> = std::sync::OnceLock::new();
    brdf_half_words_in(&WORDS)
}

fn brdf_texture(gpu: &Gpu, words: &[u16]) -> wgpu::Texture {
    let side = TABLE_SIDE as u32;
    gpu.texture_with_data(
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
        bytemuck::cast_slice(words),
    )
}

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

/// As in Equirect::halved, both dimensions are halved down to at least one.
fn panorama_level_count(width: u32, height: u32) -> u32 {
    width.max(height).max(1).ilog2() + 1
}

/// Give each exact source level to its consumer in the original order. Only
/// the current RGB level and one local half-word scratch survive the upload;
/// the previous RGB level is released as soon as the next is made.
fn panorama_levels(mut e: Equirect, mut visit: impl FnMut(u32, u32, u32, &[u16])) {
    let mut halves = Vec::with_capacity(e.pixels.len() * 4);
    let mut level = 0;
    loop {
        halves.clear();
        halves.extend(e.pixels.iter().flat_map(|p| [to_half(p[0]), to_half(p[1]), to_half(p[2]), to_half(1.0)]));
        visit(level, e.width, e.height, &halves);
        if e.width <= 1 && e.height <= 1 {
            break;
        }
        e = e.halved();
        level += 1;
    }
}

fn panorama_texture(gpu: &Gpu, width: u32, height: u32, levels: u32) -> wgpu::Texture {
    gpu.texture(&wgpu::TextureDescriptor {
        label: Some("environment panorama"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn write_panorama_level(gpu: &Gpu, source: &wgpu::Texture, level: u32, width: u32, height: u32, halves: &[u16]) {
    gpu.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: source,
            mip_level: level,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(halves),
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 8), rows_per_image: Some(height) },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
}

fn upload_panorama(gpu: &Gpu, panorama: Equirect) -> wgpu::Texture {
    let source =
        panorama_texture(gpu, panorama.width, panorama.height, panorama_level_count(panorama.width, panorama.height));
    panorama_levels(panorama, |level, width, height, halves| {
        // Queue::write_texture copies these words to staging memory before
        // returning, so the next level may reuse the local CPU allocation.
        write_panorama_level(gpu, &source, level, width, height, halves);
    });
    source
}

// Keep the cold explicit upload bounded even for an unusually shaped HDR.
// A conventional 1024x512 panorama and its mip chain are under 6 MiB.
const MAX_AUTHORED_STAGING: u64 = 64 * 1024 * 1024;

fn encoded_rows(width: u32, height: u32, bytes_per_texel: u32) -> Option<(u32, u32, u64)> {
    if width == 0 || height == 0 || bytes_per_texel == 0 {
        return None;
    }
    let row = width.checked_mul(bytes_per_texel)?;
    let aligned = row.checked_add(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT - 1)? / wgpu::COPY_BYTES_PER_ROW_ALIGNMENT
        * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    Some((row, aligned, u64::from(aligned).checked_mul(u64::from(height))?))
}

/// Stage the exact original half words through mapped host memory, not a
/// separate, independently refusable Queue::write_texture operation. All
/// of these copies are in the command that proves the resulting lighting.
fn encode_input_level(
    gpu: &Gpu,
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::Texture,
    level: u32,
    width: u32,
    height: u32,
    words: &[u16],
    bytes_per_texel: u32,
) -> Result<(), crate::GpuError> {
    let error = || crate::GpuError::Readback("invalid authored lighting source layout".into()); // i18n: literal
    let (row, aligned, size) = encoded_rows(width, height, bytes_per_texel).ok_or_else(error)?;
    let bytes = bytemuck::cast_slice::<u16, u8>(words);
    if u64::try_from(bytes.len()).ok() != Some(u64::from(row) * u64::from(height))
        || size > gpu.device.limits().max_buffer_size
        || size > MAX_AUTHORED_STAGING
    {
        return Err(error());
    }
    let upload = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("authored lighting input"), // i18n: literal
        size,
        usage: wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: true,
    });
    {
        let mut mapped =
            upload.slice(..).get_mapped_range_mut().map_err(|e| crate::GpuError::Readback(e.to_string()))?;
        for (y, src) in bytes.chunks_exact(row as usize).enumerate() {
            let start = y * aligned as usize;
            mapped.slice(start..start + row as usize).copy_from_slice(src);
        }
    }
    upload.unmap();
    gpu.copy_buffer_to_texture(
        encoder,
        wgpu::TexelCopyBufferInfo {
            buffer: &upload,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(aligned),
                rows_per_image: Some(height),
            },
        },
        wgpu::TexelCopyTextureInfo {
            texture: target,
            mip_level: level,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    Ok(())
}

fn encode_panorama(
    gpu: &Gpu,
    encoder: &mut wgpu::CommandEncoder,
    panorama: Equirect,
) -> Result<wgpu::Texture, crate::GpuError> {
    let limits = gpu.device.limits();
    let levels = panorama_level_count(panorama.width, panorama.height);
    let mut bytes = (TABLE_SIDE * TABLE_SIDE * 4) as u64;
    for level in 0..levels {
        let w = (panorama.width >> level).max(1);
        let h = (panorama.height >> level).max(1);
        let size = encoded_rows(w, h, 8).map(|(_, _, size)| size).unwrap_or(u64::MAX);
        bytes = bytes.saturating_add(size);
        if size > limits.max_buffer_size || bytes > MAX_AUTHORED_STAGING {
            return Err(crate::GpuError::Readback("authored lighting exceeds bounded upload staging".into())); // i18n: literal
        }
    }
    if panorama.width == 0
        || panorama.height == 0
        || panorama.width > limits.max_texture_dimension_2d
        || panorama.height > limits.max_texture_dimension_2d
    {
        return Err(crate::GpuError::Readback("authored lighting exceeds texture dimensions".into())); // i18n: literal
    }
    let source = panorama_texture(gpu, panorama.width, panorama.height, levels);
    let mut result = Ok(());
    panorama_levels(panorama, |level, width, height, words| {
        if result.is_ok() {
            result = encode_input_level(gpu, encoder, &source, level, width, height, words, 8);
        }
    });
    result.map(|()| source)
}

fn encode_brdf(gpu: &Gpu, encoder: &mut wgpu::CommandEncoder) -> Result<wgpu::Texture, crate::GpuError> {
    let side = TABLE_SIDE as u32;
    let texture = gpu.texture(&wgpu::TextureDescriptor {
        label: Some("authored lighting table"), // i18n: literal
        size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rg16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    encode_input_level(gpu, encoder, &texture, 0, side, side, brdf_half_table(), 4)?;
    Ok(texture)
}

impl Lighting {
    /// The light of `panorama` (linear RGB).
    pub fn new(gpu: &Gpu, panorama: &Equirect) -> Lighting {
        Self::with_panorama_upload(gpu, panorama, upload_panorama)
    }

    fn with_panorama_upload(
        gpu: &Gpu,
        panorama: &Equirect,
        upload: impl FnOnce(&Gpu, Equirect) -> wgpu::Texture,
    ) -> Lighting {
        // Ordinary uploads have no checked staging step and cannot return a staging error.
        let Ok((lighting, ())) = Self::with_panorama_producer(
            gpu,
            panorama,
            |gpu, _, panorama| Ok::<_, std::convert::Infallible>(upload(gpu, panorama)),
            |_, _| Ok(None),
            |gpu, encoder| {
                gpu.queue.submit([encoder.finish()]);
            },
        );
        lighting
    }

    /// An explicitly chosen new environment is a candidate until its own
    /// radiance-face and mip passes are proved. This is the cold author
    /// action only, not an additional wait on an ordinary scene frame.
    /// Allocation/validation failures also prevent adopting the candidate.
    /// The regular neutral/sphere constructor retains its usual submit.
    pub fn new_proved(gpu: &Gpu, panorama: &Equirect) -> Result<Lighting, crate::GpuError> {
        gpu.checked(|| Self::candidate_produced(gpu, panorama))?
    }

    /// Used under the checked scope that also creates the candidate's
    /// eventual mesh bind group.
    pub(crate) fn candidate_produced(gpu: &Gpu, panorama: &Equirect) -> Result<Lighting, crate::GpuError> {
        let (candidate, proof) = Self::with_panorama_producer(
            gpu,
            panorama,
            encode_panorama,
            |gpu, encoder| encode_brdf(gpu, encoder).map(Some),
            Gpu::submit_proved,
        )?;
        proof.map(|()| candidate)
    }

    fn with_panorama_producer<T, E>(
        gpu: &Gpu,
        panorama: &Equirect,
        upload: impl FnOnce(&Gpu, &mut wgpu::CommandEncoder, Equirect) -> Result<wgpu::Texture, E>,
        stage_table: impl FnOnce(&Gpu, &mut wgpu::CommandEncoder) -> Result<Option<wgpu::Texture>, E>,
        publish: impl FnOnce(&Gpu, wgpu::CommandEncoder) -> T,
    ) -> Result<(Lighting, T), E> {
        let device = &gpu.device;
        let panorama = panorama.at_most(PANORAMA_WIDTH);
        let sh = panorama.irradiance_sh().map(|c| [c[0], c[1], c[2], 0.0]);
        let texels = (panorama.width * panorama.height) as f32;

        // the panorama with its own smaller levels, for the prefilter to read coarser where a
        // sample stands for more of the sphere
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("prefilter") });
        let source = upload(gpu, &mut encoder, panorama)?;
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
        let encoded_table = stage_table(gpu, &mut encoder)?;
        let production = publish(gpu, encoder);
        let cube_view = cube.create_view(&wgpu::TextureViewDescriptor {
            label: Some("environment radiance"),
            dimension: Some(wgpu::TextureViewDimension::Cube),
            ..Default::default()
        });

        // the split-sum table: scale and bias by n.v across and roughness down
        let table = encoded_table.unwrap_or_else(|| brdf_texture(gpu, brdf_half_table()));
        let table_view = table.create_view(&wgpu::TextureViewDescriptor::default());
        Ok((Lighting { cube_view, _cube: cube, table_view, _table: table, sh }, production))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Former exact full-stack producer. Keep its traversal and half-word
    // conversion independently of the streaming callback.
    fn former_panorama_levels(panorama: &Equirect) -> Vec<Equirect> {
        let mut levels = vec![panorama.clone()];
        while let Some(last) = levels.last()
            && (last.width > 1 || last.height > 1)
        {
            levels.push(last.halved());
        }
        levels
    }

    fn former_level_words(e: &Equirect) -> Vec<u16> {
        e.pixels.iter().flat_map(|p| [to_half(p[0]), to_half(p[1]), to_half(p[2]), to_half(1.0)]).collect()
    }

    fn former_panorama_upload(gpu: &Gpu, panorama: Equirect) -> wgpu::Texture {
        let levels = former_panorama_levels(&panorama);
        let source = panorama_texture(gpu, panorama.width, panorama.height, levels.len() as u32);
        for (level, e) in levels.iter().enumerate() {
            let halves = former_level_words(e);
            write_panorama_level(gpu, &source, level as u32, e.width, e.height, &halves);
        }
        source
    }

    fn patterned_panorama(width: u32, height: u32, phase: u32) -> Equirect {
        Equirect {
            width,
            height,
            pixels: (0..width * height)
                .map(|i| {
                    let (x, y) = (i % width, i / width);
                    [
                        ((x * 17 + y * 31 + phase * 7) % 47) as f32 / 13.0,
                        ((x * 29 + y * 11 + phase * 23) % 53) as f32 / 31.0,
                        ((x * 7 + y * 19 + phase * 13) % 59) as f32 / 27.0,
                    ]
                })
                .collect(),
        }
    }

    #[test]
    fn streamed_panorama_levels_match_every_former_half_word_and_keep_one_scratch() {
        // Count and shape, including dimensions not divisible by powers of
        // two, axes collapsing at different levels, and the full width cap.
        for width in 1u32..=129 {
            for height in 1u32..=129 {
                let (mut w, mut h, mut former) = (width, height, 1);
                while w > 1 || h > 1 {
                    w = (w / 2).max(1);
                    h = (h / 2).max(1);
                    former += 1;
                }
                assert_eq!(panorama_level_count(width, height), former);
            }
        }
        for (width, height) in
            [(1, 1), (1, 17), (17, 1), (3, 5), (8, 4), (37, 19), (9, 65), (9, 2051), (1024, 512), (2051, 9)]
        {
            // New same-sized owner on the second pass and return to the first. No
            // cross-panorama cache or stale scratch tail is admissible.
            let mut first_words = None;
            for phase in [1, 2, 1] {
                let input = patterned_panorama(width, height, phase);
                let panorama = input.at_most(PANORAMA_WIDTH);
                let expected = former_panorama_levels(&panorama);
                assert_eq!(panorama_level_count(panorama.width, panorama.height) as usize, expected.len());
                let mut count = 0;
                let mut allocation = None;
                panorama_levels(panorama, |level, w, h, words| {
                    assert_eq!(level as usize, count);
                    let e = &expected[count];
                    assert_eq!((w, h), (e.width, e.height));
                    assert_eq!(words.len(), (w * h * 4) as usize);
                    assert_eq!(
                        words,
                        former_level_words(e).as_slice(),
                        "{width}×{height}, phase {phase}, level {level}"
                    );
                    let address = words.as_ptr();
                    assert_eq!(*allocation.get_or_insert(address), address, "one local full-size scratch allocation");
                    if level == 0 {
                        if let Some(first) = first_words {
                            assert_ne!(words[..4], first, "same-sized different source must be encoded afresh");
                        }
                        first_words = Some(<[u16; 4]>::try_from(&words[..4]).unwrap());
                    }
                    count += 1;
                });
                assert_eq!(count, expected.len());
            }
        }
        // Explicit signed zero, subnormal, half-boundary, over-range and
        // non-finite CPU conversions are still the original to_half path.
        // These are not submitted as a physical environment to the GPU.
        let specials = Equirect {
            width: 3,
            height: 2,
            pixels: vec![
                [-0.0, f32::from_bits(1), 2.0f32.powi(-24)],
                [1.0 + 2.0f32.powi(-11), 65504.0, 70000.0],
                [f32::INFINITY, f32::NEG_INFINITY, f32::NAN],
                [0.25, 0.5, 1.0],
                [-1.0, -2.0, -3.0],
                [16.0, 32.0, 64.0],
            ],
        };
        let expected = former_panorama_levels(&specials);
        panorama_levels(specials, |level, _, _, words| {
            assert_eq!(words, former_level_words(&expected[level as usize]).as_slice());
        });
    }

    #[test]
    fn authored_input_rows_are_exact_and_bounded() {
        for width in 1..=1024 {
            for height in [1, 2, 19, 511, 512, 1024] {
                for bytes_per_texel in [4, 8] {
                    let (row, stride, total) = encoded_rows(width, height, bytes_per_texel).unwrap();
                    assert_eq!(row, width * bytes_per_texel);
                    assert_eq!(stride, ((row as u64).div_ceil(256) * 256) as u32);
                    assert_eq!(total, u64::from(stride) * u64::from(height));
                }
            }
        }
        assert!(encoded_rows(0, 1, 8).is_none());
        assert!(encoded_rows(1, 0, 8).is_none());
        assert!(encoded_rows(u32::MAX, 1, 8).is_none());
    }

    #[test]
    fn native_authored_input_level_uploads_exact_half_word_rows() {
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE AUTHORED LIGHTING INPUT COPIES GPU");
        };
        let check = |texture: &wgpu::Texture, level, width, height, words: &[u16], bytes_per_texel| {
            let (row, stride, bytes) = encoded_rows(width, height, bytes_per_texel).unwrap();
            let read = gpu.readback_buffer(bytes);
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            encode_input_level(&gpu, &mut enc, texture, level, width, height, words, bytes_per_texel).unwrap();
            let layout =
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: Some(height) };
            gpu.copy_texture_to_buffer(
                &mut enc,
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: level,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo { buffer: &read, layout },
                wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            );
            let mark = gpu.mark(&mut enc, &read, bytes).unwrap();
            gpu.queue.submit([enc.finish()]);
            let actual = crate::canvas::Readback::started(&gpu, read, bytes, row as usize, stride as usize, Some(mark))
                .pixels()
                .unwrap();
            assert_eq!(actual.as_slice(), bytemuck::cast_slice::<u16, u8>(words));
        };
        let panorama = patterned_panorama(37, 19, 2);
        let levels = panorama_level_count(panorama.width, panorama.height);
        let texture = gpu.texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: panorama.width, height: panorama.height, depth_or_array_layers: 1 },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        panorama_levels(panorama, |level, width, height, words| check(&texture, level, width, height, words, 8));
        let side = TABLE_SIDE as u32;
        let table = gpu.texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rg16Float,
            usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        check(&table, 0, side, side, brdf_half_table(), 4);
        assert_eq!(gpu.errors(), 0);
        eprintln!("NATIVE AUTHORED INPUT LEVELS EXECUTED: exact odd-size mip and BRDF half words");
    }

    #[test]
    fn native_authored_prefilter_requires_own_production_and_retries_exact_pixels() {
        use crate::MeshView;
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE PROVED ENVIRONMENT PREFILTER GPU");
        };
        let mesh = menrva_engine::mesh::read_obj(
            "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3 4/4\n",
            None,
        )
        .unwrap();
        let mut view = MeshView::with_samples(&gpu, &mesh, 32, wgpu::TextureFormat::Rgba8Unorm, 1);
        view.set_base(&gpu, 0, [0.75, 0.49, 0.31]);
        view.lights.clear();
        view.orbit = view.upright_orbit(0.0, 0.0, 6.0);
        view.set_material(&gpu, 0, 0.35, 1.0);
        view.show_environment(&gpu, true);
        let clear = [0.12, 0.18, 0.22, 0.0];
        let baseline = view.picture(&gpu, 81, 65, clear).unwrap();
        let panorama = patterned_panorama(37, 19, 1);
        gpu.refuse_work(true);
        let refused = view.set_environment_proved(&gpu, &panorama);
        gpu.refuse_work(false);
        assert!(refused.is_err(), "a completed queue submission is not proof of its 48 prefilter passes");
        assert_eq!(gpu.errors(), 0);
        assert_eq!(baseline, view.picture(&gpu, 81, 65, clear).unwrap());
        let recovered = Lighting::new_proved(&gpu, &panorama).unwrap();
        let regular = Lighting::new(&gpu, &panorama);
        assert_eq!(recovered.sh.map(|c| c.map(f32::to_bits)), regular.sh.map(|c| c.map(f32::to_bits)));
        let copy = |light: &Lighting| Lighting {
            cube_view: light.cube_view.clone(),
            _cube: light._cube.clone(),
            table_view: light.table_view.clone(),
            _table: light._table.clone(),
            sh: light.sh,
        };
        view.set_environment_proved(&gpu, &panorama).unwrap();
        let actual = view.picture(&gpu, 81, 65, clear).unwrap();
        assert_ne!(baseline, actual);
        view.set_lighting(&gpu, copy(&recovered));
        assert_eq!(actual, view.picture(&gpu, 81, 65, clear).unwrap());
        for (roughness, metallic, backdrop) in [(0.045, 1.0, true), (0.35, 1.0, false), (1.0, 0.0, true)] {
            view.set_material(&gpu, 0, roughness, metallic);
            view.show_environment(&gpu, backdrop);
            view.set_lighting(&gpu, copy(&regular));
            let expected = view.picture(&gpu, 81, 65, clear).unwrap();
            view.set_lighting(&gpu, copy(&recovered));
            assert_eq!(expected, view.picture(&gpu, 81, 65, clear).unwrap());
        }
        assert_eq!(gpu.errors(), 0);
        eprintln!(
            "NATIVE AUTHORED ENVIRONMENT PRODUCER EXECUTED: refused marker, exact SH and diffuse/specular/backdrop"
        );
    }

    #[test]
    fn streamed_panorama_preserves_actual_prefiltered_model_pixels() {
        use crate::MeshView;
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE STREAMED PANORAMA GPU");
        };
        let mesh = menrva_engine::mesh::read_obj(
            "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3 4/4\n",
            None,
        )
        .unwrap();
        let mut view = MeshView::with_samples(&gpu, &mesh, 32, wgpu::TextureFormat::Rgba8Unorm, 1);
        view.set_base(&gpu, 0, [0.75, 0.49, 0.31]);
        view.lights.clear();
        let panorama = patterned_panorama(37, 19, 1);
        let former = Lighting::with_panorama_upload(&gpu, &panorama, former_panorama_upload);
        let streamed = Lighting::new(&gpu, &panorama);
        assert_eq!(former.sh.map(|c| c.map(f32::to_bits)), streamed.sh.map(|c| c.map(f32::to_bits)));
        let copy = |light: &Lighting| Lighting {
            cube_view: light.cube_view.clone(),
            _cube: light._cube.clone(),
            table_view: light.table_view.clone(),
            _table: light._table.clone(),
            sh: light.sh,
        };
        let clear = [0.12, 0.18, 0.22, 0.0];
        view.show_environment(&gpu, false);
        view.set_material(&gpu, 0, 0.35, 1.0);
        view.orbit = view.upright_orbit(0.0, 0.0, 6.0);
        let default = view.picture(&gpu, 81, 65, clear).unwrap();
        view.set_lighting(&gpu, copy(&streamed));
        let lit = view.picture(&gpu, 81, 65, clear).unwrap();
        assert_ne!(default, lit, "the new environment actually contributes to rendered material");
        for roughness in [0.045, 0.35, 1.0] {
            for metallic in [0.0, 1.0] {
                view.set_material(&gpu, 0, roughness, metallic);
                for (yaw, pitch, w, h) in [(0.0, 0.0, 81, 65), (0.63, 0.29, 97, 71)] {
                    view.orbit = view.upright_orbit(yaw, pitch, 6.0);
                    for backdrop in [false, true] {
                        view.show_environment(&gpu, backdrop);
                        view.set_lighting(&gpu, copy(&former));
                        let a = view.picture(&gpu, w, h, clear).unwrap();
                        view.set_lighting(&gpu, copy(&streamed));
                        let b = view.picture(&gpu, w, h, clear).unwrap();
                        assert_eq!(a, b, "full RGBA {roughness}/{metallic}/{yaw}/{backdrop}");
                        assert!(b.as_chunks::<4>().0.iter().any(|&[_, _, _, a]| a == 255));
                    }
                }
            }
        }
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn fixed_brdf_half_table_matches_every_former_word_and_reuses_immutable_owner() {
        // Former exact CPU producer, deliberately not using the cached helper.
        let former: Vec<u16> =
            brdf_table(TABLE_SIDE, TABLE_SAMPLES).iter().flat_map(|v| [to_half(v[0]), to_half(v[1])]).collect();
        assert_eq!(former.len(), TABLE_SIDE * TABLE_SIDE * 2);
        let shared = brdf_half_table();
        assert_eq!(shared, former.as_slice());
        assert!(std::ptr::eq(shared, brdf_half_table()));
        assert_eq!(std::mem::size_of_val(shared), 16 * 1024);

        // Cold independent slot, with the actual producer and OnceLock
        // admission used by production. Multiple concurrent first callers
        // receive one immutable allocation, not separate computed tables.
        let cold = std::sync::OnceLock::new();
        let first = std::thread::scope(|scope| {
            let mut workers = Vec::new();
            for _ in 0..8 {
                let slot = &cold;
                workers.push(scope.spawn(move || {
                    let bytes = brdf_half_words_in(slot);
                    assert_eq!(bytes.len(), TABLE_SIDE * TABLE_SIDE * 2);
                    bytes.as_ptr() as usize
                }));
            }
            let ids: Vec<_> = workers.into_iter().map(|task| task.join().unwrap()).collect();
            assert!(ids.iter().all(|id| *id == ids[0]));
            ids[0]
        });
        assert_eq!(brdf_half_words_in(&cold).as_ptr() as usize, first);
        assert_eq!(brdf_half_words_in(&cold), former.as_slice());
    }

    #[test]
    fn cached_split_sum_table_preserves_actual_model_prefilter_lighting_pixels() {
        use crate::{MeshView, Orbit};
        let former: Vec<u16> =
            brdf_table(TABLE_SIDE, TABLE_SAMPLES).iter().flat_map(|v| [to_half(v[0]), to_half(v[1])]).collect();
        assert_eq!(brdf_half_table(), former.as_slice());
        let Ok(gpu) = Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE CACHED BRDF GPU (all exact half words checked)");
        };
        let mesh = menrva_engine::mesh::read_obj(
            "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3 4/4\n",
            None,
        )
        .unwrap();
        // The actual production model constructor makes its default
        // environment and requests the fixed lookup as usual.
        let mut view = MeshView::with_samples(&gpu, &mesh, 32, wgpu::TextureFormat::Rgba8Unorm, 1);
        view.set_base(&gpu, 0, [0.8, 0.55, 0.25]);
        view.lights.clear();
        view.show_environment(&gpu, false);
        // Real, nonuniform panorama. Its SH coefficients and prefiltered
        // radiance cube are not cached or changed by the lookup optimization.
        let panorama = Equirect {
            width: 8,
            height: 4,
            pixels: (0..32)
                .map(|i| {
                    let x = (i % 8) as f32;
                    let y = (i / 8) as f32;
                    [0.2 + x * 0.15, 0.3 + y * 0.3, 0.47 + (x + y) * 0.07]
                })
                .collect(),
        };
        let actual = Lighting::new(&gpu, &panorama);
        let old_table = brdf_texture(&gpu, &former);
        let old_view = old_table.create_view(&wgpu::TextureViewDescriptor::default());
        let zeros = vec![0u16; former.len()];
        let zero_table = brdf_texture(&gpu, &zeros);
        let zero_view = zero_table.create_view(&wgpu::TextureViewDescriptor::default());
        // The exact same real prefiltered cube/SH, camera, sampler and
        // renderer; exclusively choose the actual cached half-word upload,
        // or a fresh texture uploaded from the former CPU formula.
        let with_table = |table: &wgpu::Texture, table_view: &wgpu::TextureView| Lighting {
            cube_view: actual.cube_view.clone(),
            _cube: actual._cube.clone(),
            table_view: table_view.clone(),
            _table: table.clone(),
            sh: actual.sh,
        };
        let clear = [0.12, 0.18, 0.22, 0.0];
        for roughness in [0.045, 0.15, 0.35, 0.68, 1.0] {
            for metallic in [0.0, 0.65, 1.0] {
                view.set_material(&gpu, 0, roughness, metallic);
                for (yaw, pitch, w, h) in [(0.0, 0.0, 81, 65), (0.63, 0.29, 97, 71)] {
                    view.orbit = view.upright_orbit(yaw, pitch, 6.0);
                    view.set_lighting(&gpu, with_table(&old_table, &old_view));
                    let former = view.picture(&gpu, w, h, clear).unwrap();
                    view.set_lighting(&gpu, with_table(&actual._table, &actual.table_view));
                    let cached = view.picture(&gpu, w, h, clear).unwrap();
                    assert_eq!(former, cached, "full actual RGBA {roughness}/{metallic}/{yaw}");
                    assert!(cached.as_chunks::<4>().0.iter().any(|&[_, _, _, a]| a == 255), "real shaded geometry");
                }
            }
        }
        // A deliberately empty lookup, same actual cube/SH, must visibly
        // alter a metal surface lit by the environment. Not a vacuous
        // comparison of a backdrop or a branch that never reads the table.
        view.orbit = Orbit { target: [0.0; 3], rotation: Orbit::rotation_of(0.0, 0.0), distance: 6.0, fov: 0.9 };
        view.set_material(&gpu, 0, 0.35, 1.0);
        view.set_lighting(&gpu, with_table(&actual._table, &actual.table_view));
        let lit = view.picture(&gpu, 81, 65, clear).unwrap();
        view.set_lighting(&gpu, with_table(&zero_table, &zero_view));
        let missing = view.picture(&gpu, 81, 65, clear).unwrap();
        assert_ne!(lit, missing, "native specular environment lookup actually contributes");
        assert_eq!(gpu.errors(), 0);
    }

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
