//! Equal-Y, original numerical chroma-path study. Actual staged atlas
//! identity is the source; derived screen codes are display-only.
use egui::{Id, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use menrva_core::{
    munsell::{
        chips,
        hue_paths::{PRESETS, Path, Study, study},
        notation,
    },
    tr,
};

use super::{control, label, line, row};
use crate::{
    colours::{of_hex, srgb},
    look::{Weight, argb},
    panel::PANEL_TITLE,
};

pub(super) struct State {
    open: bool,
    percent: u8,
    #[cfg(test)]
    hits: Hits,
}
impl Default for State {
    fn default() -> Self {
        Self {
            open: false,
            percent: 50,
            #[cfg(test)]
            hits: Hits::default(),
        }
    }
}
#[cfg(test)]
#[derive(Default)]
struct Hits {
    toggle: Option<Rect>,
    preset: [Option<Rect>; 5],
    minor: [Option<Rect>; 2],
    plates: Option<[Rect; 2]>,
    copy: Option<Rect>,
}

fn halves(r: Rect) -> [Rect; 2] {
    let w = (r.width() - 2.) / 2.;
    [
        Rect::from_min_size(r.min, vec2(w, r.height())),
        Rect::from_min_size(pos2(r.right() - w, r.top()), vec2(w, r.height())),
    ]
}
fn choices<const N: usize>(r: Rect) -> [Rect; N] {
    let w = r.width() / N as f32;
    std::array::from_fn(|i| Rect::from_min_size(pos2(r.left() + w * i as f32, r.top()), vec2(w - 1., r.height())))
}
fn title(path: Path) -> &'static str {
    match path {
        Path::LinearLight => tr("Linear light"),
        Path::FixedLabHue => tr("Fixed Lab hue"),
    }
}

