//! Original, static familiar-shape adjustment. The painter sets both
//! roles; nothing is inferred from selection, appearance, or paint.
#[cfg(test)]
use egui::Rect;
use egui::{Id, Ui};
use menrva_core::{
    munsell::memory_colour::{GROUND, LIGHTNESS, LIMIT, Plate, SIDE, Study, mask, study},
    tr,
};

use super::{
    choices, control, halves, label, line,
    plate_grid::{DevicePlate, paired},
    row,
};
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

/// The exact nominal ground and foreground codes enter one untextured
/// opaque mesh. Unlike the previous RectShape spans, epaint does not
/// independently round or feather these quads (or turn one-pixel rows
/// into antialiased line segments). No texture or color interpolation.
fn paint(ui: &Ui, grid: DevicePlate<SIDE>, plate: Plate, s: &Study) {
    let mut mesh = egui::Mesh::default();
    mesh.add_colored_rect(grid.rect(), srgb(of_hex(GROUND)));
    let cells = mask(plate);
    let fill = srgb(of_hex(s.sample(plate).rgb()));
    for (y, row) in cells.as_chunks::<SIDE>().0.iter().enumerate() {
        let mut x = 0;
        for run in row.chunk_by(|a, b| a == b) {
            let start = x;
            x += run.len();
            if let [true, ..] = run {
                mesh.add_colored_rect(grid.span(start, y, x, y + 1), fill);
            }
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
        let Some(ab) = self.ab.get_mut(self.editing.index()) else { return };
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
            let Some(component) = ab.get_mut(axis) else { return };
            let next = (*component + delta).clamp(-LIMIT, LIMIT);
            if control(ui, r, base.with(("step", i)), title, false, next != *component).on_hover_text(hint).clicked() {
                *component = next;
            }
        }
        let [reset, swap] = halves(row(ui, width, 26.));
        #[cfg(test)]
        {
            self.hits.reset = Some(reset);
            self.hits.swap = Some(swap);
        }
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
        if let Some(grids) = paired::<SIDE>(ui, width) {
            #[cfg(test)]
            {
                self.hits.plates = Some(grids.map(DevicePlate::rect));
            }
            for (grid, role) in grids.into_iter().zip(order) {
                paint(ui, grid, role, &s);
            }
            line(
                ui,
                width,
                17.,
                tr("Equal whole-pixel cell areas; different contours, no texture."),
                10.5,
                Weight::Regular,
            );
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
    use super::super::plate_grid::{actual_fills, device_plates, native_pixels};
    use super::*;
    use crate::colours::{Colours, Mode};
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, emath::TSTransform, pos2, vec2};
    use menrva_core::{
        CanvasSession,
        munsell::{chips, lookup_notation},
    };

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
        let whole = device_plates::<SIDE>(slots, 1., TSTransform::IDENTITY).unwrap();
        assert_eq!(whole.map(|g| g.pitch), [5, 5]);
        assert_eq!(FOREGROUND * whole[0].pitch as usize * whole[0].pitch as usize, 3150);
        for (ppp, transform) in
            [(1.25, TSTransform::new(vec2(13.375, 7.44), 0.9)), (2., TSTransform::new(vec2(2.25, 8.125), 1.15))]
        {
            let grids = device_plates::<SIDE>(slots, ppp, transform).unwrap();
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
        assert!(device_plates::<SIDE>(tiny, 1., TSTransform::IDENTITY).is_none());
        assert!(device_plates::<SIDE>(slots, 0., TSTransform::IDENTITY).is_none());
        assert!(device_plates::<SIDE>(slots, 1., TSTransform::from_scaling(-1.)).is_none());
        assert!(device_plates::<SIDE>([slots[0], slots[0]], 1., TSTransform::IDENTITY).is_none());
        eprintln!("NATIVE FAMILIAR SHAPE EXACT DEVICE GRID AND FORMER UNEQUAL RASTER GEOMETRY EXECUTED");
    }

    #[test]
    fn native_familiar_shape_device_pixels_exact_areas_and_nominal_codes() {
        use menrva_core::munsell::memory_colour::{CELLS, FOREGROUND};
        use menrva_gpu::Gpu;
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
            let out = ctx.run_ui(raw, |ui| {
                ui.ctx().set_transform_layer(ui.layer_id(), transform);
                state.show(ui, width, Id::unique("native familiar pixel grid"));
            });
            assert_eq!(out.pixels_per_point, ppp);
            let rects = state.hits.plates.expect("both whole plates must be reachable");
            let (size, pixels) = native_pixels(&gpu, &ctx, out, size_points);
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
        let mut colours = Colours { mode: Mode::Munsell, ..Default::default() };
        let current = 0x35547B;
        colours.set_rgb(&session, current);
        session.set_brush_opacity(0.37);
        let before = (session.color(), session.info().opacity, colours.history.colours(), colours.palettes.list());
        let candidate = lookup_notation("5R 5/2").unwrap();
        colours.munsell.sync(current);
        colours.munsell.candidate = Some(candidate);
        let mut turn = 0;
        let mut texture_frames = Vec::new();
        let mut frame = |colours: &mut Colours, events| {
            turn += 1;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(700., 1200.))),
                    time: Some(f64::from(turn) / 60.),
                    events,
                    ..Default::default()
                },
                |ui| colours.munsell.context_lab(ui, 300., Id::unique("familiar shape context"), candidate, current),
            );
            // Keep the texture commands for each input frame alongside the shapes and clipboard evidence.
            let set = std::mem::take(&mut out.textures_delta.set);
            let free = std::mem::take(&mut out.textures_delta.free);
            texture_frames.push((set, free));
            assert!(out.textures_delta.is_empty());
            out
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
        // One warmup and 43 press/release pairs.
        assert_eq!(texture_frames.len(), 87);
        let atlas = egui::TextureId::default();
        let initial = texture_frames.first().and_then(|(set, _)| set.get(&atlas)).unwrap();
        let upload = initial.first().unwrap();
        assert!(upload.is_whole());
        let egui::ImageData::Color(image) = &upload.image;
        assert_eq!(image.pixels.first(), Some(&egui::Color32::WHITE));
        assert!(texture_frames.iter().all(|(_, free)| !free.contains(&atlas)));
        eprintln!("NATIVE CONTEXT FAMILIAR SHAPE ACTUAL INPUT, EXACT PLATES, COPY AND NONCOMMIT EXECUTED");
    }
}
