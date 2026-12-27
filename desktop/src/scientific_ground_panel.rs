//! Actual bounded RGBA backing proof, read-only and separate from hypothetical
//! optical exercises. Explicit mathematical source-over, never a document
//! background/paint edit or prediction of paper, pigment, or illumination.
use egui::{Color32, ColorImage, Sense, TextureHandle, TextureOptions, Ui, vec2};
use menrva_core::{
    ScientificSnapshot, ScientificStamp,
    scientific_analysis::{
        Region,
        ground::{self, Change, Counts, Options, Proof},
    },
    tr,
};
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};

#[derive(Clone, Debug, PartialEq)]
struct Key {
    stamp: ScientificStamp,
    options: Options,
}
struct Reading {
    key: Key,
    recv: mpsc::Receiver<Result<Proof, String>>,
}
struct Ready {
    key: Key,
    proof: Proof,
    textures: [TextureHandle; 5],
}
pub(crate) struct GroundPanel {
    grounds: [u8; 2],
    threshold: f64,
    read: Option<Reading>,
    ready: Option<Ready>,
    error: Option<(Key, String)>,
    #[cfg(test)]
    calculate: Option<egui::Rect>,
}
impl Default for GroundPanel {
    fn default() -> Self {
        Self {
            grounds: [0, 255],
            threshold: 0.05,
            read: None,
            ready: None,
            error: None,
            #[cfg(test)]
            calculate: None,
        }
    }
}
fn calculate(snapshot: &ScientificSnapshot, key: &Key) -> Result<Proof, String> {
    if key.stamp != snapshot.stamp {
        return Err(tr("Foreign backing proof source.").into());
    }
    ground::prove(snapshot.pixels.width, snapshot.pixels.height, &snapshot.pixels.rgba, snapshot.encoding, key.options)
        .map_err(|e| e.to_string())
}
fn ink(c: Change) -> Color32 {
    match c {
        Change::Absent => Color32::from_gray(32),
        Change::StableQuiet => Color32::from_gray(70),
        Change::StableEdge => Color32::from_gray(170),
        Change::Lost => Color32::from_rgb(242, 143, 62),
        Change::Gained => Color32::from_rgb(62, 181, 230),
        Change::Reversed => Color32::from_rgb(219, 72, 155),
    }
}
fn textures(ctx: &egui::Context, p: &Proof) -> [TextureHandle; 5] {
    let dims = [p.options.roi.width as usize, p.options.roi.height as usize];
    let tex = |name: &str, pixels: Vec<Color32>| {
        ctx.load_texture(name, ColorImage::new(dims, pixels), TextureOptions::NEAREST)
    };
    let a = tex("Backing A exact preview", p.previews[0].iter().map(|&[r, g, b]| Color32::from_rgb(r, g, b)).collect());
    let b = tex("Backing B exact preview", p.previews[1].iter().map(|&[r, g, b]| Color32::from_rgb(r, g, b)).collect());
    let alpha = tex("Source exact alpha", p.alpha.iter().map(|&v| Color32::from_gray(v)).collect());
    let x = tex("Backing sensitivity right edge", p.right.iter().copied().map(ink).collect());
    let y = tex("Backing sensitivity down edge", p.down.iter().copied().map(ink).collect());
    [a, b, alpha, x, y]
}
fn image(ui: &mut Ui, t: &TextureHandle, max: f32, label: &str) {
    ui.vertical(|ui| {
        ui.label(label);
        let d = t.size_vec2();
        let scale = (max / d.x.max(d.y)).min(1.0).max(0.001);
        let (rect, _) = ui.allocate_exact_size(d * scale, Sense::hover());
        ui.painter().image(
            t.id(),
            rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            Color32::WHITE,
        );
    });
}
fn counts(ui: &mut Ui, label: &str, c: Counts) {
    ui.label(format!(
        "{label}: {} · {} {} · {} {} · {} {} · {} {} · {} {}",
        c.total,
        tr("quiet"),
        c.quiet,
        tr("stable"),
        c.stable,
        tr("lost"),
        c.lost,
        tr("gained"),
        c.gained,
        tr("reversed"),
        c.reversed
    ));
}
impl GroundPanel {
    pub(crate) fn show(&mut self, ui: &mut Ui, snapshot: &Arc<ScientificSnapshot>) {
        ui.heading(tr("Paired backing proof"));
        ui.small(tr("One exact source; two opaque neutral display grounds. Linear-light source-over, independent of the editor blend mode. No physical paper or pigment prediction."));
        ui.horizontal_wrapped(|ui| {
            for (i, neutral) in self.grounds.iter_mut().enumerate() {
                ui.label(if i == 0 { "A" } else { "B" });
                ui.add(egui::DragValue::new(neutral).range(0..=255));
                let (r, _) = ui.allocate_exact_size(vec2(22., 16.), Sense::hover());
                ui.painter().rect_filled(r, 0., Color32::from_gray(*neutral));
            }
            ui.label(tr("Minimum edge |ΔY|"));
            ui.add(egui::DragValue::new(&mut self.threshold).range(0.001..=1.).speed(0.005).max_decimals(4));
        });
        ui.small(tr("Ground values are encoded sRGB bytes. Edge threshold is relative linear luminance (0–1), not a visibility or clinical threshold."));
        let options = Options {
            roi: Region { x: 0, y: 0, width: snapshot.pixels.width, height: snapshot.pixels.height },
            grounds: self.grounds,
            threshold: self.threshold,
        };
        let key = Key { stamp: snapshot.stamp.clone(), options };
        if self.ready.as_ref().is_some_and(|r| r.key != key) {
            self.ready = None;
        }
        if self.error.as_ref().is_some_and(|(k, _)| *k != key) {
            self.error = None;
        }
        if let Some(read) = &self.read {
            match read.recv.try_recv() {
                Ok(answer) => {
                    let current = read.key == key;
                    self.read = None;
                    if current {
                        match answer {
                            Ok(proof) => {
                                let textures = textures(ui.ctx(), &proof);
                                self.ready = Some(Ready { key: key.clone(), proof, textures });
                            }
                            Err(e) => self.error = Some((key.clone(), e)),
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let current = read.key == key;
                    self.read = None;
                    if current {
                        self.error = Some((key.clone(), tr("Backing worker stopped.").into()));
                    }
                }
                Err(mpsc::TryRecvError::Empty) => ui.ctx().request_repaint_after(Duration::from_millis(50)),
            }
        }
        let response = ui.add_enabled(self.read.is_none(), egui::Button::new(tr("Compute backing proof")));
        #[cfg(test)]
        {
            self.calculate = Some(response.rect);
        }
        if response.clicked() {
            self.ready = None;
            self.error = None;
            let source = snapshot.clone();
            let copy = key.clone();
            let (send, recv) = mpsc::channel();
            if std::thread::Builder::new()
                .name("procraft-backing-proof".into())
                .spawn(move || {
                    let _ = send.send(calculate(&source, &copy));
                })
                .is_ok()
            {
                self.read = Some(Reading { key: key.clone(), recv });
                ui.ctx().request_repaint_after(Duration::from_millis(50));
            } else {
                self.error = Some((key.clone(), tr("Could not start backing proof.").into()));
            }
        }
        if self.read.is_some() {
            ui.label(tr("Calculating actual snapshot proof…"));
        }
        if let Some((_, e)) = &self.error {
            ui.label(e);
        }
        let Some(r) = &self.ready else {
            ui.small(tr("Compute explicitly. Changed source or controls invalidate earlier results."));
            return;
        };
        let p = &r.proof;
        ui.separator();
        ui.label(format!(
            "{}×{} · {} {} · {} {} · {} {}",
            options.roi.width,
            options.roi.height,
            tr("transparent"),
            p.empty,
            tr("partial"),
            p.partial,
            tr("opaque"),
            p.opaque
        ));
        ui.label(format!(
            "{} {} · {} {:.6} / {:.6}",
            tr("Original alpha-byte sum"),
            p.alpha_sum,
            tr("Ground Y"),
            p.ground_y[0],
            p.ground_y[1]
        ));
        ui.label(format!(
            "{} {:.6} / {:.6} · {} {:+.6} · {} {:.6}",
            tr("Mean preview Y"),
            p.mean_y[0],
            p.mean_y[1],
            tr("B − A"),
            p.mean_delta_y,
            tr("Mean |ΔY|"),
            p.mean_abs_delta_y
        ));
        let side = ((ui.available_width() - 24.) / 2.).clamp(50., 360.);
        ui.horizontal_wrapped(|ui| {
            image(ui, &r.textures[0], side, tr("A · opaque preview"));
            image(ui, &r.textures[1], side, tr("B · opaque preview"));
        });
        image(ui, &r.textures[2], side, tr("Original alpha · white opaque, black transparent"));
        counts(ui, tr("Right pairs"), p.x);
        counts(ui, tr("Down pairs"), p.y);
        ui.small(tr("Pair map (not an edge tangent or gaze model): gray stable above cutoff; dark quiet; orange lost; cyan gained; pink reverses light/dark polarity. Boundary slots are not counted. Gaps contribute the explicitly chosen ground."));
        ui.horizontal_wrapped(|ui| {
            image(ui, &r.textures[3], side, tr("Right comparison"));
            image(ui, &r.textures[4], side, tr("Down comparison"));
        });
        ui.small(tr("The artwork's original alpha, color, history and export are unchanged."));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect};
    use menrva_core::{CanvasSession, ScientificSource};
    #[test]
    fn scientific_ground_native_real_reference_compute_and_stale_nonmutation() {
        let session = CanvasSession::new(4, 4);
        let image = image::RgbaImage::from_raw(3, 1, vec![128, 128, 128, 255, 99, 240, 72, 0, 255, 0, 0, 128]).unwrap();
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        session.set_reference_picture(png.into_inner());
        let source = Arc::new(session.scientific_snapshot(ScientificSource::Reference(0)).unwrap());
        let before = session.info();
        let edits = session.edits();
        let layers = session.layers();
        let color = session.color();
        let profile = session.profile();
        let brush = session.current_brush();
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut state = GroundPanel::default();
        let mut time = 0.;
        let mut frame = |s: &mut GroundPanel, events: Vec<Event>| {
            time += 1. / 60.;
            ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 880.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, &source),
            )
        };
        frame(&mut state, vec![]).textures_delta.clear();
        frame(&mut state, vec![]).textures_delta.clear();
        let pos = state.calculate.unwrap().center();
        frame(&mut state, vec![Event::PointerMoved(pos)]).textures_delta.clear();
        let button = |pressed| {
            vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }]
        };
        frame(&mut state, button(true)).textures_delta.clear();
        frame(&mut state, button(false)).textures_delta.clear();
        assert!(state.read.is_some(), "actual native Compute control must start the worker");
        let mut witnessed = false;
        for _ in 0..100 {
            let mut output = frame(&mut state, vec![]);
            if let Some(r) = &state.ready {
                assert_eq!(r.proof.alpha, [255, 0, 128]);
                assert_eq!(r.proof.x.reversed, 2);
                let target = r.textures[1].id();
                let (_, delta) = output
                    .textures_delta
                    .set
                    .iter()
                    .find(|(i, _)| **i == target)
                    .expect("actual proof texture must upload");
                let egui::ImageData::Color(p) = &delta.first().unwrap().image;
                let expected =
                    r.proof.previews[1].iter().map(|&[r, g, b]| Color32::from_rgb(r, g, b)).collect::<Vec<_>>();
                assert_eq!(p.pixels, expected);
                output.textures_delta.clear();
                witnessed = true;
                break;
            }
            output.textures_delta.clear();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(witnessed, "worker must finish bounded actual real-reference proof");
        state.grounds[0] = 128;
        frame(&mut state, vec![]).textures_delta.clear();
        assert!(state.ready.is_none());
        assert_eq!(
            session.scientific_snapshot(ScientificSource::Reference(0)).unwrap().pixels.rgba,
            source.pixels.rgba
        );
        let after = session.info();
        assert_eq!(
            (after.revision, after.opacity, after.can_undo, after.can_redo),
            (before.revision, before.opacity, before.can_undo, before.can_redo)
        );
        assert_eq!(session.edits(), edits);
        assert_eq!(session.layers(), layers);
        assert_eq!(session.color(), color);
        assert_eq!(session.profile(), profile);
        assert_eq!(session.current_brush(), brush);
    }
}
