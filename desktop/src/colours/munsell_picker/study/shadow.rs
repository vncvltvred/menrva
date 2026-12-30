//! Shadow planning: two explicit reference calculations, never a brush or
//! palette edit. Inputs are actual selected atlas references; the preview is
//! a hypothetical signal, not a newly admitted Munsell chip.
#[cfg(test)]
use egui::Rect;
use egui::{Color32, Sense, Ui, vec2};

use super::notation_edit;
use menrva_core::{
    munsell::{chips, lookup_notation, notation, shadow},
    tr,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RatioMode {
    Direct,
    Anchor,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RatioOrigin {
    Direct(u8),
    NeutralPair { light: usize, shadow: usize },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    first: usize,
    second: Option<usize>,
    origin: RatioOrigin,
    ratio_bits: u64,
    value: u8,
}
struct Plan {
    key: Key,
    ratio: Vec<shadow::RatioRow>,
    heuristic: shadow::HeuristicRow,
}
pub(super) struct ShadowState {
    mode: RatioMode,
    percent: u8,
    anchor_lit: u8,
    anchor_dark: u8,
    second: String,
    second_refusal: Option<notation_edit::Refusal>,
    value: u8,
    plan: Option<Plan>,
    #[cfg(test)]
    pub(super) calculate: Option<Rect>,
    #[cfg(test)]
    pub(super) copy: Option<Rect>,
    #[cfg(test)]
    second_rect: Option<Rect>,
    #[cfg(test)]
    second_id: Option<egui::Id>,
    #[cfg(test)]
    direct_rect: Option<Rect>,
    #[cfg(test)]
    percent_id: Option<egui::Id>,
}
impl Default for ShadowState {
    fn default() -> Self {
        Self {
            mode: RatioMode::Anchor,
            percent: 50,
            anchor_lit: 8,
            anchor_dark: 5,
            second: String::new(),
            second_refusal: None,
            value: 40,
            plan: None,
            #[cfg(test)]
            calculate: None,
            #[cfg(test)]
            copy: None,
            #[cfg(test)]
            second_rect: None,
            #[cfg(test)]
            second_id: None,
            #[cfg(test)]
            direct_rect: None,
            #[cfg(test)]
            percent_id: None,
        }
    }
}
fn name(index: usize) -> String {
    chips().get(index).map(notation).unwrap_or_else(|| "?".into())
}
fn swatch(ui: &mut Ui, rgb: u32) {
    let [r, g, b] = [16, 8, 0].map(|s| ((rgb >> s) & 255) as u8);
    let (rect, _) = ui.allocate_exact_size(vec2(26., 18.), Sense::hover());
    ui.painter().rect_filled(rect, 2., Color32::from_rgb(r, g, b));
}
fn chip(ui: &mut Ui, index: usize, extra: String) {
    ui.horizontal_wrapped(|ui| {
        if let Some(c) = chips().get(index) {
            if c.in_gamut {
                swatch(ui, c.rgb);
            } else {
                ui.label(tr("Outside sRGB (not rendered)"));
            }
        }
        ui.label(name(index));
        ui.small(extra);
    });
}
/// Keep the ordinary three-decimal label, but distinguish an actual
/// tiny nonzero numerical residual from zero. It may be roundoff.
fn delta_text(value: f64) -> String {
    if value == 0.0 {
        return "0.000".to_owned();
    }
    let fixed = format!("{value:.3}");
    if fixed == "0.000" { format!("{value:.3e}") } else { fixed }
}
fn ratio_match(ui: &mut Ui, label: &str, m: shadow::Match) {
    ui.small(label);
    chip(ui, m.index, format!("ΔE00 {} · Y_C {:.4}%", delta_text(m.source_delta_e00), m.normalized_y_percent));
}
fn hvc_match(ui: &mut Ui, label: &str, m: shadow::HeuristicMatch) {
    ui.small(label);
    chip(ui, m.index, format!("V error {:+.2} · C error {:+.2}", m.value_error, m.chroma_error));
}
fn tsv(plan: &Plan) -> Option<String> {
    let mut out = String::from(
        "Shadow reference study — neutral scalar stimulus (not paint, measured light or calibrated display)\n",
    );
    match plan.key.origin {
        RatioOrigin::Direct(p) => out.push_str(&format!("Direct neutral intensity factor: {p}%\n")),
        RatioOrigin::NeutralPair { light, shadow } => {
            out.push_str(&format!("Ratio inferred from actual neutral pair: {} → {}\n", name(light), name(shadow)))
        }
    }
    out.push_str("Computed f64 values use round-trip decimal text, not measurement accuracy. D65 XYZ uses Yw=100; DeltaE00 compares unquantized numerical targets. C sample xy is undefined at black.\n"); // i18n: literal — canonical scientific TSV schema and provenance.
    // Keep the original first twelve column positions. Their two match
    // deltas have distinct names, then the additional actual result
    // coordinates and explicit display admission status.
    out.push_str("lit\tratio\tY_C_lit_%\tY_C_shadow_%\tneutral_equivalent_V\tD65_X\tD65_Y\tD65_Z\tclosest_source\tDeltaE00_closest_source\tclosest_in_sRGB\tDeltaE00_closest_in_sRGB\tC_sample_x\tC_sample_y\tD65_L*\tD65_a*\tD65_b*\tideal_display_sRGB_HEX\tideal_display_status\tclosest_source_display_status\n");
    for r in &plan.ratio {
        let [x, y, z] = r.d65_xyz;
        let [l, a, b] = r.d65_lab;
        let [cx, cy] = r.illuminant_c_xy.map_or_else(
            || ["undefined (black)".to_owned(), "undefined (black)".to_owned()],
            |v| v.map(|n| n.to_string()),
        );
        let (preview, preview_status) = r.ideal_srgb.map_or_else(
            || ("n/a".to_owned(), "outside sRGB; no preview"), // i18n: literal — canonical scientific TSV value.
            |rgb| (format!("#{rgb:06X}"), "displayable synthetic signal; not an atlas chip"), // i18n: literal — canonical scientific TSV value.
        );
        let closest_status = if chips().get(r.closest.index)?.in_gamut {
            "displayable atlas source" // i18n: literal — canonical scientific TSV value.
        } else {
            "outside sRGB atlas source" // i18n: literal — canonical scientific TSV value.
        };
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{x}\t{y}\t{z}\t{}\t{}\t{}\t{}\t{cx}\t{cy}\t{l}\t{a}\t{b}\t{preview}\t{preview_status}\t{closest_status}\n",
            name(r.light),
            r.ratio,
            r.light_normalized_y_percent,
            r.shadow_normalized_y_percent,
            r.neutral_equivalent_value,
            name(r.closest.index),
            r.closest.source_delta_e00,
            name(r.closest_in_gamut.index),
            r.closest_in_gamut.source_delta_e00
        ));
    }
    let h = &plan.heuristic;
    out.push_str("Artist heuristic (same hue, virtual V=-1 intercept; no physical prediction or continuous chip)\n");
    out.push_str("lit\ttarget_V\ttarget_C\tclosest\tV_error_closest\tC_error_closest\tclosest_in_sRGB\tV_error_closest_in_sRGB\tC_error_closest_in_sRGB\n");
    out.push_str(&format!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
        name(h.light),
        h.target_value,
        h.target_chroma,
        name(h.closest.index),
        h.closest.value_error,
        h.closest.chroma_error,
        name(h.closest_in_gamut.index),
        h.closest_in_gamut.value_error,
        h.closest_in_gamut.chroma_error
    ));
    Some(out)
}
impl ShadowState {
    fn key(&self, first: usize) -> Result<Key, String> {
        if let Some(reason) = self.second_refusal {
            return Err(reason.message());
        }
        let (ratio, origin) = match self.mode {
            RatioMode::Direct => (f64::from(self.percent) / 100., RatioOrigin::Direct(self.percent)),
            RatioMode::Anchor => {
                let a = lookup_notation(&format!("N{}", self.anchor_lit))
                    .ok_or_else(|| tr("Neutral reference unavailable.").to_owned())?;
                let b = lookup_notation(&format!("N{}", self.anchor_dark))
                    .ok_or_else(|| tr("Neutral reference unavailable.").to_owned())?;
                (
                    shadow::anchor_ratio(a, b).map_err(|e| e.to_string())?.ratio,
                    RatioOrigin::NeutralPair { light: a, shadow: b },
                )
            }
        };
        let second = if self.second.trim().is_empty() {
            None
        } else {
            let i = lookup_notation(&self.second)
                .ok_or_else(|| tr("Second light must be an exact source notation.").to_owned())?;
            if i == first {
                return Err(tr("Choose a different second light reference.").to_owned());
            }
            Some(i)
        };
        Ok(Key { first, second, origin, ratio_bits: ratio.to_bits(), value: self.value })
    }
    fn compute(key: Key) -> Result<Plan, String> {
        let ids = [Some(key.first), key.second].into_iter().flatten().collect::<Vec<_>>();
        let ratio = shadow::ratio_plan(&ids, f64::from_bits(key.ratio_bits)).map_err(|e| e.to_string())?;
        let heuristic = shadow::heuristic_row(key.first, f64::from(key.value) / 10.).map_err(|e| e.to_string())?;
        Ok(Plan { key, ratio, heuristic })
    }
    #[cfg(test)]
    pub(super) fn calculated(&self) -> bool {
        self.plan.is_some()
    }
    pub(super) fn show(&mut self, ui: &mut Ui, first: usize) {
        #[cfg(test)]
        {
            self.calculate = None;
            self.copy = None;
            self.second_rect = None;
            self.second_id = None;
            self.direct_rect = None;
            self.percent_id = None;
        }
        let Some(source) = chips().get(first) else {
            ui.label(tr("No exact light reference."));
            return;
        };
        ui.heading(tr("Shadow & value planning"));
        let clicked =
            ui.add_enabled(self.second_refusal.is_none(), egui::Button::new(tr("Calculate shadow references")));
        #[cfg(test)]
        {
            self.calculate = Some(clicked.rect);
        }
        ui.small(tr("Same matte surface, neutral unchanged light spectrum, common intensity factor; no colored bounce, gloss, physical paint or display calibration."));
        chip(ui, first, tr("Selected light reference").to_owned());
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.mode, RatioMode::Anchor, tr("Neutral pair"));
            let _direct = ui.selectable_value(&mut self.mode, RatioMode::Direct, tr("Direct ratio"));
            #[cfg(test)]
            {
                self.direct_rect = Some(_direct.rect);
            }
        });
        match self.mode {
            RatioMode::Anchor => {
                ui.label(tr("Common illumination factor from actual neutral references"));
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::DragValue::new(&mut self.anchor_lit).range(1..=10).prefix("Light N"));
                    self.anchor_dark = self.anchor_dark.min(self.anchor_lit);
                    ui.add(egui::DragValue::new(&mut self.anchor_dark).range(0..=self.anchor_lit).prefix("Shadow N"));
                });
            }
            RatioMode::Direct => {
                let _slider = ui.add(
                    egui::Slider::new(&mut self.percent, 0..=100).suffix("%").text(tr("Neutral intensity factor")),
                );
                #[cfg(test)]
                {
                    self.percent_id = Some(_slider.id);
                }
            }
        }
        ui.label(tr("Optional second lit reference · exact notation"));
        let id = ui.make_persistent_id("shadow second notation"); // i18n: literal — stable widget identity.
        let second =
            notation_edit::edit(ui, notation_edit::Layout::Shadow, id, &mut self.second, &mut self.second_refusal);
        #[cfg(test)]
        {
            self.second_rect = Some(second.rect);
            self.second_id = Some(id);
        }
        second.on_hover_text(tr("Exact full notation; edit the retained text after a refused input."));
        ui.separator();
        ui.label(tr("Independent artist V/C line"));
        ui.small(tr("Approximate same-hue path toward virtual V=−1, C=0 (not an actual chip); real shadow hue can shift. Value-first table choice."));
        let minimum = if source.hue.is_some() { 10 } else { 0 };
        self.value = self.value.clamp(minimum, source.value_tenths);
        let mut value = f32::from(self.value) / 10.;
        if ui
            .add(
                egui::DragValue::new(&mut value)
                    .range((f32::from(minimum) / 10.)..=(f32::from(source.value_tenths) / 10.))
                    .speed(0.1)
                    .fixed_decimals(1)
                    .prefix("Target V "),
            )
            .changed()
        {
            self.value = (value * 10.).round() as u8;
        }
        let key = match self.key(first) {
            Ok(k) => k,
            Err(e) => {
                ui.label(e);
                return;
            }
        };
        ui.small(format!("{} {:.6}", tr("Common linear Y ratio"), f64::from_bits(key.ratio_bits)));
        if clicked.clicked() {
            self.plan = match Self::compute(key) {
                Ok(p) => Some(p),
                Err(e) => {
                    ui.label(e);
                    None
                }
            };
        }
        let Some(plan) = self.plan.as_ref().filter(|p| p.key == key) else {
            ui.small(tr("Calculate for these inputs; previous results are not relabeled."));
            return;
        };
        ui.separator();
        ui.label(tr("Neutral scalar stimulus"));
        for r in &plan.ratio {
            ui.label(name(r.light));
            ui.label(format!(
                "Y_C {:.4}% → {:.4}% · neutral equivalent V {:.3}",
                r.light_normalized_y_percent, r.shadow_normalized_y_percent, r.neutral_equivalent_value
            ));
            if let Some(rgb) = r.ideal_srgb {
                ui.horizontal_wrapped(|ui| {
                    swatch(ui, rgb);
                    ui.small(format!("{} #{rgb:06X}", tr("Ideal signal preview (not a chip)")));
                });
            } else {
                ui.small(tr("Ideal signal outside sRGB; no clipped sample rendered."));
            }
            ratio_match(ui, tr("Nearest unquantized source target"), r.closest);
            ratio_match(ui, tr("Nearest actual in-sRGB source target"), r.closest_in_gamut);
            ui.separator();
        }
        ui.small(tr("Numerical labels are rounded. Very small nonzero differences may reflect arithmetic roundoff; no measurement uncertainty is assessed."));
        let h = &plan.heuristic;
        ui.label(tr("Artist same-hue V/C heuristic · selected first light"));
        ui.label(format!(
            "V {:.2} / C {:.2} ({})",
            h.target_value,
            h.target_chroma,
            h.hue.map_or("N", menrva_core::munsell::hue_label)
        ));
        hvc_match(ui, tr("Nearest actual row (V first, C second)"), h.closest);
        hvc_match(ui, tr("Nearest actual in-sRGB row"), h.closest_in_gamut);
        let copy = ui.button(tr("Copy shadow study (TSV)"));
        #[cfg(test)]
        {
            self.copy = Some(copy.rect);
        }
        if copy.clicked() {
            if let Some(text) = tsv(plan) {
                ui.ctx().copy_text(text);
            } else {
                ui.label(tr("Target unavailable"));
            }
        }
        ui.small(tr("Read-only. Brush, candidate, stored palettes and artwork remain unchanged."));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};

    #[test]
    fn native_shadow_actual_99_unity_99_gamut_and_exact_source_clipboard() {
        use egui::{
            FullOutput, OutputCommand, Shape,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
        };
        use menrva_core::munsell::source_metrics;
        let mut state = ShadowState::default();
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let first = lookup_notation("7.5G 9/10").unwrap();
        let second = lookup_notation("2.5R 1/2").unwrap();
        assert!(!chips()[first].in_gamut);
        assert_eq!(chips()[first].rgb, 0x49ffc7);
        let mut time = 0.;
        let mut run = |s: &mut ShadowState, events| {
            time += 1. / 60.;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(680., 2500.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, first),
            );
            out.textures_delta.clear();
            out
        };
        let pointer = |at, pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        let click = |s: &mut ShadowState, at: Pos2, run: &mut dyn FnMut(&mut ShadowState, Vec<Event>) -> FullOutput| {
            let _ = run(s, pointer(at, true));
            let out = run(s, pointer(at, false));
            let _ = run(s, vec![]);
            out
        };
        let copied = |out: FullOutput| {
            out.platform_output.commands.into_iter().find_map(|command| match command {
                OutputCommand::CopyText(text) => Some(text),
                _ => None,
            })
        };
        macro_rules! hit {
            ($field:ident) => {{
                let at = state.$field.expect(stringify!($field)).center();
                click(&mut state, at, &mut run)
            }};
        }
        // Real accessible slider SetValue requests, routed by the pinned
        // egui Slider's own action adapter and u8 bounds, not assignments.
        let select_percent =
            |s: &mut ShadowState, value: u8, run: &mut dyn FnMut(&mut ShadowState, Vec<Event>) -> FullOutput| {
                let before = s.percent;
                assert_ne!(before, value);
                let id = s.percent_id.unwrap();
                let out = run(
                    s,
                    vec![Event::AccessKitActionRequest(ActionRequest {
                        action: Action::SetValue,
                        target_tree: TreeId::ROOT,
                        target_node: id.accesskit_id(),
                        data: Some(ActionData::NumericValue(f64::from(value))),
                    })],
                );
                assert_eq!(s.percent, value);
                assert!(s.copy.is_none(), "changed intensity cannot expose the previous plan's copy");
                assert!(!out.platform_output.commands.iter().any(|c| matches!(c, OutputCommand::CopyText(_))));
                let _ = run(s, vec![]);
                assert!(s.copy.is_none());
            };
        fn has_label(shape: &Shape, text: &str) -> bool {
            match shape {
                Shape::Text(t) => t.galley.text().contains(text),
                Shape::Vec(children) => children.iter().any(|s| has_label(s, text)),
                _ => false,
            }
        }
        fn has_swatch(shape: &Shape, color: Color32) -> bool {
            match shape {
                Shape::Rect(r) => {
                    r.fill == color && (r.rect.width() - 26.).abs() < 0.1 && (r.rect.height() - 18.).abs() < 0.1
                }
                Shape::Vec(children) => children.iter().any(|s| has_swatch(s, color)),
                _ => false,
            }
        }
        let has_fill = |out: &FullOutput, rgb: u32| {
            let [r, g, b] = [16, 8, 0].map(|shift| ((rgb >> shift) & 255) as u8);
            out.shapes.iter().any(|s| has_swatch(&s.shape, Color32::from_rgb(r, g, b)))
        };
        let visible = |out: &FullOutput, text: &str| out.shapes.iter().any(|s| has_label(&s.shape, text));
        fn receipt_rows(text: &str) -> Vec<Vec<&str>> {
            let mut lines = text.lines().skip_while(|line| !line.starts_with("lit\tratio\t"));
            assert_eq!(lines.next().unwrap().split('\t').count(), 20);
            lines.take(2).map(|line| line.split('\t').collect()).collect()
        }
        let _ = run(&mut state, vec![]);
        let _ = run(&mut state, vec![]);
        hit!(direct_rect);
        assert_eq!(state.mode, RatioMode::Direct);
        hit!(second_rect);
        let _ = run(&mut state, vec![Event::Paste("2.5R 1/2".into())]);
        let _ = run(&mut state, vec![]);
        assert_eq!(state.second, "2.5R 1/2");
        assert!(state.second_refusal.is_none());

        select_percent(&mut state, 99, &mut run);
        hit!(calculate);
        let out = run(&mut state, vec![]);
        let p = state.plan.as_ref().unwrap();
        let below = p.ratio[0];
        assert_eq!(p.ratio[1].light, second);
        assert_eq!(below.ratio.to_bits(), 0.99_f64.to_bits());
        assert_eq!(below.ideal_srgb, Some(0x48fec6));
        assert!(visible(&out, "Ideal signal preview (not a chip) #48FEC6"));
        assert!(has_fill(&out, 0x48fec6));
        assert!(!has_fill(&out, 0x49ffc7));
        let below_copy = tsv(p).unwrap();
        assert_eq!(copied(hit!(copy)).unwrap(), below_copy);
        let rows = receipt_rows(&below_copy);
        assert_eq!(&rows[0][17..19], &["#48FEC6", "displayable synthetic signal; not an atlas chip"]);

        let old_copy = state.copy.unwrap().center();
        select_percent(&mut state, 100, &mut run);
        assert_eq!(state.plan.as_ref().unwrap().ratio[0], below);
        assert_eq!(copied(click(&mut state, old_copy, &mut run)), None);
        hit!(calculate);
        let out = run(&mut state, vec![]);
        let p = state.plan.as_ref().unwrap();
        assert!(visible(&out, "Ideal signal outside sRGB; no clipped sample rendered."));
        assert!(!visible(&out, "Ideal signal preview (not a chip) #49FFC7"));
        assert!(!has_fill(&out, 0x49ffc7) && !has_fill(&out, 0x48fec6));
        for r in &p.ratio {
            let src = source_metrics(r.light).unwrap();
            assert_eq!(r.ratio.to_bits(), 1_f64.to_bits());
            assert_eq!(r.d65_xyz.map(f64::to_bits), src.d65_xyz.map(f64::to_bits));
            assert_eq!(r.d65_lab.map(f64::to_bits), src.d65_lab.map(f64::to_bits));
            assert_eq!(r.closest.index, r.light);
            assert_eq!(r.closest.source_delta_e00.to_bits(), 0_f64.to_bits());
        }
        assert_eq!(p.ratio[0].ideal_srgb, None);
        let at_unity = p.ratio[0];
        let expected = tsv(p).unwrap();
        let unity_copy = copied(hit!(copy)).unwrap();
        assert_eq!(unity_copy, expected);
        let rows = receipt_rows(&unity_copy);
        assert_eq!(&rows[0][17..20], &["n/a", "outside sRGB; no preview", "outside sRGB atlas source"]);
        for (i, row) in rows.into_iter().enumerate() {
            let src = source_metrics([first, second][i]).unwrap();
            assert_eq!(row[0], name([first, second][i]));
            assert_eq!(row[1].parse::<f64>().unwrap().to_bits(), 1_f64.to_bits());
            for (column, value) in [
                (5, src.d65_xyz[0]),
                (6, src.d65_xyz[1]),
                (7, src.d65_xyz[2]),
                (14, src.d65_lab[0]),
                (15, src.d65_lab[1]),
                (16, src.d65_lab[2]),
            ] {
                assert_eq!(row[column].parse::<f64>().unwrap().to_bits(), value.to_bits());
            }
        }
        let old_copy = state.copy.unwrap().center();
        select_percent(&mut state, 99, &mut run);
        assert_eq!(state.plan.as_ref().unwrap().ratio[0], at_unity);
        assert_eq!(copied(click(&mut state, old_copy, &mut run)), None);
        hit!(calculate);
        let out = run(&mut state, vec![]);
        assert_eq!(state.plan.as_ref().unwrap().ratio[0], below);
        assert!(has_fill(&out, 0x48fec6) && !has_fill(&out, 0x49ffc7));
        assert!(!visible(&out, "Ideal signal outside sRGB; no clipped sample rendered."));
        assert_eq!(copied(hit!(copy)).unwrap(), below_copy);
        eprintln!(
            "NATIVE SHADOW 99 UNITY 99 ACTUAL SLIDER, UNCLIPPED PREVIEWS, EXACT CLIPBOARD AND STALE COPY REFUSAL EXECUTED"
        );
    }

    #[test]
    fn native_shadow_copy_roundtrip_actual_sources_and_display_refusal() {
        let mut state = ShadowState::default();
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let first = lookup_notation("N8").unwrap();
        let second = lookup_notation("7.5PB 1/38").unwrap();
        state.second = "7.5PB 1/38".into();
        let mut time = 0.;
        // This fixture has no painter. Retain each frame's actual texture commands alongside the input checks.
        let mut texture_observations = Vec::new();
        let mut frame_count = 0usize;
        let mut run = |s: &mut ShadowState, events| {
            frame_count += 1;
            time += 1. / 60.;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600., 2000.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, first),
            );
            texture_observations
                .push((std::mem::take(&mut out.textures_delta.set), std::mem::take(&mut out.textures_delta.free)));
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
            ($field:ident) => {{
                let at = state.$field.unwrap().center();
                let _ = run(&mut state, pointer(at, true));
                run(&mut state, pointer(at, false))
            }};
        }
        let _ = run(&mut state, vec![]);
        let _ = run(&mut state, vec![]);
        let _ = click!(calculate);
        let expected = |p: &Plan| {
            assert_eq!(p.ratio.iter().map(|r| r.light).collect::<Vec<_>>(), [first, second]);
            let text = tsv(p).unwrap();
            let mut rows = text.lines().skip_while(|l| !l.starts_with("lit\tratio\t"));
            let header: Vec<_> = rows.next().unwrap().split('\t').collect();
            assert_eq!(header.len(), 20);
            assert_eq!(header.iter().copied().collect::<std::collections::BTreeSet<_>>().len(), header.len());
            for r in &p.ratio {
                let c: Vec<_> = rows.next().unwrap().split('\t').collect();
                assert_eq!(c.len(), header.len());
                assert_eq!(c[0], name(r.light));
                assert_eq!(c[8], name(r.closest.index));
                assert_eq!(c[10], name(r.closest_in_gamut.index));
                let [x, y, z] = r.d65_xyz;
                let [l, a, b] = r.d65_lab;
                for (column, number) in [
                    (1, r.ratio),
                    (2, r.light_normalized_y_percent),
                    (3, r.shadow_normalized_y_percent),
                    (4, r.neutral_equivalent_value),
                    (5, x),
                    (6, y),
                    (7, z),
                    (9, r.closest.source_delta_e00),
                    (11, r.closest_in_gamut.source_delta_e00),
                    (14, l),
                    (15, a),
                    (16, b),
                ] {
                    assert_eq!(
                        c[column].parse::<f64>().unwrap().to_bits(),
                        number.to_bits(),
                        "exact replay of {}",
                        header[column]
                    );
                }
                if let Some([x, y]) = r.illuminant_c_xy {
                    assert_eq!(c[12].parse::<f64>().unwrap().to_bits(), x.to_bits());
                    assert_eq!(c[13].parse::<f64>().unwrap().to_bits(), y.to_bits());
                } else {
                    assert_eq!(&c[12..14], &["undefined (black)"; 2]);
                }
                if let Some(rgb) = r.ideal_srgb {
                    assert_eq!(c[17], format!("#{rgb:06X}"));
                    assert_eq!(c[18], "displayable synthetic signal; not an atlas chip");
                } else {
                    assert_eq!(c[17], "n/a");
                    assert_eq!(c[18], "outside sRGB; no preview");
                }
                assert_eq!(
                    c[19],
                    if chips()[r.closest.index].in_gamut {
                        "displayable atlas source"
                    } else {
                        "outside sRGB atlas source"
                    }
                );
            }
            assert!(rows.next().unwrap().starts_with("Artist heuristic"));
            let hcols: Vec<_> = rows.next().unwrap().split('\t').collect();
            assert_eq!(hcols.len(), 9);
            assert_eq!(hcols.iter().copied().collect::<std::collections::BTreeSet<_>>().len(), hcols.len());
            let h: Vec<_> = rows.next().unwrap().split('\t').collect();
            for (column, number) in [
                (1, p.heuristic.target_value),
                (2, p.heuristic.target_chroma),
                (4, p.heuristic.closest.value_error),
                (5, p.heuristic.closest.chroma_error),
                (7, p.heuristic.closest_in_gamut.value_error),
                (8, p.heuristic.closest_in_gamut.chroma_error),
            ] {
                assert_eq!(h[column].parse::<f64>().unwrap().to_bits(), number.to_bits());
            }
            text
        };
        let p = state.plan.as_ref().unwrap();
        let r = p.ratio[0];
        // Real default neutral pair: independent exact polynomial
        // N8=57.61962752%, N5=19.27184375%. Old nine-place
        // copy reconstituted a different factor and different Y.
        assert!((r.ratio - 0.334_466_649_290_828_3).abs() < 1e-14);
        let old = format!("{:.9}", r.ratio).parse::<f64>().unwrap();
        assert_ne!(old.to_bits(), r.ratio.to_bits());
        assert!((r.light_normalized_y_percent * old - r.shadow_normalized_y_percent).abs() > 1e-8);
        assert_eq!(r.ideal_srgb, Some(0x797979));
        assert_eq!(p.ratio[1].illuminant_c_xy, Some([0.168, 0.014]));
        assert!(p.ratio[1].ideal_srgb.is_none(), "negative linear sRGB green is not a clipped display signal");
        let receipt = expected(p);
        let _ = run(&mut state, vec![]);
        let out = click!(copy);
        assert!(
            out.platform_output.commands.iter().any(|c| matches!(c,egui::OutputCommand::CopyText(t) if t==&receipt))
        );
        assert_eq!(delta_text(0.0), "0.000");
        assert_eq!(delta_text(-0.0), "0.000");
        assert_eq!(delta_text(0.00000012), "1.200e-7");
        assert_eq!(delta_text(3.365851606), "3.366");
        // Black is an actual separate source state: zero XYZ, no sample
        // xy, displayable black, never a made-up chromatic black coordinate.
        state.mode = RatioMode::Direct;
        state.percent = 0;
        let _ = run(&mut state, vec![]);
        assert!(state.copy.is_none(), "changed factor cannot copy the previous receipt");
        let _ = click!(calculate);
        let p = state.plan.as_ref().unwrap();
        assert!(p.ratio.iter().all(|r| r.d65_xyz == [0.; 3] && r.illuminant_c_xy.is_none() && r.ideal_srgb == Some(0)));
        let receipt = expected(p);
        let _ = run(&mut state, vec![]);
        let out = click!(copy);
        assert!(
            out.platform_output.commands.iter().any(|c| matches!(c,egui::OutputCommand::CopyText(t) if t==&receipt))
        );
        assert_eq!(texture_observations.len(), frame_count, "every frame's texture commands observed");
        assert!(texture_observations.iter().any(|(set, _)| !set.is_empty()), "actual texture updates observed");
        eprintln!("NATIVE SHADOW EXACT NUMERIC SOURCE RECEIPT AND UNCLIPPED DISPLAY ADMISSION EXECUTED");
    }

    #[test]
    fn munsell_shadow_native_controls_two_routes_and_stale_report() {
        let mut state = ShadowState::default();
        let ctx = Context::default();
        let first = lookup_notation("10B 7/12").unwrap();
        state.second = "5R 6/8".into();
        let mut time = 0.;
        let mut run = |s: &mut ShadowState, events: Vec<Event>| {
            time += 1. / 60.;
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480., 1600.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    s.show(ui, first);
                },
            );
            output.textures_delta.clear();
            output
        };
        fn click(
            run: &mut impl FnMut(&mut ShadowState, Vec<Event>) -> egui::FullOutput,
            s: &mut ShadowState,
            p: Pos2,
        ) -> egui::FullOutput {
            run(s, vec![Event::PointerMoved(p)]);
            run(
                s,
                vec![Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                }],
            );
            run(
                s,
                vec![Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
            )
        }
        run(&mut state, vec![]);
        run(&mut state, vec![]);
        let at = state.calculate.unwrap().center();
        click(&mut run, &mut state, at);
        let p = state.plan.as_ref().unwrap();
        assert_eq!(p.ratio.len(), 2);
        assert_eq!(p.heuristic.light, first);
        assert_eq!(p.heuristic.target_chroma, 7.5);
        let expected_text = tsv(p).unwrap();
        run(&mut state, vec![]);
        let at = state.copy.unwrap().center();
        let output = click(&mut run, &mut state, at);
        assert!(
            output
                .platform_output
                .commands
                .iter()
                .any(|v| matches!(v,egui::OutputCommand::CopyText(s) if s==&expected_text))
        );
        state.second = "5R 6.5/8".into();
        run(&mut state, vec![]);
        assert!(state.copy.is_none(), "invalid changed inputs must not expose stale copy");
        state.second = "".into();
        run(&mut state, vec![]);
        assert!(state.copy.is_none(), "changed valid inputs also require actual calculation");
    }

    #[test]
    fn native_shadow_second_light_complete_notation_and_refusal_preserves_plan() {
        let mut state = ShadowState::default();
        let ctx = Context::default();
        // Keep the input/layout sequence independent of asynchronous system font reloading.
        crate::look::install_fonts_now(&ctx);
        let first = lookup_notation("10B 7/12").unwrap();
        let old_second = lookup_notation("5R 6/8").unwrap();
        let next_second = lookup_notation("5R 5/2").unwrap();
        state.second = "5R 6/8".into();
        let mut turn = 0;
        // This fixture has no painter. Retain each frame's actual texture commands alongside the input checks.
        let mut texture_observations = Vec::new();
        let mut frame = |state: &mut ShadowState, events| {
            turn += 1;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480., 1600.))),
                    time: Some(f64::from(turn) / 60.),
                    events,
                    ..Default::default()
                },
                |ui| state.show(ui, first),
            );
            texture_observations
                .push((std::mem::take(&mut out.textures_delta.set), std::mem::take(&mut out.textures_delta.free)));
            assert!(out.textures_delta.is_empty());
            out
        };
        let pointer = |at, pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        let select_all = || {
            vec![
                Event::Key {
                    key: egui::Key::A,
                    physical_key: Some(egui::Key::A),
                    pressed: true,
                    repeat: false,
                    modifiers: ctrl,
                },
                Event::Key {
                    key: egui::Key::A,
                    physical_key: Some(egui::Key::A),
                    pressed: false,
                    repeat: false,
                    modifiers: ctrl,
                },
            ]
        };
        macro_rules! click {
            ($field:ident) => {{
                let at = state.$field.unwrap().center();
                let _ = frame(&mut state, pointer(at, true));
                frame(&mut state, pointer(at, false))
            }};
        }
        let _ = frame(&mut state, vec![]);
        let _ = frame(&mut state, vec![]);
        let _ = click!(calculate);
        let initial = state.plan.as_ref().unwrap().key;
        let initial_report = tsv(state.plan.as_ref().unwrap()).unwrap();
        assert_eq!(initial.second, Some(old_second));
        let _ = click!(second_rect);
        let _ = frame(&mut state, select_all());
        let _ = frame(&mut state, vec![Event::Paste("5GY 5/4".into())]);
        assert_eq!(state.second, "5GY 5/4");
        assert!(state.copy.is_none());
        let _ = frame(&mut state, select_all());
        let selected = egui::TextEdit::load_state(&ctx, state.second_id.unwrap()).unwrap().cursor.char_range().unwrap();
        assert!(!selected.is_empty());
        let valid = format!("5R 5/2{}", " ".repeat(58));
        let malformed = format!("{valid}!");
        assert_eq!(lookup_notation(&valid), Some(next_second));
        assert!(lookup_notation(&malformed).is_none());
        let _ = frame(&mut state, vec![Event::Paste(malformed)]);
        assert_eq!(state.second_refusal, Some(super::super::notation_edit::Refusal::Length(65)));
        assert_eq!(state.second, "5GY 5/4");
        assert_eq!(
            egui::TextEdit::load_state(&ctx, state.second_id.unwrap()).unwrap().cursor.char_range(),
            Some(selected)
        );
        assert!(state.copy.is_none());
        let _ = click!(calculate);
        assert_eq!(state.plan.as_ref().unwrap().key, initial);
        assert_eq!(tsv(state.plan.as_ref().unwrap()).unwrap(), initial_report);
        assert!(state.copy.is_none());
        let _ = click!(second_rect);
        let _ = frame(&mut state, select_all());
        let _ = frame(&mut state, vec![Event::Paste(valid)]);
        assert!(state.second_refusal.is_none());
        assert_eq!(state.second.len(), 64);
        assert!(state.copy.is_none(), "corrected new exact source still requires Calculate");
        // Calculate was registered disabled before the editor accepted the correction.
        // Publish its enabled widget for egui's next-pass pointer hit test.
        let _ = frame(&mut state, vec![]);
        let _ = click!(calculate);
        let p = state.plan.as_ref().unwrap();
        assert_eq!(p.key.second, Some(next_second));
        assert_eq!(p.ratio.iter().map(|r| r.light).collect::<Vec<_>>(), [first, next_second]);
        let receipt = tsv(p).unwrap();
        assert!(receipt.contains("5R 5/2"));
        let out = click!(copy);
        assert!(
            out.platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == &receipt))
        );
        assert_eq!(texture_observations.len(), turn as usize, "every frame's texture commands observed");
        assert!(texture_observations.iter().any(|(set, _)| !set.is_empty()), "actual texture updates observed");
        eprintln!("NATIVE SHADOW SECOND LIGHT COMPLETE INPUT, REFUSED STALE PLAN AND EXACT COPY EXECUTED");
    }
}
