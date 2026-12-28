//! Original, static familiar-shape adjustment. The painter sets both
//! roles; nothing is inferred from selection, appearance, or paint.
use egui::{Id, Rect, Ui, pos2, vec2};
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

/// Merge adjacent foreground cells into opaque spans using exact codes.
/// No texture or deliberate color interpolation is introduced; ordinary
/// rasterization at fractional display pixels still belongs to the UI.
fn paint(ui: &Ui, rect: Rect, plate: Plate, s: &Study) {
    ui.painter().rect_filled(rect, 0., srgb(of_hex(GROUND)));
    let cells = mask(plate);
    let step = rect.width() / SIDE as f32;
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
            let r = Rect::from_min_max(
                rect.min + vec2(start as f32 * step, y as f32 * step),
                rect.min + vec2(x as f32 * step, (y + 1) as f32 * step),
            );
            ui.painter().rect_filled(r, 0., fill);
        }
    }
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
        let size = ((width - 8.) / 2.).clamp(32., 124.);
        let plate = row(ui, width, size + 4.);
        let rects = [0.25, 0.75]
            .map(|f| Rect::from_center_size(pos2(plate.left() + f * width, plate.center().y), vec2(size, size)));
        #[cfg(test)]
        {
            self.hits.plates = Some(rects);
        }
        for (rect, role) in rects.into_iter().zip(order) {
            paint(ui, rect, role, &s);
        }
        line(ui, width, 17., tr("Equal areas; different contours, no texture."), 10.5, Weight::Regular);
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
            Shape::Rect(r) => fills.push((r.rect, r.fill)),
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
