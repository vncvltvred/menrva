//! Shared renderer for complete, matched-area integer device-pixel grids.
//! Used by the two static Context Lab experiments, not a monitor proof.
use egui::{Pos2, Rect, Ui, emath::TSTransform, pos2, vec2};
use menrva_core::tr;

use super::{label, row};
use crate::look::Weight;

/// One cell has an integer number of actual device pixels on each axis.
/// All boundaries are derived from the same physical origin and pitch,
/// not rounded independently from a fractional logical-cell width.
#[derive(Clone, Copy, Debug)]
pub(super) struct DevicePlate<const N: usize> {
    origin: [i32; 2],
    pub(super) pitch: i32,
    ppp: f32,
    to_local: TSTransform,
}
impl<const N: usize> DevicePlate<N> {
    pub(super) fn device_point(self, x: usize, y: usize) -> Pos2 {
        pos2((self.origin[0] + x as i32 * self.pitch) as f32, (self.origin[1] + y as i32 * self.pitch) as f32)
    }
    pub(super) fn point(self, x: usize, y: usize) -> Pos2 {
        self.to_local * (self.device_point(x, y) / self.ppp)
    }
    pub(super) fn span(self, left: usize, top: usize, right: usize, bottom: usize) -> Rect {
        Rect::from_min_max(self.point(left, top), self.point(right, bottom))
    }
    pub(super) fn rect(self) -> Rect {
        self.span(0, 0, N, N)
    }
}

/// The largest common whole-pixel cell pitch that fits both desired slots
/// after the actual panel/floating layer transform and device density.
/// Inward-rounded slot boundaries keep the study clear of neighbors.
pub(super) fn device_plates<const N: usize>(
    slots: [Rect; 2],
    ppp: f32,
    to_window: TSTransform,
) -> Option<[DevicePlate<N>; 2]> {
    if !ppp.is_finite()
        || ppp <= 0.
        || !to_window.scaling.is_finite()
        || to_window.scaling <= 0.
        || !to_window.translation.is_finite()
    {
        return None;
    }
    let mut bounds = [[[0i32; 2]; 2]; 2];
    for (bound, slot) in bounds.iter_mut().zip(slots) {
        if !slot.is_positive() || !slot.is_finite() {
            return None;
        }
        let r = to_window.mul_rect(slot);
        let edges = [r.min.x * ppp, r.min.y * ppp, r.max.x * ppp, r.max.y * ppp];
        // Representability guard for the integer physical grid in f32,
        // not an experiment-dependent maximum screen size.
        if !edges.into_iter().all(|v| v.is_finite() && v.abs() <= 8_388_608.) {
            return None;
        }
        *bound = [[edges[0].ceil() as i32, edges[1].ceil() as i32], [edges[2].floor() as i32, edges[3].floor() as i32]];
    }
    let count = i32::try_from(N).ok()?;
    let pitch = bounds.iter().flat_map(|&[[x0, y0], [x1, y1]]| [x1 - x0, y1 - y0]).min()?.checked_div(count)?;
    if pitch < 1 {
        return None;
    }
    let side = pitch * count;
    let to_local = to_window.inverse();
    let grids = bounds.map(|[[x0, y0], [x1, y1]]| DevicePlate {
        origin: [(x0 + x1 - side).div_euclid(2), (y0 + y1 - side).div_euclid(2)],
        pitch,
        ppp,
        to_local,
    });
    // The native compositor will apply the forward transform again to
    // these f32 vertices. Every unique edge must round-trip well inside
    // the half-pixel gap to the nearest sample center, even at fractional
    // scale/translation. Do not promise equal pixel area if it cannot.
    for g in grids {
        for i in 0..=N {
            for (x, y) in [(i, 0), (0, i), (i, N), (N, i)] {
                let got = (to_window * g.point(x, y)) * ppp;
                let expected = g.device_point(x, y);
                if !((got.x - expected.x).abs() < 0.25 && (got.y - expected.y).abs() < 0.25) {
                    return None;
                }
            }
        }
    }
    if grids[0].origin[0] + side > grids[1].origin[0] {
        return None;
    }
    Some(grids)
}

