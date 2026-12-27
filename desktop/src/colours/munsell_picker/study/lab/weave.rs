//! Matched-area patterned surrounds, an optional static painter exercise.
use egui::{Id, Rect, Ui, pos2, vec2};
use menrva_core::{
    munsell::weave::{CELLS, Cell, Pattern, Pitch, SIDE, Study, study},
    tr,
};

use super::{choices, control, halves, label, line, row, sample_label};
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

fn cell_rect(r: Rect, index: usize) -> Rect {
    let step = r.width() / SIDE as f32;
    let (x, y) = ((index % SIDE) as f32, (index / SIDE) as f32);
    Rect::from_min_max(r.min + vec2(x * step, y * step), r.min + vec2((x + 1.) * step, (y + 1.) * step))
}
fn paint(ui: &Ui, rect: Rect, cells: &[Cell; CELLS], s: &Study) {
    for (i, &cell) in cells.iter().enumerate() {
        ui.painter().rect_filled(cell_rect(rect, i), 0., srgb(of_hex(s.rgb()[cell.index()])));
    }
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
        let size = ((width - 8.) / 2.).clamp(32., 124.);
        let plate = row(ui, width, size + 4.);
        let rects = [0.25, 0.75]
            .map(|f| Rect::from_center_size(pos2(plate.left() + f * width, plate.center().y), vec2(size, size)));
        #[cfg(test)]
        {
            self.hits.plates = Some(rects);
        }
        paint(ui, rects[0], s.split(), &s);
        paint(ui, rects[1], s.patterned(), &s);
        for (i, title) in [tr("Ground A"), tr("Ground B"), tr("Identical center")].into_iter().enumerate() {
            sample_label(ui, width, title, ids[i]);
        }
        line(ui, width, 17., tr("Each plate: 64 A + 64 B + 16 center cells."), 10.5, Weight::Regular);
        line(ui, width, 17., tr("Equal area-weighted linear sRGB mean."), 10.5, Weight::Medium);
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
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, RawInput, epaint::Shape};
    use menrva_core::munsell::lookup_notation;
    #[test]
    fn native_patterned_surround_actual_matched_rects_controls_copy_and_refusal() {
        let mut s = State::default();
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let ids = ["5G 5/2", "N 8/", "5R 5/2"].map(|v| lookup_notation(v).unwrap());
        let mut turn = 0;
        let mut frame = |s: &mut State, ids, events| {
            turn += 1;
            ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(650., 800.))),
                    time: Some(f64::from(turn) / 60.),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, 300., Id::new("native weave"), ids),
            )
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
            fn collect(shape: &Shape, fills: &mut Vec<(Rect, egui::Color32)>) {
                match shape {
                    Shape::Rect(r) => fills.push((r.rect, r.fill)),
                    Shape::Vec(children) => children.iter().for_each(|s| collect(s, fills)),
                    _ => {}
                }
            }
            let mut fills = vec![];
            for shape in &out.shapes {
                collect(&shape.shape, &mut fills);
            }
            for (plate, cells) in rects.into_iter().zip([*actual.split(), *actual.patterned()]) {
                for (i, cell) in cells.into_iter().enumerate() {
                    let r = cell_rect(plate, i);
                    let want = srgb(of_hex(actual.rgb()[cell.index()]));
                    assert_eq!(fills.iter().filter(|(p, c)| *p == r && *c == want).count(), 1, "actual cell {i}");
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
        eprintln!("NATIVE PATTERNED SURROUND ACTUAL PLATES, INPUT AND COPY EXECUTED");
    }
}
