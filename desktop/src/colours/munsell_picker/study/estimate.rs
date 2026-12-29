//! Explicit, separate local interpolation study. Estimated colors never
//! replace the selected atlas row or modify the brush, profile or document.
use crate::colours::{of_hex, srgb};
use egui::{Color32, Sense, Ui, vec2};
use menrva_core::munsell::{
    chips,
    estimate::{ChromaMap, Estimate, Hvc, forward, inverse, reduce_chroma},
    notation, source_metrics,
};

use super::measurement::{NumericRefusal, numeric_field_with_limit};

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
    hvc_refusals: [Option<NumericRefusal>; 3],
    xy_y_refusals: [Option<NumericRefusal>; 3],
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
    load: Option<egui::Rect>,
    mode_forward: Option<egui::Rect>,
    mode_inverse: Option<egui::Rect>,
    chroma: Option<egui::Rect>,
    demo: Option<egui::Rect>,
    convert: Option<egui::Rect>,
    map: Option<egui::Rect>,
    inverse: Option<egui::Rect>,
    third: Option<egui::Rect>,
    neutral: Option<egui::Rect>,
    hvc: [Option<egui::Rect>; 3],
    hvc_ids: [Option<egui::Id>; 3],
    xyz: [Option<egui::Rect>; 3],
    xyz_ids: [Option<egui::Id>; 3],
    copy: Option<egui::Rect>,
    map_copy: Option<egui::Rect>,
}
const ESTIMATE_BYTES: usize = 32;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NumberError {
    Invalid,
    Underflow,
}
fn checked_number(s: &str) -> Result<f64, NumberError> {
    if s.len() > ESTIMATE_BYTES || s.chars().any(char::is_control) {
        return Err(NumberError::Invalid);
    }
    let token = s.trim();
    let v = token.parse::<f64>().map_err(|_| NumberError::Invalid)?;
    if !v.is_finite() {
        return Err(NumberError::Invalid);
    }
    // The complete decimal already passed the float grammar. Refuse
    // only a nonzero authored significand that rounds to zero. Exponent
    // digits do not make an explicit zero nonzero; genuine subnormals
    // remain valid numerical inputs, not silently snapped to the seam.
    if v == 0. && token.bytes().take_while(|&b| b != b'e' && b != b'E').any(|b| matches!(b, b'1'..=b'9')) {
        return Err(NumberError::Underflow);
    }
    Ok(v)
}
#[cfg(test)]
fn number(s: &str) -> Option<f64> {
    checked_number(s).ok()
}
fn input(ui: &mut Ui, name: &str, value: &mut String, refusal: &mut Option<NumericRefusal>) -> (egui::Response, bool) {
    let original = value.clone();
    let response = numeric_field_with_limit(ui, name, value, refusal, "local estimate number", ESTIMATE_BYTES); // i18n: literal — stable widget identity.
    // TextEdit can report changed even when a rejected selection/paste
    // restores the prior draft. Only an accepted different complete
    // value invalidates the prior calculated result.
    (response, *value != original)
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
fn coordinate_text(v: f64) -> String {
    let fixed = format!("{v:.8}");
    if v != 0. && matches!(fixed.as_str(), "0.00000000" | "-0.00000000") { format!("{v:.8e}") } else { fixed }
}
fn hvc_text(h: Hvc) -> String {
    let hue = h.hue.map_or("neutral (no H)".into(), coordinate_text);
    format!("H {hue} · V {} · C {}", coordinate_text(h.value), coordinate_text(h.chroma))
}
fn report(e: &Estimate) -> Option<String> {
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
        lines.push(format!("Exact source ID {id}: {}", notation(chips().get(id)?)));
    } else {
        let [a, b, c, d, e, f] = e.vertices.map(|id| match id {
            Some(i) => chips().get(i).map(notation),
            None => Some("synthetic neutral pole".to_owned()),
        });
        lines.push(format!("Lower plane vertices: {}", [a?, b?, c?].join(" · ")));
        lines.push(format!("Upper plane vertices: {}", [d?, e?, f?].join(" · ")));
    }
    Some(lines.join("\n"))
}
fn map_report(m: &ChromaMap) -> Option<String> {
    Some(format!(
        "Highest reachable same H/V sRGB boundary (continuous local model)\n{}\nReduced chroma by {:.10}\n{}",
        hvc_text(m.mapped.hvc),
        m.removed,
        report(&m.mapped)?
    ))
}
impl EstimateState {
    fn refused(&self) -> bool {
        match self.mode {
            Direction::Forward => {
                self.hvc_refusals[1].is_some()
                    || (!self.neutral && (self.hvc_refusals[0].is_some() || self.hvc_refusals[2].is_some()))
            }
            Direction::Inverse => self.xy_y_refusals.iter().any(Option::is_some),
        }
    }
    fn hvc_input(&mut self, ui: &mut Ui, i: usize, name: &str) -> bool {
        let Some((value, refusal)) = self.hvc.get_mut(i).zip(self.hvc_refusals.get_mut(i)) else {
            return false;
        };
        let (_r, changed) = input(ui, name, value, refusal);
        #[cfg(test)]
        {
            self.hits.hvc[i] = Some(_r.rect);
            self.hits.hvc_ids[i] = Some(_r.id);
            if i == 2 {
                self.hits.chroma = Some(_r.rect);
            }
        }
        changed
    }
    fn inverse_input(&mut self, ui: &mut Ui, i: usize, name: &str) -> bool {
        let Some((value, refusal)) = self.xy_y.get_mut(i).zip(self.xy_y_refusals.get_mut(i)) else {
            return false;
        };
        let (_r, changed) = input(ui, name, value, refusal);
        #[cfg(test)]
        {
            self.hits.xyz[i] = Some(_r.rect);
            self.hits.xyz_ids[i] = Some(_r.id);
            if i == 2 {
                self.hits.third = Some(_r.rect);
            }
        }
        changed
    }
    fn clear_result(&mut self) {
        self.estimate = None;
        self.mapped = None;
        self.error = None;
    }
    fn seed(&mut self, index: usize) {
        self.clear_result();
        let Some(c) = chips().get(index) else { return };
        self.hvc_refusals = [None; 3];
        self.xy_y_refusals = [None; 3];
        self.neutral = c.hue.is_none();
        let value = f64::from(c.value_tenths) / 10.;
        self.hvc = [
            c.hue.map_or(String::new(), |h| format!("{}", ((f64::from(h) + 1.) * 2.5).rem_euclid(100.))),
            format!("{value}"),
            format!("{}", c.chroma),
        ];
        // The atlas neutrals are ideal corrected-quintic references.
        // The local model's achromatic pole instead uses actual
        // source-plane Y. Seed that model coordinate, not the ideal
        // atlas Y (which can lie even outside the V1–9 inverse domain).
        let xy_y = if self.neutral {
            forward(Hvc { hue: None, value, chroma: 0. }).map(|e| e.xy_y)
        } else {
            source_metrics(index).map(|m| [m.illuminant_c_xy[0], m.illuminant_c_xy[1], m.normalized_y_percent])
        };
        if let Some(xy_y) = xy_y {
            self.xy_y = xy_y.map(|v| format!("{v:.12}"));
        } else {
            self.xy_y = Default::default();
            self.error =
                Some("Selected reference has no admitted local model seed. Ideal N0 and N10 are outside V1–9.");
        }
    }
    fn exercise(&mut self) {
        self.mode = Direction::Forward;
        self.neutral = false;
        self.hvc = ["0", "1", "12"].map(str::to_owned);
        self.hvc_refusals = [None; 3];
        self.clear_result();
    }
    fn requested(&self) -> Result<Hvc, NumberError> {
        let hue = if self.neutral { None } else { Some(checked_number(&self.hvc[0])?) };
        Ok(Hvc {
            hue,
            value: checked_number(&self.hvc[1])?,
            chroma: if self.neutral { 0. } else { checked_number(&self.hvc[2])? },
        })
    }
    fn convert(&mut self) {
        if self.refused() {
            return;
        }
        self.clear_result();
        let result = match self.mode {
            Direction::Forward => self.requested().map(forward),
            Direction::Inverse => (|| {
                Ok::<_, NumberError>([
                    checked_number(&self.xy_y[0])?,
                    checked_number(&self.xy_y[1])?,
                    checked_number(&self.xy_y[2])?,
                ])
            })()
            .map(inverse),
        };
        match result {
            Ok(Some(estimate)) => self.estimate = Some(estimate),
            Err(NumberError::Underflow) => {
                self.error = Some(menrva_core::tr(
                    "A nonzero decimal entry rounds to zero at numerical precision. Enter a representable value or explicit zero; no numeric result admitted.",
                ));
            }
            _ => {
                self.error = Some(
                    "No admitted local estimate. Check finite numbers, V1–9, H0–100, C0–38, neutral hue, source-cell support and input basis. Inverse can also refuse ambiguity.",
                );
            }
        }
    }
    fn load_inverse_inputs(&mut self) {
        if self.refused() {
            return;
        }
        let Some(e) = self.estimate else { return };
        self.xy_y = e.xy_y.map(|v| format!("{v:.12}"));
        self.xy_y_refusals = [None; 3];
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
        ui.label("Loading a neutral uses its value on the local synthetic pole (source-plane Y), not the separate ideal neutral atlas luminance. N0 and N10 are outside the local model.");
        ui.horizontal_wrapped(|ui| {
            let selected = ui.button("Load selected reference values");
            #[cfg(test)]
            {
                self.hits.load = Some(selected.rect);
            }
            if selected.clicked() {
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
            let _forward = ui.selectable_value(&mut self.mode, Direction::Forward, "HVC → xyY");
            let _inverse = ui.selectable_value(&mut self.mode, Direction::Inverse, "xyY → HVC");
            #[cfg(test)]
            {
                self.hits.mode_forward = Some(_forward.rect);
                self.hits.mode_inverse = Some(_inverse.rect);
            }
        });
        if self.mode != prior {
            self.clear_result();
        }
        let mut changed = false;
        match self.mode {
            Direction::Forward => {
                let neutral = ui.checkbox(&mut self.neutral, "Achromatic model axis (C=0, H absent)");
                #[cfg(test)]
                {
                    self.hits.neutral = Some(neutral.rect);
                }
                changed |= neutral.changed();
                if !self.neutral {
                    changed |= self.hvc_input(ui, 0, "H (0–100; 10RP=0, 5R=5)");
                }
                changed |= self.hvc_input(ui, 1, "V (1–9)");
                if !self.neutral {
                    changed |= self.hvc_input(ui, 2, "C (>0, ≤38; actual support varies)");
                }
            }
            Direction::Inverse => {
                ui.label("Enter xyY already on Illuminant C, CIE 1931 2°, diffuser-relative Yw=100. Do not enter D65 screen coordinates, raw MgO Y or unconverted instrument data.");
                changed |= self.inverse_input(ui, 0, "x");
                changed |= self.inverse_input(ui, 1, "y");
                changed |= self.inverse_input(ui, 2, "Y (%)");
            }
        }
        if changed {
            self.clear_result();
        }
        let convert = ui.add_enabled(!self.refused(), egui::Button::new("Calculate local estimate"));
        #[cfg(test)]
        {
            self.hits.convert = Some(convert.rect);
        }
        if convert.clicked() {
            self.convert();
        }
        if self.refused() {
            // Retain the exact earlier plan, but present no result or
            // action as though it answered the refused new request.
            ui.label(menrva_core::tr("Correct the refused numeric field before calculating or using a prior result."));
            return;
        }
        if let Some(e) = self.estimate {
            let Some(text) = report(&e) else {
                ui.label(menrva_core::tr("No tabulated references for this selection."));
                return;
            };
            ui.separator();
            show_hex(ui, &e);
            ui.label(text.as_str());
            let copy = ui.button("Copy local estimate");
            #[cfg(test)]
            {
                self.hits.copy = Some(copy.rect);
            }
            if copy.clicked() {
                ui.ctx().copy_text(text);
            }
            if self.mode == Direction::Forward {
                let r = ui.button("Use this xyY for inverse study");
                #[cfg(test)]
                {
                    self.hits.inverse = Some(r.rect);
                }
                if r.clicked() {
                    self.load_inverse_inputs();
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
            let Some(text) = map_report(&m) else {
                ui.label(menrva_core::tr("No tabulated references for this selection."));
                return;
            };
            ui.separator();
            show_hex(ui, &m.mapped);
            ui.label(text.as_str());
            ui.label("No clipping used for this alternative. Same H until the neutral axis (where hue is undefined), same V; not a perceptual nearest-color rendering intent.");
            let copy = ui.button("Copy boundary estimate");
            #[cfg(test)]
            {
                self.hits.map_copy = Some(copy.rect);
            }
            if copy.clicked() {
                ui.ctx().copy_text(text);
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
    fn estimate_report_distinguishes_missing_chips_from_neutral_vertices() {
        let mut sample = forward(Hvc { hue: Some(0.), value: 1., chroma: 12. }).unwrap();
        assert!(sample.exact_source.is_some() && report(&sample).is_some());
        sample.exact_source = Some(usize::MAX);
        assert!(report(&sample).is_none());
        sample.exact_source = None;
        sample.vertices = [None; 6];
        assert!(report(&sample).unwrap().contains("synthetic neutral pole"));
        sample.vertices[5] = Some(usize::MAX);
        assert!(report(&sample).is_none());
    }

    #[test]
    fn native_local_estimate_load_neutral_model_seed_and_sparse_source_refusal() {
        use egui::{Event, Key, Modifiers, PointerButton, Shape};
        use menrva_core::munsell::lookup_notation;

        fn contains(shapes: &[egui::epaint::ClippedShape], words: &str) -> bool {
            fn text(s: &Shape, words: &str) -> bool {
                match s {
                    Shape::Text(t) => t.galley.text().contains(words),
                    Shape::Vec(ss) => ss.iter().any(|s| text(s, words)),
                    _ => false,
                }
            }
            shapes.iter().any(|s| text(&s.shape, words))
        }
        let n9 = lookup_notation("N 9/").unwrap();
        let sparse = lookup_notation("7.5PB 1/38").unwrap();
        let ideal = source_metrics(n9).unwrap();
        let local = forward(Hvc { hue: None, value: 9., chroma: 0. }).unwrap();
        assert!((ideal.normalized_y_percent - 76.69558611).abs() < 1e-9);
        assert!((local.xy_y[2] - 76.6935).abs() < 1e-9);
        assert!(inverse([ideal.illuminant_c_xy[0], ideal.illuminant_c_xy[1], ideal.normalized_y_percent]).is_none());
        let ctx = egui::Context::default();
        let mut s = EstimateState::default();
        let frame = |s: &mut EstimateState, candidate, events: Vec<Event>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(900., 1500.))),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, candidate),
            );
            out.textures_delta.clear();
            out
        };
        let click = |s: &mut EstimateState, candidate, r: egui::Rect| {
            let p = r.center();
            for pressed in [true, false] {
                frame(
                    s,
                    candidate,
                    vec![
                        Event::PointerMoved(p),
                        Event::PointerButton {
                            pos: p,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
            frame(s, candidate, vec![])
        };
        frame(&mut s, n9, vec![]);
        frame(&mut s, n9, vec![]);
        let r = s.hits.mode_inverse.unwrap();
        click(&mut s, n9, r);
        assert!(s.mode == Direction::Inverse);
        let r = s.hits.load.unwrap();
        let out = click(&mut s, n9, r);
        assert!(contains(&out.shapes, "local synthetic pole (source-plane Y)"));
        assert!(s.neutral && s.estimate.is_none());
        let [x, y, lum] = s.xy_y.each_ref().map(|a| number(a).unwrap());
        assert_eq!([x, y], ideal.illuminant_c_xy);
        assert!((lum - local.xy_y[2]).abs() < 1e-12);
        let r = s.hits.convert.unwrap();
        let out = click(&mut s, n9, r);
        let estimate = s.estimate.unwrap();
        assert_eq!(estimate, local);
        assert!(estimate.exact_source.is_none() && estimate.vertices == [None; 6]);
        assert!(contains(&out.shapes, "Local numerical estimate"));
        assert!(!contains(&out.shapes, "Exact source ID"));
        assert_eq!(source_metrics(n9), Some(ideal)); // the ideal atlas source was never replaced

        // Load the isolated extreme chromatic source while still in the
        // inverse view. The exact measured table vertex remains admissible.
        let r = s.hits.load.unwrap();
        click(&mut s, sparse, r);
        let m = source_metrics(sparse).unwrap();
        assert!(!s.neutral && s.estimate.is_none());
        let [x, y, lum] = s.xy_y.each_ref().map(|a| number(a).unwrap());
        assert_eq!([x, y], m.illuminant_c_xy);
        assert!((lum - m.normalized_y_percent).abs() < 1e-12);
        let r = s.hits.convert.unwrap();
        let out = click(&mut s, sparse, r);
        let e = s.estimate.unwrap();
        assert_eq!(e.exact_source, Some(sparse));
        assert_eq!(e.hvc, Hvc { hue: Some(77.5), value: 1., chroma: 38. });
        assert!(contains(&out.shapes, "Exact chromatic renotation reference"));
        let r = s.hits.mode_forward.unwrap();
        click(&mut s, sparse, r);
        let r = s.hits.load.unwrap();
        click(&mut s, sparse, r);
        let r = s.hits.convert.unwrap();
        click(&mut s, sparse, r);
        assert_eq!(s.estimate.unwrap().exact_source, Some(sparse));

        // C37 is an interpolation request, not the exact C38 vertex.
        // Its missing adjacent plane vertices must not be fabricated.
        let r = s.hits.chroma.unwrap();
        click(&mut s, sparse, r);
        let mods = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        frame(
            &mut s,
            sparse,
            vec![
                Event::Key { key: Key::A, physical_key: Some(Key::A), pressed: true, repeat: false, modifiers: mods },
                Event::Key { key: Key::A, physical_key: Some(Key::A), pressed: false, repeat: false, modifiers: mods },
                Event::Text("37".to_owned()),
            ],
        );
        assert_eq!(s.hvc[2], "37");
        assert!(s.estimate.is_none());
        let r = s.hits.convert.unwrap();
        let out = click(&mut s, sparse, r);
        assert!(s.estimate.is_none() && s.error.is_some());
        assert!(contains(&out.shapes, "No admitted local estimate"));

        // Loading a neutral not in V1–9 must never leave old xyY values
        // or make the source atlas N0/N10 look like supported estimates.
        let r = s.hits.mode_inverse.unwrap();
        click(&mut s, sparse, r);
        for name in ["N 0/", "N 10/"] {
            let id = lookup_notation(name).unwrap();
            let r = s.hits.load.unwrap();
            let out = click(&mut s, id, r);
            assert!(s.xy_y.iter().all(String::is_empty));
            assert!(s.estimate.is_none() && s.mapped.is_none() && s.error.is_some());
            assert!(contains(&out.shapes, "outside V1–9"));
        }
        eprintln!("NATIVE MUNSELL NEUTRAL MODEL SEED AND SPARSE EXACT SOURCE REFUSAL EXECUTED");
    }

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

    #[test]
    fn native_local_estimate_complete_forward_input_and_retained_exact_plan() {
        use egui::{Context, Event, Key, Modifiers, PointerButton, RawInput};

        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let candidate = menrva_core::munsell::lookup_notation("5R 5/4").unwrap();
        let wanted = menrva_core::munsell::lookup_notation("5R 5/2").unwrap();
        let mut s = EstimateState::default();
        let mut turn = 0;
        let mut frame = |s: &mut EstimateState, events| {
            turn += 1;
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(900., 1500.))),
                    time: Some(f64::from(turn) / 60.),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, candidate),
            );
            output.textures_delta.clear();
            output
        };
        let pointer = |at, pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        let key =
            |key, pressed, modifiers| Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers };
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        let all = || vec![key(Key::A, true, ctrl), key(Key::A, false, ctrl)];
        macro_rules! click {
            ($rect:expr) => {{
                let at = ($rect).unwrap().center();
                let _ = frame(&mut s, pointer(at, true));
                frame(&mut s, pointer(at, false))
            }};
        }
        let _ = frame(&mut s, vec![]);
        let _ = frame(&mut s, vec![]);
        let _ = click!(s.hits.load);
        let _ = click!(s.hits.convert);
        let before = s.estimate.unwrap();
        assert_eq!(before.exact_source, Some(candidate));
        let original = s.hvc.clone();

        // Old widget truncation admitted an incomplete numeric prefix.
        // The complete exponent changes the value, and the 34-byte offer
        // is outside the existing 32-byte input domain.
        for i in 0..3 {
            let digit = if i == 2 { "2" } else { "5" };
            let prefix = format!("{digit}.{}", "0".repeat(30));
            let whole = format!("{prefix}e1");
            assert_eq!(prefix.len(), ESTIMATE_BYTES);
            assert_eq!(whole.len(), 34);
            assert_eq!(whole.parse::<f64>().unwrap(), number(&prefix).unwrap() * 10.);
            assert!(number(&whole).is_none());
            if i == 2 {
                assert_eq!(
                    forward(Hvc { hue: Some(5.), value: 5., chroma: number(&prefix).unwrap() }).unwrap().exact_source,
                    Some(wanted),
                );
            }
            let _ = click!(s.hits.hvc[i]);
            let _ = frame(&mut s, all());
            let id = s.hits.hvc_ids[i].unwrap();
            let selection = egui::TextEdit::load_state(&ctx, id).unwrap().cursor.char_range().unwrap();
            assert!(!selection.is_empty());
            let _ = frame(&mut s, vec![Event::Paste(whole)]);
            assert_eq!(s.hvc_refusals[i], Some(NumericRefusal::Length(34)));
            assert_eq!(s.hvc, original);
            assert_eq!(egui::TextEdit::load_state(&ctx, id).unwrap().cursor.char_range(), Some(selection));
            assert_eq!(s.estimate, Some(before));
            assert!(s.refused() && s.hits.copy.is_none() && s.hits.map.is_none() && s.hits.inverse.is_none());
            let _ = click!(s.hits.convert);
            assert_eq!(s.estimate, Some(before), "disabled Calculate cannot overwrite an admitted result");
            let _ = click!(s.hits.hvc[i]);
            let _ = frame(&mut s, all());
            let _ = frame(&mut s, vec![Event::Paste(original[i].clone())]);
            assert!(s.hvc_refusals[i].is_none());
            assert_eq!(s.estimate, Some(before), "corrected identical accepted input retains its result");
            assert!(s.hits.copy.is_some());
        }

        let valid = format!("2.{}", "0".repeat(30));
        let _ = click!(s.hits.hvc[2]);
        let _ = frame(&mut s, all());
        let _ = frame(&mut s, vec![Event::Paste(valid.clone())]);
        assert_eq!(s.hvc[2], valid);
        assert!(s.estimate.is_none() && s.mapped.is_none() && !s.refused());
        let _ = click!(s.hits.convert);
        let two = s.estimate.unwrap();
        assert_eq!(two.exact_source, Some(wanted));
        // A one-byte insertion at an interior caret exceeds the exact
        // bound; retained source/result and cursor must stay identical.
        let _ = click!(s.hits.hvc[2]);
        for k in [Key::Home, Key::ArrowRight, Key::ArrowRight] {
            let _ = frame(&mut s, vec![key(k, true, Modifiers::NONE), key(k, false, Modifiers::NONE)]);
        }
        let id = s.hits.hvc_ids[2].unwrap();
        let caret = egui::TextEdit::load_state(&ctx, id).unwrap().cursor.char_range().unwrap();
        assert!(caret.is_empty() && caret.primary.index.0 > 0 && caret.primary.index.0 < valid.len());
        let _ = frame(&mut s, vec![Event::Paste("1".into())]);
        assert_eq!(s.hvc_refusals[2], Some(NumericRefusal::Length(33)));
        assert_eq!(s.hvc[2], valid);
        assert_eq!(egui::TextEdit::load_state(&ctx, id).unwrap().cursor.char_range(), Some(caret));
        assert_eq!(s.estimate, Some(two));
        assert!(s.hits.copy.is_none());
        let _ = frame(&mut s, all());
        let _ = frame(&mut s, vec![Event::Paste(valid)]);
        assert!(!s.refused());
        let out = click!(s.hits.copy);
        let expected = report(&two).unwrap();
        assert!(
            out.platform_output
                .commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == &expected))
        );

        // Explicitly load the boundary exercise to prove that rejected
        // fields cannot erase its existing real calculated gamut map.
        let _ = click!(s.hits.demo);
        let _ = click!(s.hits.convert);
        let outside = s.estimate.unwrap();
        assert!(!outside.in_gamut);
        let _ = click!(s.hits.map);
        let prior_map = s.mapped.unwrap();
        let _ = click!(s.hits.hvc[0]);
        let _ = frame(&mut s, all());
        let _ = frame(&mut s, vec![Event::Paste(format!("0.{}!", "0".repeat(30)))]);
        assert_eq!(s.hvc_refusals[0], Some(NumericRefusal::Length(33)));
        assert_eq!(s.estimate, Some(outside));
        assert_eq!(s.mapped, Some(prior_map));
        assert!(s.hits.copy.is_none() && s.hits.map_copy.is_none() && s.hits.inverse.is_none());
        // H/C are inactive on the neutral axis. An explicit mode/axis
        // change uses its independent valid input, not a hidden refusal.
        let _ = click!(s.hits.neutral);
        assert!(s.neutral && !s.refused());
        let _ = click!(s.hits.convert);
        assert!(s.estimate.is_some_and(|e| e.hvc.hue.is_none()));
        let _ = click!(s.hits.neutral);
        assert!(!s.neutral && s.refused());
        assert!(s.estimate.is_none() && s.hits.copy.is_none());
        let _ = click!(s.hits.load);
        assert!(!s.refused() && s.hvc_refusals.iter().all(Option::is_none));
        let _ = click!(s.hits.convert);
        assert_eq!(s.estimate.unwrap().exact_source, Some(candidate));
        eprintln!("NATIVE LOCAL ESTIMATE COMPLETE FORWARD INPUT, RETAINED EXACT SOURCE AND MAP EXECUTED");
    }

    #[test]
    fn native_local_estimate_complete_inverse_input_and_exact_recovery() {
        use egui::{Context, Event, Key, Modifiers, PointerButton, RawInput};
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let candidate = menrva_core::munsell::lookup_notation("5R 5/2").unwrap();
        let mut s = EstimateState::default();
        let mut turn = 0;
        let mut frame = |s: &mut EstimateState, events| {
            turn += 1;
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(900., 1500.))),
                    time: Some(f64::from(turn) / 60.),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, candidate),
            );
            output.textures_delta.clear();
            output
        };
        let pointer = |at, pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        let all = || {
            vec![
                Event::Key { key: Key::A, physical_key: Some(Key::A), pressed: true, repeat: false, modifiers: ctrl },
                Event::Key { key: Key::A, physical_key: Some(Key::A), pressed: false, repeat: false, modifiers: ctrl },
            ]
        };
        macro_rules! click {
            ($rect:expr) => {{
                let at = ($rect).unwrap().center();
                let _ = frame(&mut s, pointer(at, true));
                frame(&mut s, pointer(at, false))
            }};
        }
        let _ = frame(&mut s, vec![]);
        let _ = frame(&mut s, vec![]);
        let _ = click!(s.hits.mode_inverse);
        let _ = click!(s.hits.load);
        let _ = click!(s.hits.convert);
        let original = s.estimate.unwrap();
        assert_eq!(original.exact_source, Some(candidate));
        let draft = s.xy_y.clone();
        let m = source_metrics(candidate).unwrap();
        assert!((m.normalized_y_percent - 19.27575).abs() < 1e-9);
        for i in 0..3 {
            let valid = format!("{}{}", draft[i], "0".repeat(ESTIMATE_BYTES - draft[i].len()));
            assert_eq!(valid.len(), ESTIMATE_BYTES);
            assert_eq!(number(&valid), number(&draft[i]));
            let malformed = format!("{valid}!");
            assert!(number(&malformed).is_none());
            let _ = click!(s.hits.xyz[i]);
            let _ = frame(&mut s, all());
            let id = s.hits.xyz_ids[i].unwrap();
            let selection = egui::TextEdit::load_state(&ctx, id).unwrap().cursor.char_range().unwrap();
            let _ = frame(&mut s, vec![Event::Paste(malformed)]);
            assert_eq!(s.xy_y_refusals[i], Some(NumericRefusal::Length(33)));
            assert_eq!(s.xy_y, draft);
            assert_eq!(s.estimate, Some(original));
            assert_eq!(egui::TextEdit::load_state(&ctx, id).unwrap().cursor.char_range(), Some(selection));
            assert!(s.hits.copy.is_none() && s.hits.map.is_none());
            let _ = click!(s.hits.convert);
            assert_eq!(s.estimate, Some(original));
            let _ = click!(s.hits.xyz[i]);
            let _ = frame(&mut s, all());
            let _ = frame(&mut s, vec![Event::Paste(draft[i].clone())]);
            assert!(s.xy_y_refusals[i].is_none());
            assert_eq!(s.estimate, Some(original));
        }
        let _ = click!(s.hits.xyz[2]);
        let _ = frame(&mut s, all());
        let _ = frame(&mut s, vec![Event::Paste("é".repeat(17))]);
        assert_eq!(s.xy_y_refusals[2], Some(NumericRefusal::Length(34)));
        let _ = frame(&mut s, vec![Event::Paste("19.27575\n".into())]);
        assert_eq!(s.xy_y_refusals[2], Some(NumericRefusal::Control));
        assert_eq!(s.xy_y, draft);
        assert_eq!(s.estimate, Some(original));
        let valid = format!("{}{}", draft[2], "0".repeat(ESTIMATE_BYTES - draft[2].len()));
        let _ = frame(&mut s, vec![Event::Paste(valid.clone())]);
        assert_eq!(s.xy_y[2], valid);
        assert!(!s.refused() && s.estimate.is_none());
        let _ = click!(s.hits.convert);
        assert_eq!(s.estimate, Some(original));
        let out = click!(s.hits.copy);
        let expected = report(&original).unwrap();
        assert!(
            out.platform_output
                .commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == &expected))
        );
        assert_eq!(source_metrics(candidate), Some(m));
        eprintln!("NATIVE LOCAL ESTIMATE COMPLETE INVERSE INPUT, EXACT SOURCE RECOVERY AND COPY EXECUTED");
    }

    #[test]
    fn local_estimate_decimal_underflow_and_representable_subnormal_are_distinct() {
        for token in ["1e-400", "-1e-400", " +0.001E-999 ", "9e-999999"] {
            assert_eq!(checked_number(token), Err(NumberError::Underflow));
            assert!(number(token).is_none());
        }
        for token in ["0", "+0.000", "-0", "-.000E-400", "0e999999", "-0.000E-999999"] {
            assert_eq!(checked_number(token).unwrap(), 0., "{token}");
        }
        assert_eq!(checked_number("-0.000E-999999").unwrap().to_bits(), 1_u64 << 63);
        let tiny = checked_number("5e-324").unwrap();
        assert_eq!(tiny.to_bits(), 1);
        assert_eq!(checked_number("-5e-324").unwrap().to_bits(), (1_u64 << 63) | 1);
        assert_eq!(checked_number("100"), Ok(100.));
        assert_eq!(checked_number("2.5e0"), Ok(2.5));
        assert_eq!(checked_number("NaN"), Err(NumberError::Invalid));
        assert_eq!(checked_number("1e400"), Err(NumberError::Invalid));
        assert_eq!(checked_number(&format!("1.{}e-1", "0".repeat(30))), Err(NumberError::Invalid));
        assert_eq!(coordinate_text(0.), "0.00000000");
        assert_eq!(coordinate_text(2.5), "2.50000000");
        assert_eq!(coordinate_text(tiny).parse::<f64>().unwrap().to_bits(), 1);
        assert_ne!(coordinate_text(tiny), "0.00000000");
    }

    #[test]
    fn native_local_estimate_no_exact_seam_from_underflow_or_positive_subnormal() {
        use egui::{Context, Event, Key, Modifiers, PointerButton, RawInput};
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let candidate = menrva_core::munsell::lookup_notation("5R 5/2").unwrap();
        let seam = menrva_core::munsell::lookup_notation("10RP 5/2").unwrap();
        let source = source_metrics(seam).unwrap();
        let mut s = EstimateState::default();
        let mut turn = 0;
        let mut frame = |s: &mut EstimateState, events| {
            turn += 1;
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(900., 1500.))),
                    time: Some(f64::from(turn) / 60.),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, candidate),
            );
            output.textures_delta.clear();
            output
        };
        let pointer = |at, pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        let all = || {
            vec![
                Event::Key { key: Key::A, physical_key: Some(Key::A), pressed: true, repeat: false, modifiers: ctrl },
                Event::Key { key: Key::A, physical_key: Some(Key::A), pressed: false, repeat: false, modifiers: ctrl },
            ]
        };
        macro_rules! click {
            ($rect:expr) => {{
                let at = ($rect).unwrap().center();
                let _ = frame(&mut s, pointer(at, true));
                frame(&mut s, pointer(at, false))
            }};
        }
        macro_rules! field {
            ($field:expr, $token:expr) => {{
                let _ = click!(s.hits.hvc[$field]);
                let _ = frame(&mut s, all());
                let _ = frame(&mut s, vec![Event::Paste($token.into())]);
                assert_eq!(s.hvc[$field], $token);
                assert!(!s.refused(), "valid-length complete input is not a refused edit");
            }};
        }

        let _ = frame(&mut s, vec![]);
        let _ = frame(&mut s, vec![]);
        let _ = click!(s.hits.load);
        let _ = click!(s.hits.convert);
        assert_eq!(s.estimate.unwrap().exact_source, Some(candidate));
        for token in ["1e-400", "-1e-400"] {
            field!(0, token);
            assert!(s.estimate.is_none() && s.mapped.is_none());
            let _ = click!(s.hits.convert);
            assert!(s.estimate.is_none() && s.hits.copy.is_none() && s.hits.map.is_none() && s.hits.inverse.is_none());
            assert_eq!(
                s.error,
                Some(menrva_core::tr(
                    "A nonzero decimal entry rounds to zero at numerical precision. Enter a representable value or explicit zero; no numeric result admitted.",
                ))
            );
        }
        for token in ["0", "-0.000E-999999", "0e999999", "100"] {
            field!(0, token);
            let _ = click!(s.hits.convert);
            assert_eq!(s.estimate.unwrap().exact_source, Some(seam));
            assert!(s.error.is_none() && s.hits.copy.is_some());
        }
        let literal = s.estimate.unwrap();
        field!(0, "5e-324");
        let _ = click!(s.hits.convert);
        let nearby = s.estimate.unwrap();
        assert!(s.error.is_none());
        assert_eq!(nearby.hvc.hue.map(f64::to_bits), Some(1));
        assert_eq!(nearby.exact_source, None);
        assert_eq!(nearby.xy_y, literal.xy_y);
        assert_eq!(nearby.rgb, literal.rgb);
        let expected = report(&nearby).unwrap();
        assert!(expected.contains("Local numerical estimate — not an atlas chip"));
        assert!(expected.contains(&format!("H {}", coordinate_text(f64::from_bits(1)))));
        assert!(!expected.contains("Exact source ID") && !expected.contains("H 0.00000000"));
        let out = click!(s.hits.copy);
        assert!(
            out.platform_output
                .commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == &expected))
        );
        field!(0, "-5e-324");
        let _ = click!(s.hits.convert);
        assert!(
            s.estimate.is_none() && s.error.is_some(),
            "negative representable hue remains outside original domain"
        );

        field!(0, "0");
        field!(2, "5e-324");
        let _ = click!(s.hits.convert);
        let chromatic = s.estimate.unwrap();
        assert_eq!(chromatic.exact_source, None);
        assert_eq!(chromatic.hvc.hue, Some(0.));
        assert_eq!(chromatic.hvc.chroma.to_bits(), 1);
        assert!(report(&chromatic).unwrap().contains(&format!("C {}", coordinate_text(f64::from_bits(1)))));
        // The genuine source atlas row is untouched by every numerical
        // construction, including the legal 100 alias and rounded-code match.
        assert_eq!(source_metrics(seam), Some(source));
        assert_eq!(chips()[seam].rgb, literal.rgb);
        eprintln!(
            "NATIVE LOCAL ESTIMATE DECIMAL UNDERFLOW REFUSAL, EXPLICIT ZERO AND SUBNORMAL NUMERICAL IDENTITY EXECUTED"
        );
    }
}