/// Reserve the same row whether displayed or temporarily unavailable.
/// A partially clipped comparison no longer depicts its mathematical
/// source weighting, so show guidance rather than cropped stimuli.
pub(super) fn paired<const N: usize>(ui: &mut Ui, width: f32) -> Option<[DevicePlate<N>; 2]> {
    let size = ((width - 8.) / 2.).min(124.).min(ui.clip_rect().height() - 4.).max(0.);
    let plate = row(ui, width, (size + 4.).max(17.));
    let slots = [0.25, 0.75]
        .map(|f| Rect::from_center_size(pos2(plate.left() + f * width, plate.center().y), vec2(size, size)));
    let to_window = ui.ctx().layer_transform_to_global(ui.layer_id()).unwrap_or_default();
    match device_plates::<N>(slots, ui.ctx().pixels_per_point(), to_window) {
        Some(grids) if grids.iter().all(|g| ui.clip_rect().contains_rect(g.rect())) => Some(grids),
        Some(_) => {
            label(ui, plate, tr("Scroll both complete plates into view."), 10.5, Weight::Regular);
            None
        }
        None => {
            label(ui, plate, tr("Enlarge the panel to fit both whole-pixel cell grids."), 10.5, Weight::Regular);
            None
        }
    }
}

#[cfg(test)]
pub(super) fn actual_fills(shape: &egui::Shape, fills: &mut Vec<(Rect, egui::Color32)>) {
    match shape {
        egui::Shape::Mesh(mesh) => {
            for v in mesh.vertices.as_chunks::<4>().0 {
                if v.iter().all(|p| p.color == v[0].color && p.uv == egui::epaint::WHITE_UV)
                    && v[1].pos.y == v[0].pos.y
                    && v[2].pos.x == v[0].pos.x
                    && v[3].pos.x == v[1].pos.x
                    && v[3].pos.y == v[2].pos.y
                {
                    fills.push((Rect::from_min_max(v[0].pos, v[3].pos), v[0].color));
                }
            }
        }
        egui::Shape::Vec(children) => children.iter().for_each(|s| actual_fills(s, fills)),
        _ => {}
    }
}

#[cfg(test)]
pub(super) fn native_pixels(
    gpu: &menrva_gpu::Gpu,
    ctx: &egui::Context,
    mut out: egui::FullOutput,
    size_points: egui::Vec2,
) -> ([u32; 2], Vec<u8>) {
    use menrva_gpu::wgpu;
    let sets = std::mem::take(&mut out.textures_delta.set);
    let frees = std::mem::take(&mut out.textures_delta.free);
    assert!(out.textures_delta.is_empty());
    let ppp = out.pixels_per_point;
    let size = [(size_points.x * ppp).round() as u32, (size_points.y * ppp).round() as u32];
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("native matched area study pixels"), // i18n: literal — internal GPU test label.
        size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let mut renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
    for (id, deltas) in sets {
        for delta in &deltas {
            crate::interface_pass::upload(&mut renderer, gpu, id, delta);
        }
    }
    let jobs = ctx.tessellate(out.shapes, ppp);
    let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: size, pixels_per_point: ppp };
    let view = target.create_view(&Default::default());
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    let uploads = crate::interface_pass::record(
        &mut renderer,
        gpu,
        &mut encoder,
        &view,
        wgpu::LoadOp::Clear(wgpu::Color::BLACK),
        &jobs,
        &screen,
    )
    .expect("native interface mesh rendering"); // i18n: literal — native test diagnostic.
    gpu.queue.submit(uploads.into_iter().chain([encoder.finish()]));
    let pixels = menrva_gpu::read_texture(gpu, &target, size[0], size[1]).unwrap();
    for id in frees {
        renderer.free_texture(&id);
    }
    (size, pixels)
}
