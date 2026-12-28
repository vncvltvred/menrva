//! Original, static familiar-shape adjustment. The painter sets both
//! roles; nothing is inferred from selection, appearance, or paint.
use egui::{Id, Pos2, Rect, Ui, emath::TSTransform, pos2, vec2};
use menrva_core::{
    munsell::memory_colour::{GROUND, LIGHTNESS, LIMIT, Plate, SIDE, Study, mask, study},
    tr,
};

use super::{choices, control, halves, label, line, row};
use crate::{
    colours::{of_hex, srgb},
    look::Weight,
};

pub(super) struct State {
    open: bool,
    lightness: u8,
    ab: [[i8; 2]; 2],
    editing: Plate,
    swapped: bool,
    reveal: bool,
    #[cfg(test)]
    hits: Hits,
}
impl Default for State {
    fn default() -> Self {
        Self {
            open: false,
            lightness: 60,
            ab: [[0; 2]; 2],
            editing: Plate::Fruit,
            swapped: false,
            reveal: false,
            #[cfg(test)]
            hits: Hits::default(),
        }
    }
}
#[cfg(test)]
#[derive(Default)]
struct Hits {
    toggle: Option<Rect>,
    lightness: [Option<Rect>; 3],
    editing: [Option<Rect>; 2],
    step: [Option<Rect>; 4],
    swap: Option<Rect>,
    reset: Option<Rect>,
    reveal: Option<Rect>,
    copy: Option<Rect>,
    plates: Option<[Rect; 2]>,
}

fn name(plate: Plate) -> &'static str {
    match plate {
        Plate::Fruit => tr("Banana silhouette"),
        Plate::Geometric => tr("Geometric control"),
    }
}

/// One cell has an integer number of actual device pixels on each axis.
/// All boundaries are derived from the same physical origin and pitch,
/// not rounded independently from a fractional logical-cell width.
#[derive(Clone, Copy, Debug)]
struct DevicePlate {
    origin: [i32; 2],
    pitch: i32,
    ppp: f32,
    to_local: TSTransform,
}
impl DevicePlate {
    fn device_point(self, x: usize, y: usize) -> Pos2 {
        pos2((self.origin[0] + x as i32 * self.pitch) as f32, (self.origin[1] + y as i32 * self.pitch) as f32)
    }
    fn point(self, x: usize, y: usize) -> Pos2 {
        self.to_local * (self.device_point(x, y) / self.ppp)
    }
    fn span(self, left: usize, top: usize, right: usize, bottom: usize) -> Rect {
        Rect::from_min_max(self.point(left, top), self.point(right, bottom))
    }
    fn rect(self) -> Rect {
        self.span(0, 0, SIDE, SIDE)
    }
}

