//! Matched-area patterned surrounds, an optional static painter exercise.
use egui::{Id, Rect, Ui, pos2, vec2};
use menrva_core::{
    munsell::weave::{CELLS, Cell, Pattern, Pitch, SIDE, Study, study},
    tr,
};

use super::{
    choices, control, halves, label, line,
    plate_grid::{DevicePlate, paired},
    row, sample_label,
};
use crate::{
    colours::{of_hex, srgb},
    look::Weight,
};

#[derive(Default)]
pub(super) struct State {
    open: bool,
    pattern: Pattern,
    pitch: Pitch,
    #[cfg(test)]
    hits: Hits,
}
#[cfg(test)]
#[derive(Default)]
struct Hits {
    toggle: Option<Rect>,
    pattern: [Option<Rect>; 3],
    pitch: [Option<Rect>; 3],
    plates: Option<[Rect; 2]>,
    copy: Option<Rect>,
}

/// Opaque integer-device-pixel cells. Merge adjacent equal roles in
/// each row for a small untextured mesh with no feathered edges or
/// interpolation between different source sRGB codes.
fn paint(ui: &Ui, grid: DevicePlate<SIDE>, cells: &[Cell; CELLS], s: &Study) {
    let mut mesh = egui::Mesh::default();
    let [a, b, center] = s.rgb().map(|code| srgb(of_hex(code)));
    for (y, row) in cells.as_chunks::<SIDE>().0.iter().enumerate() {
        let mut x = 0;
        for run in row.chunk_by(|a, b| a == b) {
            let Some(role) = run.first() else { return };
            let color = match role {
                Cell::GroundA => a,
                Cell::GroundB => b,
                Cell::Center => center,
            };
            let left = x;
            x += run.len();
            mesh.add_colored_rect(grid.span(left, y, x, y + 1), color);
        }
    }
    ui.painter().add(egui::Shape::mesh(mesh));
}