impl State {
    pub(super) fn show(&mut self, ui: &mut Ui, width: f32, base: Id, source: usize) {
        #[cfg(test)]
        {
            self.hits = Hits::default();
        }
        let toggle = row(ui, width, 26.);
        #[cfg(test)]
        {
            self.hits.toggle = Some(toggle);
        }
        if control(ui, toggle, base.with("open"), tr("Equal-Y chroma paths"), self.open, true).clicked() {
            self.open = !self.open;
        }
        if !self.open {
            return;
        }
        let Some(chip) = chips().get(source) else {
            return;
        };
        let source_label = format!("{} · {}", tr("Staged"), notation(chip));
        line(ui, width, 17., &source_label, 11., Weight::Medium);
        if !chip.in_gamut {
            line(ui, width, 17., tr("Outside-sRGB reference; no derived samples."), 10.5, Weight::Medium);
            return;
        }
        if chip.hue.is_none() {
            line(ui, width, 17., tr("Neutral source has no defined hue."), 10.5, Weight::Medium);
            return;
        }
        line(ui, width, 17., &format!("{} · #{:06X}", tr("Source display RGB"), chip.rgb), 10.5, Weight::Regular);
        line(ui, width, 17., tr("Atlas display code, not renotation XYZ."), 10.5, Weight::Regular);
        line(ui, width, 17., tr("Fraction toward same-Y neutral"), 10.5, Weight::Medium);
        for (i, (r, percent)) in choices::<5>(row(ui, width, 26.)).into_iter().zip(PRESETS).enumerate() {
            #[cfg(test)]
            {
                self.hits.preset[i] = Some(r);
            }
            let name = format!("{percent}%");
            if control(ui, r, base.with(("preset", i)), &name, self.percent == percent, true).clicked() {
                self.percent = percent;
            }
        }
        let [less, center, more] = choices::<3>(row(ui, width, 26.));
        #[cfg(test)]
        {
            self.hits.minor = [Some(less), Some(more)];
        }
        if control(ui, less, base.with("less"), "−1%", false, self.percent > 0).clicked() {
            self.percent -= 1;
        }
        if control(ui, more, base.with("more"), "+1%", false, self.percent < 100).clicked() {
            self.percent += 1;
        }
        label(ui, center, &format!("{}%", self.percent), 12., Weight::Medium);
        let Some(s) = study(source, self.percent) else {
            line(ui, width, 17., tr("Numerical paths unavailable."), 10.5, Weight::Medium);
            return;
        };
        let source_l = s.source_lab()[0];
        line(
            ui,
            width,
            17.,
            &format!("{} · L* {:.6} · Y {:.6}", tr("Shared target"), source_l, s.source_y()),
            10.5,
            Weight::Regular,
        );
        for (r, path) in halves(row(ui, width, 17.)).into_iter().zip(Path::ALL) {
            label(ui, r, title(path), 11., Weight::Medium);
        }
        let plates = halves(row(ui, width, 52.));
        #[cfg(test)]
        {
            self.hits.plates = Some(plates);
        }
        for (r, path) in plates.into_iter().zip(Path::ALL) {
            if let Some(c) = s.sample(path).code {
                ui.painter().rect_filled(r, 0., srgb(of_hex(c.rgb)));
            } else {
                // The numerical path remains visible; never draw a
                // clipped code for an inadmissible target.
                ui.painter().rect_stroke(r, 0., Stroke::new(1., argb(PANEL_TITLE)), StrokeKind::Inside);
                label(ui, r, tr("Outside sRGB"), 10.5, Weight::Medium);
            }
        }
        for (r, path) in halves(row(ui, width, 17.)).into_iter().zip(Path::ALL) {
            let value = s.sample(path).code.map_or_else(|| tr("No preview").to_owned(), |c| format!("#{:06X}", c.rgb));
            label(ui, r, &value, 11., Weight::Medium);
        }
        fn pair(
            ui: &mut Ui,
            width: f32,
            s: &Study,
            field: &str,
            value: impl Fn(menrva_core::munsell::hue_paths::Sample) -> String,
        ) {
            line(ui, width, 15., field, 10.5, Weight::Regular);
            for (r, path) in halves(row(ui, width, 17.)).into_iter().zip(Path::ALL) {
                label(ui, r, &value(s.sample(path)), 11., Weight::Medium);
            }
        }
        pair(ui, width, &s, tr("Target chroma C*"), |v| format!("{:.6}", v.chroma()));
        pair(ui, width, &s, tr("Target Lab hue (degrees)"), |v| v.hue_text());
        pair(ui, width, &s, tr("Target hue shift from source (degrees)"), |v| v.drift_text());
        pair(ui, width, &s, tr("Before quantization · linear Y"), |v| format!("{:.9}", v.relative_y));
        pair(ui, width, &s, tr("Actual RGB8 code Y"), |v| {
            v.code.map_or_else(|| "—".to_owned(), |c| format!("{:.9}", c.relative_y))
        });
        line(ui, width, 17., tr("RGB8 quantization can change L*, C* and hue."), 10.5, Weight::Regular);
        line(ui, width, 17., tr("Derived colors, not new Munsell references."), 10.5, Weight::Regular);
        line(ui, width, 17., tr("No observer hue prediction or paint mixing."), 10.5, Weight::Regular);
        let copy = row(ui, width, 26.);
        #[cfg(test)]
        {
            self.hits.copy = Some(copy);
        }
        if control(ui, copy, base.with("copy"), tr("Copy path samples"), false, true).clicked() {
            ui.ctx().copy_text(s.receipt());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colours::{Colours, Mode};
    use egui::{Context, Event, Modifiers, PointerButton, RawInput, epaint::Shape};
    use menrva_core::{
        CanvasSession,
        munsell::{Reference, lookup_notation},
    };

    fn verify(s: &State, index: usize, out: &egui::FullOutput) {
        fn collect(shape: &Shape, fills: &mut Vec<(Rect, egui::Color32)>) {
            match shape {
                Shape::Rect(r) => fills.push((r.rect, r.fill)),
                Shape::Vec(children) => children.iter().for_each(|s| collect(s, fills)),
                _ => {}
            }
        }
        let mut fills = Vec::new();
        for shape in &out.shapes {
            collect(&shape.shape, &mut fills);
        }
        let expected = study(index, s.percent).unwrap();
        for (r, path) in s.hits.plates.unwrap().into_iter().zip(Path::ALL) {
            let want = srgb(of_hex(expected.sample(path).code.unwrap().rgb));
            assert_eq!(fills.iter().filter(|(rect, c)| *rect == r && *c == want).count(), 1);
        }
    }

    #[test]
    fn native_chroma_equal_y_paths_actual_steps_copy_refusal_and_noncommit() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let session = CanvasSession::new(32, 32);
        let mut colours = Colours { mode: Mode::Munsell, ..Default::default() };
        let current = 0x35547B;
        colours.set_rgb(&session, current);
        session.set_brush_opacity(0.37);
        let before = (session.color(), session.info().opacity, colours.history.colours(), colours.palettes.list());
        let palettes = colours.palettes.clone();
        colours.munsell.sync(current);
        colours.munsell.study.view = super::super::StudyView::Chroma;
        let source = lookup_notation("10R 6/16").unwrap();
        colours.munsell.candidate = Some(source);
        let mut turn = 0;
        let mut texture_frames = Vec::new();
        let mut frame = |colours: &mut Colours, events| {
            turn += 1;
            let index = colours.munsell.candidate.unwrap();
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(700., 1200.))),
                    time: Some(f64::from(turn) / 60.),
                    events,
                    ..Default::default()
                },
                |ui| {
                    colours.munsell.ramp(
                        ui,
                        300.,
                        Id::unique("equal-Y chroma path"),
                        index,
                        Reference::Chroma,
                        &palettes,
                    )
                },
            );
            // Own every frame's texture commands without a painter. Keep shapes and clipboard output separate.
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
                let state = &colours.munsell.study.hue_paths;
                let at = ($field)(state).unwrap().center();
                let _ = frame(&mut colours, pointer(at, true));
                frame(&mut colours, pointer(at, false))
            }};
        }
        let _ = frame(&mut colours, vec![]);
        assert!(!colours.munsell.study.hue_paths.open);
        let out = click!(|s: &State| s.hits.toggle);
        verify(&colours.munsell.study.hue_paths, source, &out);
        assert_eq!(colours.munsell.study.hue_paths.percent, 50);
        let out = click!(|s: &State| s.hits.preset[4]);
        assert_eq!(colours.munsell.study.hue_paths.percent, 100);
        verify(&colours.munsell.study.hue_paths, source, &out);
        let _ = click!(|s: &State| s.hits.minor[1]);
        assert_eq!(colours.munsell.study.hue_paths.percent, 100);
        let out = click!(|s: &State| s.hits.minor[0]);
        assert_eq!(colours.munsell.study.hue_paths.percent, 99);
        verify(&colours.munsell.study.hue_paths, source, &out);
        let copy = click!(|s: &State| s.hits.copy);
        let expected = study(source, 99).unwrap().receipt();
        assert!(
            copy.platform_output
                .commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == &expected))
        );
        for refused in ["7.5PB 1/38", "N 5/"] {
            colours.munsell.candidate = lookup_notation(refused);
            let _ = frame(&mut colours, vec![]);
            let state = &colours.munsell.study.hue_paths;
            assert!(state.open);
            assert_eq!(state.percent, 99);
            assert!(state.hits.plates.is_none() && state.hits.copy.is_none());
        }
        let other = lookup_notation("5R 5/2").unwrap();
        colours.munsell.candidate = Some(other);
        let out = frame(&mut colours, vec![]);
        verify(&colours.munsell.study.hue_paths, other, &out);
        let out = click!(|s: &State| s.hits.preset[2]);
        verify(&colours.munsell.study.hue_paths, other, &out);
        assert_eq!(colours.munsell.study.hue_paths.percent, 50);
        let copy = click!(|s: &State| s.hits.copy);
        let expected = study(other, 50).unwrap().receipt();
        assert!(
            copy.platform_output
                .commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == &expected))
        );
        assert!(expected.contains("staged 5R 5/2"));
        assert!(!expected.contains("staged 10R 6/16"));
        assert_eq!((colours.munsell.current, colours.munsell.candidate), (Some(current), Some(other)));
        assert_eq!(
            (session.color(), session.info().opacity, colours.history.colours(), colours.palettes.list()),
            before
        );
        // Initial frame, seven press/release pairs, two refused sources and one replacement.
        assert_eq!(texture_frames.len(), 18);
        let atlas = egui::TextureId::default();
        let initial = texture_frames.first().and_then(|(set, _)| set.get(&atlas)).unwrap();
        let upload = initial.first().unwrap();
        assert!(upload.is_whole());
        let egui::ImageData::Color(image) = &upload.image;
        assert_eq!(image.pixels.first(), Some(&egui::Color32::WHITE));
        assert!(texture_frames.iter().all(|(_, free)| !free.contains(&atlas)));
        eprintln!("NATIVE CHROMA EQUAL-Y ACTUAL STEPS, DRAWN CODES, COPY, REFUSAL AND NONCOMMIT EXECUTED");
    }
}