/// The largest common whole-pixel cell pitch that fits both desired slots
/// after the actual panel/floating layer transform and device density.
/// Inward-rounded slot boundaries keep the study clear of neighbors.
fn device_plates(slots: [Rect; 2], ppp: f32, to_window: TSTransform) -> Option<[DevicePlate; 2]> {
    if !ppp.is_finite()
        || ppp <= 0.
        || !to_window.scaling.is_finite()
        || to_window.scaling <= 0.
        || !to_window.translation.is_finite()
    {
        return None;
    }
    let mut bounds = [[[0i32; 2]; 2]; 2];
    for (i, slot) in slots.into_iter().enumerate() {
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
        bounds[i] =
            [[edges[0].ceil() as i32, edges[1].ceil() as i32], [edges[2].floor() as i32, edges[3].floor() as i32]];
    }
    let pitch = bounds.iter().flat_map(|b| (0..2).map(move |i| b[1][i] - b[0][i])).min()? / SIDE as i32;
    if pitch < 1 {
        return None;
    }
    let side = pitch * SIDE as i32;
    let to_local = to_window.inverse();
    let grids = bounds.map(|b| DevicePlate {
        origin: std::array::from_fn(|i| (b[0][i] + b[1][i] - side).div_euclid(2)),
        pitch,
        ppp,
        to_local,
    });
    // The native compositor will apply the forward transform again to
    // these f32 vertices. Every unique edge must round-trip well inside
    // the half-pixel gap to the nearest sample center, even at fractional
    // scale/translation. Do not promise equal pixel area if it cannot.
    for g in grids {
        for i in 0..=SIDE {
            for (x, y) in [(i, 0), (0, i), (i, SIDE), (SIDE, i)] {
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

/// The exact nominal ground and foreground codes enter one untextured
/// opaque mesh. Unlike the previous RectShape spans, epaint does not
/// independently round or feather these quads (or turn one-pixel rows
/// into antialiased line segments). No texture or color interpolation.
fn paint(ui: &Ui, grid: DevicePlate, plate: Plate, s: &Study) {
    let mut mesh = egui::Mesh::default();
    mesh.add_colored_rect(grid.rect(), srgb(of_hex(GROUND)));
    let cells = mask(plate);
    let fill = srgb(of_hex(s.sample(plate).rgb()));
    for y in 0..SIDE {
        let mut x = 0;
        while x < SIDE {
            if !cells[y * SIDE + x] {
                x += 1;
                continue;
            }
            let start = x;
            while x < SIDE && cells[y * SIDE + x] {
                x += 1;
            }
            mesh.add_colored_rect(grid.span(start, y, x, y + 1), fill);
        }
    }
    ui.painter().add(egui::Shape::mesh(mesh));
}
impl State {
    fn order(&self) -> [Plate; 2] {
        if self.swapped { [Plate::Geometric, Plate::Fruit] } else { Plate::ALL }
    }
    fn result(&self) -> Option<Study> {
        study(self.lightness, self.ab[0], self.ab[1])
    }
    pub(super) fn show(&mut self, ui: &mut Ui, width: f32, base: Id) {
        #[cfg(test)]
        {
            self.hits = Hits::default();
        }
        let toggle = row(ui, width, 26.);
        #[cfg(test)]
        {
            self.hits.toggle = Some(toggle);
        }
        if control(ui, toggle, base.with("open"), tr("Familiar shape neutral adjustment"), self.open, true).clicked() {
            self.open = !self.open;
        }
        if !self.open {
            return;
        }

        line(ui, width, 17., tr("Adjust each shape until it looks gray to you."), 10.5, Weight::Medium);
        line(ui, width, 17., tr("Same target L* and fixed neutral ground."), 10.5, Weight::Regular);
        for (i, (r, l)) in choices::<3>(row(ui, width, 26.)).into_iter().zip(LIGHTNESS).enumerate() {
            #[cfg(test)]
            {
                self.hits.lightness[i] = Some(r);
            }
            let title = format!("L* {l}"); // i18n: literal — scientific symbol and numeric setting.
            if control(ui, r, base.with(("lightness", i)), &title, self.lightness == l, true).clicked() {
                self.lightness = l;
            }
        }
        for (i, (r, plate)) in halves(row(ui, width, 26.)).into_iter().zip(Plate::ALL).enumerate() {
            #[cfg(test)]
            {
                self.hits.editing[i] = Some(r);
            }
            let title = match plate {
                Plate::Fruit => tr("Adjust fruit"),
                Plate::Geometric => tr("Adjust control"),
            };
            if control(ui, r, base.with(("editing", i)), title, self.editing == plate, true).clicked() {
                self.editing = plate;
            }
        }
        for (i, (r, (axis, delta, title, hint))) in choices::<4>(row(ui, width, 26.))
            .into_iter()
            .zip([
                (0, -1, "−a*", tr("Step toward green")),
                (0, 1, "+a*", tr("Step toward red")),
                (1, -1, "−b*", tr("Step toward blue")),
                (1, 1, "+b*", tr("Step toward yellow")),
            ])
            .enumerate()
        {
            #[cfg(test)]
            {
                self.hits.step[i] = Some(r);
            }
            let ab = &mut self.ab[self.editing.index()];
            let next = (ab[axis] + delta).clamp(-LIMIT, LIMIT);
            if control(ui, r, base.with(("step", i)), title, false, next != ab[axis]).on_hover_text(hint).clicked() {
                ab[axis] = next;
            }
        }
        let [reset, swap] = halves(row(ui, width, 26.));
        #[cfg(test)]
        {
            self.hits.reset = Some(reset);
            self.hits.swap = Some(swap);
        }
        let ab = &mut self.ab[self.editing.index()];
        if control(ui, reset, base.with("reset"), tr("Reset active to neutral"), false, *ab != [0; 2]).clicked() {
            *ab = [0; 2];
        }
        if control(ui, swap, base.with("swap"), tr("Swap positions"), self.swapped, true).clicked() {
            self.swapped = !self.swapped;
        }
        let Some(s) = self.result() else {
            line(ui, width, 17., tr("Nominal display color unavailable."), 10.5, Weight::Medium);
            return;
        };
        let order = self.order();
        for (r, plate) in halves(row(ui, width, 17.)).into_iter().zip(order) {
            label(ui, r, name(plate), 10.5, Weight::Medium);
        }
        // Compact/scrolling panels must be able to show both full plates
        // at once. Avoid the old 32-point minimum overlapping narrow
        // slots, and fit the plate to the actual scroll viewport.
        let size = ((width - 8.) / 2.).min(124.).min(ui.clip_rect().height() - 4.).max(0.);
        let plate = row(ui, width, (size + 4.).max(17.));
        let rects = [0.25, 0.75]
            .map(|f| Rect::from_center_size(pos2(plate.left() + f * width, plate.center().y), vec2(size, size)));
        let to_window = ui.ctx().layer_transform_to_global(ui.layer_id()).unwrap_or_default();
        let grids = device_plates(rects, ui.ctx().pixels_per_point(), to_window);
        let note = match grids {
            Some(grids) if grids.iter().all(|g| ui.clip_rect().contains_rect(g.rect())) => {
                #[cfg(test)]
                {
                    self.hits.plates = Some(grids.map(DevicePlate::rect));
                }
                for (grid, role) in grids.into_iter().zip(order) {
                    paint(ui, grid, role, &s);
                }
                Some(tr("Equal whole-pixel cell areas; different contours, no texture."))
            }
            Some(_) => {
                // While scrolling, a clipped mask may expose a different
                // foreground area. Wait until both complete plates fit
                // the visible region rather than showing a false control.
                let msg = tr("Scroll both complete plates into view.");
                label(ui, plate, msg, 10.5, Weight::Regular);
                None
            }
            None => {
                let msg = tr("Enlarge the panel to fit both whole-pixel cell grids.");
                label(ui, plate, msg, 10.5, Weight::Regular);
                None
            }
        };
        if let Some(note) = note {
            line(ui, width, 17., note, 10.5, Weight::Regular);
        } else {
            let _ = row(ui, width, 17.);
        }
        let [reveal, copy] = halves(row(ui, width, 26.));
        #[cfg(test)]
        {
            self.hits.reveal = Some(reveal);
            self.hits.copy = Some(copy);
        }
        let title = if self.reveal { tr("Hide settings") } else { tr("Reveal settings") };
        if control(ui, reveal, base.with("reveal"), title, self.reveal, true).clicked() {
            self.reveal = !self.reveal;
        }
        if control(ui, copy, base.with("copy"), tr("Copy adjustment"), false, true).clicked() {
            ui.ctx().copy_text(s.receipt(order[0]));
        }
        if self.reveal {
            line(ui, width, 17., tr("CIELAB D65 target vs quantized sRGB8 code"), 10.5, Weight::Medium);
            for role in Plate::ALL {
                let sample = s.sample(role);
                let [l, a, b] = sample.target();
                let [dl, da, db] = sample.displayed_lab();
                line(ui, width, 17., &format!("{} · #{:06X}", name(role), sample.rgb()), 10.5, Weight::Medium);
                line(ui, width, 17., &format!("{}: {l}, {a}, {b}", tr("Target L*a*b*")), 10.5, Weight::Regular);
                line(
                    ui,
                    width,
                    17.,
                    &format!("{}: {dl:.4}, {da:.4}, {db:.4}", tr("Code L*a*b*")),
                    10.5,
                    Weight::Regular,
                );
            }
            let [a, b] = s.difference();
            line(
                ui,
                width,
                17.,
                &format!("{}: Δa* {a:+} · Δb* {b:+}", tr("Fruit − control target")),
                10.5,
                Weight::Regular,
            );
        }
        line(ui, width, 17., tr("Simplified shapes; no expected shift or score."), 10.5, Weight::Regular);
        line(ui, width, 17., tr("Not calibrated or a change to your paint."), 10.5, Weight::Regular);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colours::{Colours, Mode};
    use egui::{Context, Event, Modifiers, PointerButton, RawInput, epaint::Shape};
    use menrva_core::{
        CanvasSession,
        munsell::{chips, lookup_notation},
    };

    fn actual_fills(shape: &Shape, fills: &mut Vec<(Rect, egui::Color32)>) {
        match shape {
            Shape::Mesh(mesh) => {
                for v in mesh.vertices.chunks_exact(4) {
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
            Shape::Vec(children) => children.iter().for_each(|s| actual_fills(s, fills)),
            _ => {}
        }
    }

    fn verify_plate(s: &State, out: &egui::FullOutput) {
        let mut fills = Vec::new();
        for shape in &out.shapes {
            actual_fills(&shape.shape, &mut fills);
        }
        let study = s.result().unwrap();
        for (rect, role) in s.hits.plates.unwrap().into_iter().zip(s.order()) {
            let foreground = srgb(of_hex(study.sample(role).rgb()));
            let ground = srgb(of_hex(GROUND));
            assert_eq!(fills.iter().filter(|(r, c)| *r == rect && *c == ground).count(), 1);
            let mut count = 0;
            for (i, wanted) in mask(role).into_iter().enumerate() {
                let step = rect.width() / SIDE as f32;
                let p = rect.min + vec2((i % SIDE) as f32 + 0.5, (i / SIDE) as f32 + 0.5) * step;
                // Actual foreground spans over the actual opaque ground.
                let hits =
                    fills.iter().filter(|(r, c)| rect.contains_rect(*r) && *c == foreground && r.contains(p)).count();
                assert_eq!(hits, usize::from(wanted), "actual cell {i}");
                count += hits;
            }
            assert_eq!(count, menrva_core::munsell::memory_colour::FOREGROUND);
        }
    }

    #[test]
    fn familiar_shape_device_grid_exact_legacy_raster_mismatch_and_room() {
        use menrva_core::munsell::memory_colour::FOREGROUND;
        // Pinned epaint rounds the former filled RectShape edges
        // independently. At the old ordinary 124 pixel square this
        // uneven 24-cell partition creates different actual areas.
        let edges: [i32; SIDE + 1] = std::array::from_fn(|i| (i as f32 * (124. / SIDE as f32)).round() as i32);
        let former = |role| {
            mask(role)
                .into_iter()
                .enumerate()
                .filter(|(_, on)| *on)
                .map(|(i, _)| {
                    let x = i % SIDE;
                    let y = i / SIDE;
                    (edges[x + 1] - edges[x]) * (edges[y + 1] - edges[y])
                })
                .sum::<i32>()
        };
        assert_eq!(Plate::ALL.map(former), [3363, 3384]);
        let slots = [
            Rect::from_min_size(pos2(10., 20.), vec2(124., 124.)),
            Rect::from_min_size(pos2(160., 20.), vec2(124., 124.)),
        ];
        let whole = device_plates(slots, 1., TSTransform::IDENTITY).unwrap();
        assert_eq!(whole.map(|g| g.pitch), [5, 5]);
        assert_eq!(FOREGROUND * whole[0].pitch as usize * whole[0].pitch as usize, 3150);
        for (ppp, transform) in
            [(1.25, TSTransform::new(vec2(13.375, 7.44), 0.9)), (2., TSTransform::new(vec2(2.25, 8.125), 1.15))]
        {
            let grids = device_plates(slots, ppp, transform).unwrap();
            assert_eq!(grids[0].pitch, grids[1].pitch);
            for g in grids {
                for i in 0..=SIDE {
                    // The actual forward transform will return the
                    // intended integer edges, safely away from centers.
                    for (x, y) in [(i, 0), (0, i), (i, SIDE), (SIDE, i)] {
                        let got = (transform * g.point(x, y)) * ppp;
                        let want = g.device_point(x, y);
                        assert!((got.x - want.x).abs() < 0.001 && (got.y - want.y).abs() < 0.001);
                    }
                }
            }
        }
        let tiny = slots.map(|r| Rect::from_min_size(r.min, vec2(23., 23.)));
        assert!(device_plates(tiny, 1., TSTransform::IDENTITY).is_none());
        assert!(device_plates(slots, 0., TSTransform::IDENTITY).is_none());
        assert!(device_plates(slots, 1., TSTransform::from_scaling(-1.)).is_none());
        assert!(device_plates([slots[0], slots[0]], 1., TSTransform::IDENTITY).is_none());
        eprintln!("NATIVE FAMILIAR SHAPE EXACT DEVICE GRID AND FORMER UNEQUAL RASTER GEOMETRY EXECUTED");
    }

    #[test]
    fn native_familiar_shape_device_pixels_exact_areas_and_nominal_codes() {
        use menrva_core::munsell::memory_colour::{CELLS, FOREGROUND};
        use menrva_gpu::{Gpu, wgpu};
        let gpu = Gpu::headless().expect("actual native GPU for device-pixel comparison");
        let size_points = vec2(520., 760.);
        for (ppp, transform, width, swapped, one_pixel) in [
            (1., TSTransform::IDENTITY, 300., false, false),
            (1.25, TSTransform::new(vec2(13.375, 7.44), 0.9), 300., true, false),
            (1., TSTransform::new(vec2(7.25, 9.5), 0.9), 76., false, true),
        ] {
            let ctx = Context::default();
            crate::look::install_fonts_now(&ctx);
            let mut state = State { open: true, ab: [[4, -12], [-6, 4]], swapped, ..State::default() };
            let mut raw =
                RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size_points)), ..Default::default() };
            // Real monitor density, not a deferred egui zoom change
            // which replaces the first pass's screen_rect.
            raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(ppp);
            // Actual Study UI owner with the same persistent layer-transform
            // mechanism used by docked and floating panels.
            let mut out = ctx.run_ui(raw, |ui| {
                ui.ctx().set_transform_layer(ui.layer_id(), transform);
                state.show(ui, width, Id::new("native familiar pixel grid"));
            });
            assert_eq!(out.pixels_per_point, ppp);
            let rects = state.hits.plates.expect("both whole plates must be reachable");
            let size = [(size_points.x * ppp).round() as u32, (size_points.y * ppp).round() as u32];
            let format = wgpu::TextureFormat::Rgba8Unorm;
            let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("native familiar shape equal pixels"),
                size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let mut renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
            for (id, deltas) in std::mem::take(&mut out.textures_delta.set) {
                for delta in &deltas {
                    crate::interface_pass::upload(&mut renderer, &gpu, id, delta);
                }
            }
            let jobs = ctx.tessellate(out.shapes, ppp);
            let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: size, pixels_per_point: ppp };
            let view = target.create_view(&Default::default());
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            let uploads = crate::interface_pass::record(
                &mut renderer,
                &gpu,
                &mut encoder,
                &view,
                wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                &jobs,
                &screen,
            )
            .expect("native interface mesh rendering");
            gpu.queue.submit(uploads.into_iter().chain([encoder.finish()]));
            let pixels = menrva_gpu::read_texture(&gpu, &target, size[0], size[1]).unwrap();
            let mut counts = [0usize; 2];
            let study = state.result().unwrap();
            for (i, (rect, role)) in rects.into_iter().zip(state.order()).enumerate() {
                let global = transform.mul_rect(rect);
                let [left, top, right, bottom] =
                    [global.left(), global.top(), global.right(), global.bottom()].map(|n| {
                        let px = n * ppp;
                        assert!((px - px.round()).abs() < 0.001);
                        px.round() as usize
                    });
                assert!(right <= size[0] as usize && bottom <= size[1] as usize);
                let side = right - left;
                assert_eq!(bottom - top, side);
                assert!(side > 0 && side % SIDE == 0);
                let pitch = side / SIDE;
                if one_pixel {
                    assert_eq!(pitch, 1);
                }
                let mask = mask(role);
                let ground = srgb(of_hex(GROUND)).to_array();
                let foreground = srgb(of_hex(study.sample(role).rgb())).to_array();
                assert_ne!(ground, foreground);
                let mut actual = [0usize; 2];
                for y in 0..side {
                    for x in 0..side {
                        let expected_foreground = mask[(y / pitch) * SIDE + x / pitch];
                        let want = if expected_foreground { foreground } else { ground };
                        let index = ((top + y) * size[0] as usize + left + x) * 4;
                        let actual_pixel = &pixels[index..index + 4];
                        // Production renderer enables global 8-bit dithering.
                        // Tolerance one code value only, not a mixed boundary.
                        assert_eq!(actual_pixel[3], 255);
                        assert!(
                            actual_pixel[..3].iter().zip(want[..3].iter()).all(|(a, b)| a.abs_diff(*b) <= 1),
                            "role {role:?} at {x},{y}: {actual_pixel:?}, wanted {want:?}"
                        );
                        actual[usize::from(expected_foreground)] += 1;
                    }
                }
                assert_eq!(actual, [(CELLS - FOREGROUND) * pitch * pitch, FOREGROUND * pitch * pitch]);
                counts[i] = actual[1];
            }
            assert_eq!(counts[0], counts[1], "equal actual foreground pixels in both complete plates");
        }
        assert_eq!(gpu.errors(), 0);
        eprintln!("NATIVE FAMILIAR SHAPE ACTUAL WGPU READBACK MATCHED FOREGROUND AND BACKGROUND PIXEL COUNTS EXECUTED");
    }

    #[test]
    fn native_context_familiar_shape_actual_input_plates_copy_no_brush_commit() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let session = CanvasSession::new(32, 32);
        let mut colours = Colours::default();
        colours.mode = Mode::Munsell;
        let current = 0x35547B;
        colours.set_rgb(&session, current);
        session.set_brush_opacity(0.37);
        let before = (session.color(), session.info().opacity, colours.history.colours(), colours.palettes.list());
        let candidate = lookup_notation("5R 5/2").unwrap();
        colours.munsell.sync(current);
        colours.munsell.candidate = Some(candidate);
        let mut turn = 0;
        let mut frame = |colours: &mut Colours, events| {
            turn += 1;
            ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(700., 1200.))),
                    time: Some(f64::from(turn) / 60.),
                    events,
                    ..Default::default()
                },
                |ui| colours.munsell.context_lab(ui, 300., Id::new("familiar shape context"), candidate, current),
            )
        };
        let pointer = |at, pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        macro_rules! click {
            ($field:expr) => {{
                let state = &colours.munsell.study.context.memory;
                let at = ($field)(state).unwrap().center();
                let _ = frame(&mut colours, pointer(at, true));
                frame(&mut colours, pointer(at, false))
            }};
        }
        let _ = frame(&mut colours, vec![]);
        assert!(!colours.munsell.study.context.memory.open);
        let grounds = (colours.munsell.study.context.a, colours.munsell.study.context.b);
        let out = click!(|s: &State| s.hits.toggle);
        verify_plate(&colours.munsell.study.context.memory, &out);
        assert!(!colours.munsell.study.context.memory.reveal);
        for _ in 0..8 {
            let _ = click!(|s: &State| s.hits.step[2]);
        }
        let s = &colours.munsell.study.context.memory;
        assert_eq!(s.ab, [[0, -8], [0, 0]]);
        assert_eq!(s.result().unwrap().sample(Plate::Fruit).rgb(), 0x89919E);
        let _ = click!(|s: &State| s.hits.editing[1]);
        for _ in 0..4 {
            let _ = click!(|s: &State| s.hits.step[1]);
            let _ = click!(|s: &State| s.hits.step[3]);
        }
        let out = click!(|s: &State| s.hits.swap);
        let s = &colours.munsell.study.context.memory;
        assert_eq!(s.order(), [Plate::Geometric, Plate::Fruit]);
        assert_eq!(s.ab, [[0, -8], [4, 4]]);
        assert_eq!(s.result().unwrap().sample(Plate::Geometric).rgb(), 0x9B8E8A);
        verify_plate(s, &out);
        let _ = click!(|s: &State| s.hits.reveal);
        assert!(colours.munsell.study.context.memory.reveal);
        let out = click!(|s: &State| s.hits.copy);
        let expected = colours.munsell.study.context.memory.result().unwrap().receipt(Plate::Geometric);
        assert!(
            out.platform_output
                .commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == &expected))
        );
        for _ in 0..18 {
            let _ = click!(|s: &State| s.hits.step[1]);
        }
        assert_eq!(colours.munsell.study.context.memory.ab[1], [LIMIT, 4]);
        let _ = click!(|s: &State| s.hits.reset);
        assert_eq!(colours.munsell.study.context.memory.ab, [[0, -8], [0, 0]]);
        let out = click!(|s: &State| s.hits.lightness[2]);
        let s = &colours.munsell.study.context.memory;
        assert_eq!(s.lightness, 70);
        assert_eq!(s.result().unwrap().sample(Plate::Fruit).target(), [70, 0, -8]);
        assert_eq!(s.result().unwrap().sample(Plate::Geometric).target(), [70, 0, 0]);
        verify_plate(s, &out);
        let _ = click!(|s: &State| s.hits.toggle);
        assert!(!colours.munsell.study.context.memory.open);
        let _ = click!(|s: &State| s.hits.toggle);
        assert_eq!(colours.munsell.study.context.memory.ab, [[0, -8], [0, 0]]);
        assert_eq!((colours.munsell.study.context.a, colours.munsell.study.context.b), grounds);
        assert_eq!((colours.munsell.current, colours.munsell.candidate), (Some(current), Some(candidate)));
        assert_eq!(chips()[candidate].rgb, 0x8A7573);
        assert_eq!(
            (session.color(), session.info().opacity, colours.history.colours(), colours.palettes.list()),
            before
        );
        eprintln!("NATIVE CONTEXT FAMILIAR SHAPE ACTUAL INPUT, EXACT PLATES, COPY AND NONCOMMIT EXECUTED");
    }
}
