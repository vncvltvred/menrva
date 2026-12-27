//! Explicit, separate local interpolation study. Estimated colors never
//! replace the selected atlas row or modify the brush, profile or document.
use crate::colours::{of_hex, srgb};
use egui::{Color32, Sense, TextEdit, Ui, vec2};
use menrva_core::munsell::{
    chips,
    estimate::{ChromaMap, Estimate, Hvc, forward, inverse, reduce_chroma},
    notation, source_metrics,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Direction {
    #[default]
    Forward,
    Inverse,
}
#[derive(Default)]
pub(super) struct EstimateState {
    pub(super) open: bool,
    mode: Direction,
    hvc: [String; 3],
    xy_y: [String; 3],
    neutral: bool,
    estimate: Option<Estimate>,
    mapped: Option<ChromaMap>,
    error: Option<&'static str>,
    #[cfg(test)]
    hits: Hits,
}
#[cfg(test)]
#[derive(Default)]
struct Hits {
    demo: Option<egui::Rect>,
    convert: Option<egui::Rect>,
    map: Option<egui::Rect>,
    inverse: Option<egui::Rect>,
    third: Option<egui::Rect>,
}
fn number(s: &str) -> Option<f64> {
    if s.len() > 32 || s.chars().any(char::is_control) {
        return None;
    }
    let v = s.trim().parse::<f64>().ok()?;
    v.is_finite().then_some(v)
}
fn input(ui: &mut Ui, name: &str, s: &mut String) -> egui::Response {
    ui.label(name);
    ui.add(TextEdit::singleline(s).char_limit(32).desired_width((ui.available_width() - 4.).max(65.)))
}
fn show_hex(ui: &mut Ui, e: &Estimate) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(36., 24.), Sense::hover());
        ui.painter().rect_filled(r, 3, srgb(of_hex(e.rgb)));
        if !e.in_gamut {
            ui.painter().line_segment([r.left_top(), r.right_bottom()], egui::Stroke::new(2., Color32::BLACK));
        }
        ui.label(format!("#{:06X} · {}", e.rgb, if e.in_gamut { "sRGB preview" } else { "clipped display preview" }));
    });
}
fn hvc_text(h: Hvc) -> String {
    let hue = h.hue.map_or("neutral (no H)".into(), |v| format!("{v:.8}"));
    format!("H {hue} · V {:.8} · C {:.8}", h.value, h.chroma)
}
fn report(e: &Estimate) -> String {
    let mut lines = vec![
        format!(
            "{}\n{}",
            if e.exact_source.is_some() {
                "Exact chromatic renotation reference"
            } else {
                "Local numerical estimate — not an atlas chip"
            },
            hvc_text(e.hvc)
        ),
        format!("Illuminant C xyY (Yw=100, normalized): {:.10}, {:.10}, {:.10}", e.xy_y[0], e.xy_y[1], e.xy_y[2]),
        format!("Bradford-adapted D65 XYZ (Yw=100): {:.10}, {:.10}, {:.10}", e.d65_xyz[0], e.d65_xyz[1], e.d65_xyz[2]),
        format!(
            "Linear sRGB before clipping: {:.10}, {:.10}, {:.10}",
            e.srgb_linear[0], e.srgb_linear[1], e.srgb_linear[2]
        ),
        format!("Display #{:06X} ({})", e.rgb, if e.in_gamut { "in sRGB cube" } else { "outside; clipped preview" }),
        format!("Source value planes V{} and V{}", e.value_bracket[0], e.value_bracket[1]),
    ];
    if let Some(id) = e.exact_source {
        lines.push(format!("Exact source ID {id}: {}", notation(&chips()[id])));
    } else {
        let names = e.vertices.map(|id| {
            id.and_then(|i| chips().get(i).map(notation)).unwrap_or_else(|| "synthetic neutral pole".to_owned())
        });
        lines.push(format!("Lower plane vertices: {}", names[..3].join(" · ")));
        lines.push(format!("Upper plane vertices: {}", names[3..].join(" · ")));
    }
    lines.join("\n")
}
fn map_report(m: &ChromaMap) -> String {
    format!(
        "Highest reachable same H/V sRGB boundary (continuous local model)\n{}\nReduced chroma by {:.10}\n{}",
        hvc_text(m.mapped.hvc),
        m.removed,
        report(&m.mapped)
    )
}
impl EstimateState {
    fn clear_result(&mut self) {
        self.estimate = None;
        self.mapped = None;
        self.error = None;
    }
    fn seed(&mut self, index: usize) {
        self.clear_result();
        let Some(c) = chips().get(index) else { return };
        let Some(metrics) = source_metrics(index) else { return };
        self.neutral = c.hue.is_none();
        self.hvc = [
            c.hue.map_or(String::new(), |h| format!("{}", ((f64::from(h) + 1.) * 2.5).rem_euclid(100.))),
            format!("{}", f64::from(c.value_tenths) / 10.),
            format!("{}", c.chroma),
        ];
        self.xy_y = [
            format!("{:.12}", metrics.illuminant_c_xy[0]),
            format!("{:.12}", metrics.illuminant_c_xy[1]),
            format!("{:.12}", metrics.normalized_y_percent),
        ];
    }
    fn exercise(&mut self) {
        self.mode = Direction::Forward;
        self.neutral = false;
        self.hvc = ["0", "1", "12"].map(str::to_owned);
        self.clear_result();
    }
    fn requested(&self) -> Option<Hvc> {
        let hue = if self.neutral { None } else { Some(number(&self.hvc[0])?) };
        Some(Hvc { hue, value: number(&self.hvc[1])?, chroma: if self.neutral { 0. } else { number(&self.hvc[2])? } })
    }
    fn convert(&mut self) {
        self.clear_result();
        self.estimate = match self.mode {
            Direction::Forward => self.requested().and_then(forward),
            Direction::Inverse => {
                (|| Some([number(&self.xy_y[0])?, number(&self.xy_y[1])?, number(&self.xy_y[2])?]))().and_then(inverse)
            }
        };
        if self.estimate.is_none() {
            self.error = Some(
                "No admitted local estimate. Check finite numbers, V1–9, H0–100, C0–38, neutral hue, source-cell support and input basis. Inverse can also refuse ambiguity.",
            );
        }
    }
    fn to_inverse(&mut self) {
        let Some(e) = self.estimate else { return };
        self.xy_y = e.xy_y.map(|v| format!("{v:.12}"));
        self.mode = Direction::Inverse;
        self.clear_result();
    }
    pub(super) fn show(&mut self, ui: &mut Ui, candidate: usize) {
        #[cfg(test)]
        {
            self.hits = Hits::default();
        }
        ui.strong("Local HVC ↔ xyY estimate");
        ui.label("Discrete source triangles of the real-only renotation, with source-plane luminance and a synthetic achromatic pole. Interior approximation only; not Centore/ASTM conversion, physical chips, measured pigment or a new atlas row.");
        ui.label("The atlas footer still applies the independently selected exact reference, never this estimate.");
        ui.horizontal_wrapped(|ui| {
            if ui.button("Load selected reference values").clicked() {
                self.seed(candidate);
            }
            let r = ui.button("Load boundary exercise");
            #[cfg(test)]
            {
                self.hits.demo = Some(r.rect);
            }
            if r.clicked() {
                self.exercise();
            }
        });
        let prior = self.mode;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.mode, Direction::Forward, "HVC → xyY");
            ui.selectable_value(&mut self.mode, Direction::Inverse, "xyY → HVC");
        });
        if self.mode != prior {
            self.clear_result();
        }
        let mut changed = false;
        match self.mode {
            Direction::Forward => {
                changed |= ui.checkbox(&mut self.neutral, "Achromatic model axis (C=0, H absent)").changed();
                if !self.neutral {
                    changed |= input(ui, "H (0–100; 10RP=0, 5R=5)", &mut self.hvc[0]).changed();
                }
                changed |= input(ui, "V (1–9)", &mut self.hvc[1]).changed();
                if !self.neutral {
                    changed |= input(ui, "C (>0, ≤38; actual support varies)", &mut self.hvc[2]).changed();
                }
            }
            Direction::Inverse => {
                ui.label("Enter xyY already on Illuminant C, CIE 1931 2°, diffuser-relative Yw=100. Do not enter D65 screen coordinates, raw MgO Y or unconverted instrument data.");
                changed |= input(ui, "x", &mut self.xy_y[0]).changed();
                changed |= input(ui, "y", &mut self.xy_y[1]).changed();
                let r = input(ui, "Y (%)", &mut self.xy_y[2]);
                #[cfg(test)]
                {
                    self.hits.third = Some(r.rect);
                }
                changed |= r.changed();
            }
        }
        if changed {
            self.clear_result();
        }
        let convert = ui.button("Calculate local estimate");
        #[cfg(test)]
        {
            self.hits.convert = Some(convert.rect);
        }
        if convert.clicked() {
            self.convert();
        }
        if let Some(e) = self.estimate {
            ui.separator();
            show_hex(ui, &e);
            ui.label(report(&e));
            if ui.button("Copy local estimate").clicked() {
                ui.ctx().copy_text(report(&e));
            }
            if self.mode == Direction::Forward {
                let r = ui.button("Use this xyY for inverse study");
                #[cfg(test)]
                {
                    self.hits.inverse = Some(r.rect);
                }
                if r.clicked() {
                    self.to_inverse();
                    return;
                }
            }
            let r = ui.add_enabled(!e.in_gamut, egui::Button::new("Calculate same H/V sRGB boundary"));
            #[cfg(test)]
            {
                self.hits.map = Some(r.rect);
            }
            if r.clicked() {
                self.error = None;
                self.mapped = reduce_chroma(e.hvc);
                if self.mapped.is_none() {
                    self.error = Some(
                        "No continuously supported same-H/V sRGB boundary in this local model. Use an exact atlas alternative; no extrapolation.",
                    );
                }
            }
        }
        if let Some(m) = self.mapped {
            ui.separator();
            show_hex(ui, &m.mapped);
            ui.label(map_report(&m));
            ui.label("No clipping used for this alternative. Same H until the neutral axis (where hue is undefined), same V; not a perceptual nearest-color rendering intent.");
            if ui.button("Copy boundary estimate").clicked() {
                ui.ctx().copy_text(map_report(&m));
            }
        }
        if let Some(e) = self.error {
            ui.label(e);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_local_estimate_panel_actual_calculate_gamut_inverse_and_stale_refusal() {
        let candidate = menrva_core::munsell::lookup_notation("5R 5/4").unwrap();
        let ctx = egui::Context::default();
        let mut s = EstimateState::default();
        let frame = |s: &mut EstimateState, events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(900., 1500.))),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, candidate),
            );
            out.textures_delta.clear();
        };
        frame(&mut s, vec![]);
        frame(&mut s, vec![]);
        let click = |s: &mut EstimateState, r: egui::Rect| {
            let p = r.center();
            for pressed in [true, false] {
                frame(
                    s,
                    vec![
                        egui::Event::PointerMoved(p),
                        egui::Event::PointerButton {
                            pos: p,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            frame(s, vec![]);
        };
        let r = s.hits.demo.unwrap();
        click(&mut s, r);
        assert!(s.estimate.is_none());
        let r = s.hits.convert.unwrap();
        click(&mut s, r);
        let original = s.estimate.unwrap();
        assert!(!original.in_gamut && original.exact_source.is_some());
        let r = s.hits.map.unwrap();
        click(&mut s, r);
        let map = s.mapped.unwrap();
        assert!(map.mapped.in_gamut && map.mapped.exact_source.is_none());
        assert!((map.mapped.hvc.chroma - 6.675176181358777).abs() < 1e-7);
        let r = s.hits.inverse.unwrap();
        click(&mut s, r);
        assert!(s.estimate.is_none() && s.mapped.is_none() && s.mode == Direction::Inverse);
        let r = s.hits.convert.unwrap();
        click(&mut s, r);
        assert!((s.estimate.unwrap().hvc.chroma - original.hvc.chroma).abs() < 1e-6);
        // Real TextEdit accepts invalid text, immediately invalidating the old report.
        let r = s.hits.third.unwrap();
        click(&mut s, r);
        let mods = egui::Modifiers { ctrl: true, command: true, ..egui::Modifiers::NONE };
        frame(
            &mut s,
            vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: Some(egui::Key::A),
                    pressed: true,
                    repeat: false,
                    modifiers: mods,
                },
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: Some(egui::Key::A),
                    pressed: false,
                    repeat: false,
                    modifiers: mods,
                },
                egui::Event::Text("NaN".into()),
            ],
        );
        assert_eq!(s.xy_y[2], "NaN");
        assert!(s.estimate.is_none() && s.mapped.is_none());
        let r = s.hits.convert.unwrap();
        click(&mut s, r);
        assert!(s.estimate.is_none() && s.error.is_some());
    }
}