impl State {
    pub(super) fn show(&mut self, ui: &mut Ui, width: f32, base: Id, ids: [usize; 3]) {
        #[cfg(test)]
        {
            self.hits = Hits::default();
        }
        let toggle = row(ui, width, 26.);
        #[cfg(test)]
        {
            self.hits.toggle = Some(toggle);
        }
        if control(ui, toggle, base.with("open"), tr("Patterned surround study"), self.open, true).clicked() {
            self.open = !self.open;
        }
        if !self.open {
            return;
        }
        line(ui, width, 17., tr("Same stored grounds A/B and staged center."), 10.5, Weight::Regular);
        for (i, (r, pattern)) in choices::<3>(row(ui, width, 26.)).into_iter().zip(Pattern::ALL).enumerate() {
            let name = match pattern {
                Pattern::Rows => tr("Rows"),
                Pattern::Columns => tr("Columns"),
                Pattern::Checker => tr("Checks"),
            };
            #[cfg(test)]
            {
                self.hits.pattern[i] = Some(r);
            }
            if control(ui, r, base.with(("pattern", i)), name, self.pattern == pattern, true).clicked() {
                self.pattern = pattern;
            }
        }
        for (i, (r, pitch)) in choices::<3>(row(ui, width, 26.)).into_iter().zip(Pitch::ALL).enumerate() {
            let name = match pitch {
                Pitch::Fine => tr("Fine"),
                Pitch::Medium => tr("Medium"),
                Pitch::Coarse => tr("Coarse"),
            };
            #[cfg(test)]
            {
                self.hits.pitch[i] = Some(r);
            }
            if control(ui, r, base.with(("pitch", i)), name, self.pitch == pitch, true).clicked() {
                self.pitch = pitch;
            }
        }
        let Some(s) = study(ids, self.pattern, self.pitch) else {
            line(ui, width, 17., tr("Choose displayable grounds and center."), 10.5, Weight::Medium);
            return;
        };
        let [left, right] = halves(row(ui, width, 17.));
        label(ui, left, tr("Split"), 11., Weight::Medium);
        label(ui, right, tr("Pattern"), 11., Weight::Medium);
        let complete = if let Some(grids) = paired::<SIDE>(ui, width) {
            #[cfg(test)]
            {
                self.hits.plates = Some(grids.map(DevicePlate::rect));
            }
            paint(ui, grids[0], s.split(), &s);
            paint(ui, grids[1], s.patterned(), &s);
            true
        } else {
            false
        };
        for (title, id) in [tr("Ground A"), tr("Ground B"), tr("Identical center")].into_iter().zip(ids) {
            sample_label(ui, width, title, id);
        }
        line(ui, width, 17., tr("Each plate: 64 A + 64 B + 16 center cells."), 10.5, Weight::Regular);
        line(
            ui,
            width,
            17.,
            if complete {
                tr("Equal area-weighted linear sRGB mean.")
            } else {
                tr("Nominal equal-cell mean; plates hidden.")
            },
            10.5,
            Weight::Medium,
        );
        let summary = row(ui, width, 22.);
        let patch = Rect::from_min_size(summary.min, vec2(20., 20.));
        ui.painter().rect_filled(patch, 2., srgb(of_hex(s.mean_preview())));
        label(
            ui,
            Rect::from_min_max(pos2(patch.right() + 4., summary.top()), summary.max),
            &format!("#{:06X} · {} {:.6}", s.mean_preview(), tr("Mean relative Y"), s.relative_y()),
            11.,
            Weight::Regular,
        );
        line(ui, width, 17., tr("Mean code is not predicted appearance."), 10.5, Weight::Regular);
        line(ui, width, 17., tr("No calibration, visibility or paint inference."), 10.5, Weight::Regular);
        let copy = row(ui, width, 26.);
        #[cfg(test)]
        {
            self.hits.copy = Some(copy);
        }
        if control(ui, copy, base.with("copy"), tr("Copy pattern receipt"), false, true).clicked() {
            ui.ctx().copy_text(s.receipt());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::plate_grid::{actual_fills, device_plates, native_pixels};
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, emath::TSTransform, pos2, vec2};
    use menrva_core::munsell::lookup_notation;
    #[test]
    fn patterned_surround_old_fractional_raster_changes_area_weighted_mean() {
        let ids = ["5G 5/2", "N 8/", "5R 5/2"].map(|v| lookup_notation(v).unwrap());
        let actual = study(ids, Pattern::Rows, Pitch::Fine).unwrap();
        // Actual old independent RectShape rounding at a 124px square
        // with a .25px origin. Geometry ties to exact source masks.
        let edge: [i32; SIDE + 1] = std::array::from_fn(|i| (0.25 + i as f32 * (124. / SIDE as f32)).round() as i32);
        let old_counts = |cells: &[Cell; CELLS]| {
            let mut counts = [0usize; 3];
            for (i, &cell) in cells.iter().enumerate() {
                let (x, y) = (i % SIDE, i / SIDE);
                counts[cell.index()] += ((edge[x + 1] - edge[x]) * (edge[y + 1] - edge[y])) as usize;
            }
            counts
        };
        let split = old_counts(actual.split());
        let pattern = old_counts(actual.patterned());
        assert_eq!(split, [6868, 6827, 1681]);
        assert_eq!(pattern, [6827, 6868, 1681]);
        let nominal_y = [0.19359348138527332, 0.5775804404296505, 0.19363960211566555];
        let mean = |counts: [usize; 3]| {
            counts.into_iter().zip(nominal_y).map(|(n, y)| n as f64 * y).sum::<f64>()
                / (counts.iter().sum::<usize>() as f64)
        };
        assert!((mean(split) - 0.36409013190190653).abs() < 1e-12);
        assert!((mean(pattern) - 0.36511403053099206).abs() < 1e-12);
        assert!((actual.relative_y() - 0.3642594765972623).abs() < 1e-12);
        let slots = [
            Rect::from_min_size(pos2(0.25, 0.25), vec2(124., 124.)),
            Rect::from_min_size(pos2(150.25, 0.25), vec2(124., 124.)),
        ];
        let grids = device_plates::<SIDE>(slots, 1., TSTransform::IDENTITY).unwrap();
        assert_eq!(grids.map(|g| g.pitch), [10, 10]);
        assert!((mean([6400, 6400, 1600]) - mean([64, 64, 16])).abs() < 1e-12);
        eprintln!("NATIVE PATTERNED SURROUND FORMER UNEQUAL RASTER AND NOMINAL LINEAR Y EXECUTED");
    }

    #[test]
    fn native_patterned_surround_all_layouts_exact_device_pixels_and_controls() {
        use menrva_gpu::Gpu;
        let gpu = Gpu::headless().expect("actual native GPU for patterned area comparison");
        let ids = ["5G 5/2", "N 8/", "5R 5/2"].map(|v| lookup_notation(v).unwrap());
        let size_points = vec2(420., 640.);
        let mut cases = Vec::new();
        for pattern in Pattern::ALL {
            for pitch in Pitch::ALL {
                cases.push((pattern, pitch, 1.25, TSTransform::new(vec2(11.375, 9.25), 0.9), 300., false));
            }
        }
        cases.push((Pattern::Checker, Pitch::Fine, 1., TSTransform::IDENTITY, 42., true));
        for (pattern, pitch, ppp, transform, width, one_pixel) in cases {
            let ctx = Context::default();
            crate::look::install_fonts_now(&ctx);
            let mut state = State { open: true, pattern, pitch, ..Default::default() };
            let mut raw =
                RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size_points)), ..Default::default() };
            raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(ppp);
            let out = ctx.run_ui(raw, |ui| {
                ui.ctx().set_transform_layer(ui.layer_id(), transform);
                state.show(ui, width, Id::unique("native weave device pixel grid"), ids);
            });
            assert_eq!(out.pixels_per_point, ppp);
            let rects = state.hits.plates.expect("complete matched-area pair");
            let actual = study(ids, state.pattern, state.pitch).unwrap();
            let (size, pixels) = native_pixels(&gpu, &ctx, out, size_points);
            let colors = actual.rgb().map(|c| srgb(of_hex(c)).to_array());
            assert!(colors[0] != colors[1] && colors[0] != colors[2] && colors[1] != colors[2]);
            let mut totals = [0usize; 3];
            for (i, (rect, cells)) in rects.into_iter().zip([actual.split(), actual.patterned()]).enumerate() {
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
                let pitch_px = side / SIDE;
                if one_pixel {
                    assert_eq!(pitch_px, 1);
                }
                let mut count = [0usize; 3];
                for y in 0..side {
                    for x in 0..side {
                        let role = cells[(y / pitch_px) * SIDE + x / pitch_px].index();
                        let want = colors[role];
                        let n = ((top + y) * size[0] as usize + left + x) * 4;
                        let pixel = &pixels[n..n + 4];
                        assert_eq!(pixel[3], 255);
                        assert!(
                            pixel[..3].iter().zip(want[..3].iter()).all(|(a, b)| a.abs_diff(*b) <= 1),
                            "{pattern:?}/{pitch:?} plate {i} cell pixel {x},{y}: {pixel:?}, wanted {want:?}"
                        );
                        count[role] += 1;
                    }
                }
                assert_eq!(count, [64, 64, 16].map(|n| n * pitch_px * pitch_px));
                if i == 0 {
                    totals = count;
                } else {
                    assert_eq!(count, totals);
                }
            }
            assert!((actual.relative_y() - 0.3642594765972623).abs() < 1e-12);
        }
        assert_eq!(gpu.errors(), 0);
        eprintln!("NATIVE PATTERNED SURROUND ALL NINE LAYOUTS AND ONE-PIXEL GRID ACTUAL WGPU READBACK EXECUTED");
    }

    #[test]
    fn native_patterned_surround_clipped_pair_refuses_partial_stimulus() {
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let ids = ["5G 5/2", "N 8/", "5R 5/2"].map(|v| lookup_notation(v).unwrap());
        let mut state = State { open: true, pattern: Pattern::Columns, pitch: Pitch::Medium, ..Default::default() };
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(420., 640.));
        let mut texture_frames = Vec::new();
        let mut observe = |out: &mut egui::FullOutput| {
            let set = std::mem::take(&mut out.textures_delta.set);
            let free = std::mem::take(&mut out.textures_delta.free);
            texture_frames.push((set, free));
            assert!(out.textures_delta.is_empty());
        };
        let mut initial = ctx.run_ui(RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| {
            state.show(ui, 300., Id::unique("native weave clipping"), ids)
        });
        observe(&mut initial);
        let clip = Rect::from_min_max(pos2(0., state.hits.plates.unwrap()[0].center().y), screen.max);
        let source = study(ids, state.pattern, state.pitch).unwrap().receipt();
        let mut clipped = ctx.run_ui(RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| {
            ui.set_clip_rect(clip);
            state.show(ui, 300., Id::unique("native weave clipping"), ids);
        });
        observe(&mut clipped);
        // There must be no source-color grid mesh at all, not merely a
        // missing test handle on a cropped stimulus.
        let mut clipped_fills = Vec::new();
        for shape in &clipped.shapes {
            actual_fills(&shape.shape, &mut clipped_fills);
        }
        let codes = study(ids, state.pattern, state.pitch).unwrap().rgb().map(|c| srgb(of_hex(c)));
        assert!(clipped_fills.iter().all(|(_, c)| !codes.contains(c)));
        assert!(state.hits.plates.is_none());
        let mut narrow = ctx.run_ui(RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| {
            state.show(ui, 30., Id::unique("native weave clipping"), ids)
        });
        observe(&mut narrow);
        assert!(state.hits.plates.is_none());
        let mut out = ctx.run_ui(RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| {
            state.show(ui, 300., Id::unique("native weave clipping"), ids)
        });
        observe(&mut out);
        assert!(state.hits.plates.is_some());
        let mut fills = Vec::new();
        for shape in &out.shapes {
            actual_fills(&shape.shape, &mut fills);
        }
        assert!(!fills.is_empty());
        assert_eq!(study(ids, state.pattern, state.pitch).unwrap().receipt(), source);
        assert_eq!(texture_frames.len(), 4);
        let atlas = egui::TextureId::default();
        let initial = texture_frames.first().and_then(|(set, _)| set.get(&atlas)).unwrap();
        let upload = initial.first().unwrap();
        assert!(upload.is_whole());
        let egui::ImageData::Color(image) = &upload.image;
        assert_eq!(image.pixels.first(), Some(&egui::Color32::WHITE));
        assert!(texture_frames.iter().all(|(_, free)| !free.contains(&atlas)));
        eprintln!("NATIVE PATTERNED SURROUND PARTIAL AND TOO-SMALL REFUSAL AND RESTORATION EXECUTED");
    }

    #[test]
    fn native_patterned_surround_actual_matched_rects_controls_copy_and_refusal() {
        let mut s = State::default();
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let ids = ["5G 5/2", "N 8/", "5R 5/2"].map(|v| lookup_notation(v).unwrap());
        let mut turn = 0;
        let mut texture_frames = Vec::new();
        let mut frame = |s: &mut State, ids, events| {
            turn += 1;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(650., 800.))),
                    time: Some(f64::from(turn) / 60.),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, 300., Id::unique("native weave"), ids),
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
        // Open the real collapsed panel, then change actual controls.
        let _ = frame(&mut s, ids, vec![]);
        let at = s.hits.toggle.unwrap().center();
        let _ = frame(&mut s, ids, pointer(at, true));
        let _ = frame(&mut s, ids, pointer(at, false));
        assert!(s.open);
        let verify = |s: &State, ids, out: &egui::FullOutput| {
            let actual = study(ids, s.pattern, s.pitch).unwrap();
            let rects = s.hits.plates.unwrap();
            let mut fills = vec![];
            for shape in &out.shapes {
                actual_fills(&shape.shape, &mut fills);
            }
            for (plate, cells) in rects.into_iter().zip([*actual.split(), *actual.patterned()]) {
                let step = plate.width() / SIDE as f32;
                for (i, cell) in cells.into_iter().enumerate() {
                    let center = plate.min + vec2((i % SIDE) as f32 + 0.5, (i / SIDE) as f32 + 0.5) * step;
                    let want = srgb(of_hex(actual.rgb()[cell.index()]));
                    assert_eq!(
                        fills
                            .iter()
                            .filter(|(p, c)| plate.contains_rect(*p) && p.contains(center) && *c == want)
                            .count(),
                        1,
                        "actual cell {i}"
                    );
                }
            }
            actual
        };
        let out = frame(&mut s, ids, vec![]);
        assert_eq!(verify(&s, ids, &out).pattern(), Pattern::Rows);
        let at = s.hits.pattern[2].unwrap().center();
        let _ = frame(&mut s, ids, pointer(at, true));
        let _ = frame(&mut s, ids, pointer(at, false));
        assert_eq!(s.pattern, Pattern::Checker);
        let at = s.hits.pitch[2].unwrap().center();
        let _ = frame(&mut s, ids, pointer(at, true));
        let _ = frame(&mut s, ids, pointer(at, false));
        assert_eq!(s.pitch, Pitch::Coarse);
        let out = frame(&mut s, ids, vec![]);
        let actual = verify(&s, ids, &out);
        let at = s.hits.copy.unwrap().center();
        let _ = frame(&mut s, ids, pointer(at, true));
        let out = frame(&mut s, ids, pointer(at, false));
        assert!(
            out.platform_output
                .commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t==&actual.receipt()))
        );
        let mut refused = ids;
        refused[2] = lookup_notation("7.5PB 1/38").unwrap();
        let _ = frame(&mut s, refused, vec![]);
        assert!(s.hits.plates.is_none() && s.hits.copy.is_none());
        let _ = frame(&mut s, ids, vec![]);
        assert!(s.hits.plates.is_some());
        assert_eq!((s.pattern, s.pitch), (Pattern::Checker, Pitch::Coarse));
        // Warmup, four press/release pairs, two inspections, refusal and recovery.
        assert_eq!(texture_frames.len(), 13);
        let atlas = egui::TextureId::default();
        let initial = texture_frames.first().and_then(|(set, _)| set.get(&atlas)).unwrap();
        let upload = initial.first().unwrap();
        assert!(upload.is_whole());
        let egui::ImageData::Color(image) = &upload.image;
        assert_eq!(image.pixels.first(), Some(&egui::Color32::WHITE));
        assert!(texture_frames.iter().all(|(_, free)| !free.contains(&atlas)));
        eprintln!("NATIVE PATTERNED SURROUND ACTUAL PLATES, INPUT AND COPY EXECUTED");
    }
}
