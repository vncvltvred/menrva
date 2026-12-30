//! Detached cylindrical pore threshold and displacement-history comparison.
use egui::{Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::capillary_hysteresis::{self as lab, Comparison, Error, Input, Position, State},
    tr,
};
use std::fmt::Write;

const COLORS: [Color32; 3] =
    [Color32::from_rgb(93, 166, 174), Color32::from_rgb(210, 144, 90), Color32::from_rgb(147, 132, 199)];
#[cfg(test)]
#[derive(Default)]
struct Hits {
    fields: [Option<egui::Id>; 15],
    evaluate: Option<Rect>,
    copy: Option<Rect>,
}
pub(super) struct CapillaryHysteresisPanel {
    draft: Input,
    evaluated: Option<Comparison>,
    notice: Option<Error>,
    #[cfg(test)]
    hits: Hits,
}
impl Default for CapillaryHysteresisPanel {
    fn default() -> Self {
        let draft = Input::default();
        let evaluated = lab::compare(draft);
        Self {
            draft,
            notice: evaluated.as_ref().err().copied(),
            evaluated: evaluated.ok(),
            #[cfg(test)]
            hits: Hits::default(),
        }
    }
}
fn position_name(p: Position) -> &'static str {
    match p {
        Position::Below => tr("Below liquid advancing threshold"),
        Position::AtAdvance => tr("Exactly at advancing threshold"),
        Position::Between => tr("Between advancing and receding thresholds"),
        Position::AtRecede => tr("Exactly at receding threshold"),
        Position::Above => tr("Above liquid receding threshold"),
        Position::AtBoth => tr("Both thresholds coincide here"),
    }
}
fn position_key(p: Position) -> &'static str {
    match p {
        Position::Below => "below_advance",
        Position::AtAdvance => "at_advance",
        Position::Between => "between",
        Position::AtRecede => "at_recede",
        Position::Above => "above_recede",
        Position::AtBoth => "at_both",
    }
}
impl CapillaryHysteresisPanel {
    #[cfg(test)]
    pub(super) fn evidence(&self) -> Comparison {
        self.evaluated.expect("admitted test comparison") // i18n: literal — test diagnostic.
    }
    fn evaluate(&mut self) {
        match lab::compare(self.draft) {
            Ok(c) => {
                self.evaluated = Some(c);
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }
    fn receipt(&self) -> Option<String> {
        let c = self.evaluated?;
        let i = c.input;
        let mut s = String::new();
        writeln!(&mut s, "menrva_virtual_binary_cylindrical_pore_thresholds_v1").ok()?;
        writeln!(
            &mut s,
            "scope\tindependent_equal_length_cylinders_two_reservoirs_binary_volume_no_meniscus_shape_or_flow"
        )
        .ok()?;
        writeln!(&mut s, "pressure_sign\tother_minus_liquid").ok()?;
        writeln!(
            &mut s,
            "equal_threshold_convention\tretain_previous_binary_endpoint_not_determined_physical_saturation"
        )
        .ok()?;
        writeln!(
            &mut s,
            "surface_tension_q1024\t{}\ntarget_pressure_q1024\t{}\nreversal_pressure_q1024\t{}",
            i.tension, i.target, i.reversal
        )
        .ok()?;
        writeln!(&mut s,"family\tradius_q1024\tcount\tadvancing_cos_q1024\treceding_cos_q1024\tadvance_pressure_ratio\trecede_pressure_ratio\ttarget_position\treversal_position\tvolume_weight").ok()?;
        for ((name, t), f) in ["A", "B", "C"].into_iter().zip(c.thresholds).zip(i.families) {
            writeln!(
                &mut s,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                name,
                f.radius,
                f.count,
                f.advancing_cos,
                f.receding_cos,
                t.advance,
                t.recede,
                position_key(t.target_position),
                position_key(t.reversal_position),
                t.volume
            )
            .ok()?;
        }
        writeln!(&mut s, "total_volume_weight\t{}", c.total_volume).ok()?;
        writeln!(&mut s,"history\tpressure_q1024\tfamily_a_liquid\tfamily_b_liquid\tfamily_c_liquid\tliquid_weight\tother_weight\tliquid_pore_volume_fraction").ok()?;
        for ((name, p), sample) in [
            ("wet_to_target", i.target),
            ("dry_to_target", i.target),
            ("wet_to_reversal", i.reversal),
            ("reversal_to_target", i.target),
        ]
        .into_iter()
        .zip(c.histories)
        {
            let [a, b, c] = sample.filled;
            writeln!(
                &mut s,
                "{name}\t{p}\t{a}\t{b}\t{c}\t{}\t{}\t{}",
                sample.liquid_volume, sample.other_volume, sample.occupied_fraction
            )
            .ok()?;
        }
        Some(s)
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Pore entry · drainage, refill and pressure history"));
        ui.small(tr("Three independent families of equal-length, straight cylindrical ideal pores communicate with two pressure-controlled reservoirs. The common pressure is the other-phase pressure minus the liquid pressure. A liquid contact angle during advance can differ from the angle during recession. The two capillary thresholds then differ, allowing different occupied volumes at the same pressure in this binary displacement illustration."));
        ui.separator();
        ui.strong(tr("Declared virtual conditions (draft)"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Target signed pressure (per 1024 reference)"));
            let _p = ui.add(egui::DragValue::new(&mut self.draft.target).range(-lab::MAX_PRESSURE..=lab::MAX_PRESSURE));
            ui.label(tr("Drainage turn pressure (per 1024 reference)"));
            let _r =
                ui.add(egui::DragValue::new(&mut self.draft.reversal).range(-lab::MAX_PRESSURE..=lab::MAX_PRESSURE));
            ui.label(tr("Interfacial tension (per 1024 reference)"));
            let _g = ui.add(egui::DragValue::new(&mut self.draft.tension).range(0..=lab::MAX_TENSION));
            #[cfg(test)]
            {
                self.hits.fields[0] = Some(_p.id);
                self.hits.fields[1] = Some(_r.id);
                self.hits.fields[2] = Some(_g.id);
            }
        });
        for ((name, f), _hit_base) in [tr("Pore family A"), tr("Pore family B"), tr("Pore family C")]
            .into_iter()
            .zip(&mut self.draft.families)
            .zip([3, 7, 11])
        {
            ui.strong(name);
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Radius (per 1024 reference lengths)"));
                let _radius = ui.add(egui::DragValue::new(&mut f.radius).range(0..=lab::MAX_RADIUS));
                ui.label(tr("Equal-length tube count"));
                let _n = ui.add(egui::DragValue::new(&mut f.count).range(0..=lab::MAX_COUNT));
                #[cfg(test)]
                {
                    if let Some(hit) = self.hits.fields.get_mut(_hit_base) {
                        *hit = Some(_radius.id);
                    }
                    if let Some(hit) = self.hits.fields.get_mut(_hit_base + 1) {
                        *hit = Some(_n.id);
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Advancing angle cosine (per 1024)"));
                let _a = ui.add(egui::DragValue::new(&mut f.advancing_cos).range(-lab::MAX_COS..=lab::MAX_COS));
                ui.label(tr("Receding angle cosine (per 1024)"));
                let _r = ui.add(egui::DragValue::new(&mut f.receding_cos).range(-lab::MAX_COS..=lab::MAX_COS));
                #[cfg(test)]
                {
                    if let Some(hit) = self.hits.fields.get_mut(_hit_base + 2) {
                        *hit = Some(_a.id);
                    }
                    if let Some(hit) = self.hits.fields.get_mut(_hit_base + 3) {
                        *hit = Some(_r.id);
                    }
                }
            });
            ui.small(format!(
                "{} {:.3}° / {:.3}°",
                tr("Draft advancing / receding angle"),
                angle(f.advancing_cos),
                angle(f.receding_cos)
            ));
        }
        ui.small(tr("Angles are measured through the liquid. The user declares exact signed cosines rather than rounding an angle to a pressure threshold. Larger advancing angle means a smaller or equal cosine. Negative pressure means liquid overpressure relative to the other phase. Radius 1/4–4, count 1–64, interfacial tension 1/4–2, pressure −8–8, cosine −1000/1024–1000/1024. The drainage reversal must be at or above the target pressure. Reference pressure is twice the reference interfacial tension divided by the reference radius."));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Illustrative pore threshold example")).clicked() {
                self.draft = Input::default();
            }
            if ui.button(tr("Equal-angle control")).clicked() {
                for f in &mut self.draft.families {
                    f.receding_cos = f.advancing_cos;
                }
            }
            let run = ui.button(tr("Evaluate pore history comparison"));
            #[cfg(test)]
            {
                self.hits.evaluate = Some(run.rect);
            }
            if run.clicked() {
                self.evaluate();
            }
        });
        if let Some(e) = self.notice {
            let why = match e {
                Error::Geometry => tr("Pore radius or tube count outside declared range"),
                Error::Angles => tr("Advancing / receding angle cosine outside declared range or reversed"),
                Error::Tension => tr("Virtual interfacial tension outside declared range"),
                Error::Pressure => tr("Signed virtual pressure outside declared range"),
                Error::Order => tr("The return pressure cannot exceed the drainage turn pressure"),
                Error::Ledger => tr("Virtual threshold or pore volume check failed"),
            };
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{}: {why}", tr("Evaluated pore histories unchanged")),
            );
        }
        let Some(c) = self.evaluated else {
            return;
        };
        if self.draft != c.input {
            ui.small(tr("Draft changed; intervals, pore volume bars and Copy retain the last admitted history until Evaluate succeeds."));
        }
        ui.separator();
        ui.strong(tr("Evaluated source conditions (frozen)"));
        let c = &c;
        ui.monospace(format!(
            "{} {}/1024 · {} {}/1024 · {} {}/1024",
            tr("Target pressure"),
            c.input.target,
            tr("Drainage turn pressure"),
            c.input.reversal,
            tr("Interfacial tension"),
            c.input.tension
        ));
        ui.small(tr("Liquid can advance only strictly below its advancing threshold and recede only strictly above its receding threshold in this binary relay. At exact equality it retains the previous endpoint by convention; this does not determine a real meniscus position or physical saturation. Equal angles eliminate the open hysteresis interval. Marginal equality may still retain different endpoints, and is not evidence of hysteresis."));
        threshold_diagram(ui, c);
        for (((name, f), t), color) in [tr("Pore family A"), tr("Pore family B"), tr("Pore family C")]
            .into_iter()
            .zip(c.input.families)
            .zip(c.thresholds)
            .zip(COLORS)
        {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(17., 7.), Sense::hover());
                ui.painter().rect_filled(rect, 1., color);
                ui.strong(name);
            });
            ui.monospace(format!(
                "{} {}/1024 · {} {} · {} {} / {} (Q10)",
                tr("Radius"),
                f.radius,
                tr("Count"),
                f.count,
                tr("Advancing / receding cosines"),
                f.advancing_cos,
                f.receding_cos
            ));
            ui.monospace(format!(
                "{} {:.3}° / {:.3}°",
                tr("Admitted advancing / receding angle"),
                angle(f.advancing_cos),
                angle(f.receding_cos)
            ));
            ratio(ui, tr("Liquid advancing pressure"), t.advance);
            ratio(ui, tr("Liquid receding pressure"), t.recede);
            ui.monospace(format!("{} {}", tr("Cylinder volume weight"), t.volume));
            ui.label(format!("{}: {}", tr("At target"), position_name(t.target_position)));
            ui.label(format!("{}: {}", tr("At drainage turn"), position_name(t.reversal_position)));
        }
        ui.separator();
        ui.strong(tr("Displaced cylinder volume · prescribed histories"));
        ui.small(tr("All paths begin outside every threshold: wet at −8, dry at +8 normalized pressure. Compare monotonic wet-to-target drainage, monotonic dry-to-target refill, and wet drainage to the declared turn followed by return to target. Each bar is partitioned by actual equal-length tube count times radius squared, not by family count; the filled family colour is liquid and the uncoloured segment is the other phase. Curved menisci and microscopic wetting films are excluded."));
        for (name, s) in [
            tr("Wet start → target (drain)"),
            tr("Dry start → target (refill)"),
            tr("Wet start → drainage turn"),
            tr("Drainage turn → same target (refill)"),
        ]
        .into_iter()
        .zip(c.histories)
        {
            ui.strong(name);
            volume_diagram(ui, c, s);
            ratio(ui, tr("Liquid cylinder-volume fraction"), s.occupied_fraction);
            ui.monospace(format!(
                "{} {} · {} {} · {} {}",
                tr("Liquid volume weight"),
                s.liquid_volume,
                tr("Other-phase volume weight"),
                s.other_volume,
                tr("Total volume weight"),
                c.total_volume
            ));
            ui.horizontal_wrapped(|ui| {
                for (name, filled) in [tr("Family A"), tr("Family B"), tr("Family C")].into_iter().zip(s.filled) {
                    ui.label(format!(
                        "{name}: {}",
                        if filled { tr("Liquid endpoint") } else { tr("Other-phase endpoint") }
                    ));
                }
            });
        }
        ui.small(tr("A difference after the return is retained by the threshold history of these ideal independent pores; it is not disconnected trapped liquid or measured paper sorption. All occupied and other-phase weights partition a fixed declared cylinder volume. Exchanges occur with the separate ideal reservoirs, so the liquid amount inside the bundle need not be conserved across histories."));
        let copy = ui.button(tr("Copy evaluated pore histories (TSV)"));
        #[cfg(test)]
        {
            self.hits.copy = Some(copy.rect);
        }
        if copy.clicked()
            && let Some(receipt) = self.receipt()
        {
            ui.ctx().copy_text(receipt);
        }
        ui.small(tr("No contact angles are inferred from real paper or brush colours. Sizing, fibre absorption/swelling, irregular interconnected pores, capillary films, meniscus volume, hydraulic flow, pressure dynamics, evaporation, trapped fluid, concentration and pigment transport are outside this static ideal two-reservoir model. No recipe, actual absorption or painting operation is calculated."));
        ui.hyperlink_to(
            tr("Helland and Skjæveland · advancing and receding cylindrical contact angles"),
            "https://doi.org/10.1029/2006WR005698",
        );
        ui.hyperlink_to(
            tr("Sized paper · measured heterogeneous wetting and absorption"),
            "https://doi.org/10.1021/la0104931",
        );
    }
}
fn angle(c: i32) -> f64 {
    (f64::from(c) / f64::from(lab::Q)).acos().to_degrees()
}
fn ratio(ui: &mut Ui, label: &str, r: lab::Ratio) {
    ui.monospace(format!("{label} · {r} ≈ {:.6e}", r.value()));
}
fn threshold_diagram(ui: &mut Ui, c: &Comparison) {
    let target = f64::from(c.input.target) / f64::from(lab::Q);
    let reversal = f64::from(c.input.reversal) / f64::from(lab::Q);
    let (mut lo, mut hi) = (0_f64.min(target).min(reversal), 0_f64.max(target).max(reversal));
    for t in c.thresholds {
        lo = lo.min(t.advance.value());
        hi = hi.max(t.recede.value());
    }
    let pad = ((hi - lo) / 10.).max(0.0625);
    lo -= pad;
    hi += pad;
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(0., 600.), 100.), Sense::hover());
    let r = outer.shrink(10.);
    if !r.is_positive() {
        return;
    }
    let x = |v: f64| r.left() + ((v - lo) / (hi - lo)) as f32 * r.width();
    let painter = ui.painter().with_clip_rect(outer);
    let fg = ui.visuals().widgets.noninteractive.fg_stroke;
    for (j, (t, color)) in c.thresholds.iter().zip(COLORS).enumerate() {
        let y = r.top() + (j as f32 + 0.5) * r.height() / 3.;
        let a = x(t.advance.value());
        let b = x(t.recede.value());
        painter.line_segment([pos2(r.left(), y), pos2(r.right(), y)], fg);
        if t.advance != t.recede {
            painter.line_segment([pos2(a, y), pos2(b, y)], Stroke::new(4., color));
        }
        for e in [a, b] {
            painter.circle_stroke(pos2(e, y), 3., Stroke::new(1.5, color));
        }
    }
    let line = Stroke::new(1., ui.visuals().text_color());
    painter.line_segment([pos2(x(target), r.top()), pos2(x(target), r.bottom())], line);
    // Dashed reversal marker distinguishable from the full target marker.
    for j in 0..8 {
        let y = r.top() + j as f32 * r.height() / 8.;
        painter.line_segment([pos2(x(reversal), y), pos2(x(reversal), y + r.height() / 16.)], line);
    }
    ui.monospace(format!("{} {:.4} – {:.4}", tr("Shared pressure axis"), lo, hi));
    ui.small(tr("Rows A, B, C from top to bottom; interval endpoints are advancing (left) and receding (right). Solid vertical marker is target, dashed is drainage turn; they may coincide."));
}
fn volume_diagram(ui: &mut Ui, c: &Comparison, s: State) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(0., 600.), 18.), Sense::hover());
    if !r.is_positive() {
        return;
    }
    let p = ui.painter().with_clip_rect(r);
    let mut sum = 0_u64;
    for (j, ((t, filled), color)) in c.thresholds.iter().zip(s.filled).zip(COLORS).enumerate() {
        let left = r.left() + r.width() * (sum as f64 / c.total_volume as f64) as f32;
        sum += t.volume;
        let right = r.left() + r.width() * (sum as f64 / c.total_volume as f64) as f32;
        let field = Rect::from_x_y_ranges(left..=right, r.top()..=r.bottom());
        p.rect_filled(field, 0., if filled { color } else { ui.visuals().faint_bg_color });
        if j > 0 {
            p.line_segment([field.left_top(), field.left_bottom()], ui.visuals().widgets.noninteractive.fg_stroke);
        }
    }
    p.rect_stroke(r, 0., ui.visuals().widgets.noninteractive.fg_stroke, egui::StrokeKind::Inside);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_pore_history_volume_plot_exact_pressure_refusal_and_copy() {
        use egui::{
            Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, RawInput, Shape,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
        };
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 3000.));
        let mut p = CapillaryHysteresisPanel::default();
        let mut time = 0.;
        let mut frame = |p: &mut CapillaryHysteresisPanel, events| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let click =
            |p: &mut CapillaryHysteresisPanel,
             at: Pos2,
             frame: &mut dyn FnMut(&mut CapillaryHysteresisPanel, Vec<Event>) -> FullOutput| {
                assert!(screen.contains(at));
                let pointer = |pressed| {
                    vec![
                        Event::PointerMoved(at),
                        Event::PointerButton {
                            pos: at,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ]
                };
                let _ = frame(p, pointer(true));
                let out = frame(p, pointer(false));
                let _ = frame(p, vec![]);
                out
            };
        let set = |p: &mut CapillaryHysteresisPanel,
                   field: usize,
                   value: i32,
                   frame: &mut dyn FnMut(&mut CapillaryHysteresisPanel, Vec<Event>) -> FullOutput| {
            let id = p.hits.fields[field].unwrap();
            let _ = frame(
                p,
                vec![Event::AccessKitActionRequest(ActionRequest {
                    action: Action::SetValue,
                    target_tree: TreeId::ROOT,
                    target_node: id.accesskit_id(),
                    data: Some(ActionData::NumericValue(f64::from(value))),
                })],
            );
            let _ = frame(p, vec![]);
        };
        let evaluate =
            |p: &mut CapillaryHysteresisPanel,
             frame: &mut dyn FnMut(&mut CapillaryHysteresisPanel, Vec<Event>) -> FullOutput| {
                let at = p.hits.evaluate.unwrap().center();
                click(p, at, frame)
            };
        let copy = |p: &mut CapillaryHysteresisPanel,
                    frame: &mut dyn FnMut(&mut CapillaryHysteresisPanel, Vec<Event>) -> FullOutput| {
            let at = p.hits.copy.unwrap().center();
            click(p, at, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|cmd| match cmd {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .expect("actual pore displacement clipboard")
        };
        // Read actual painted liquid volume segments. Family B occupies twice
        // A's geometric volume despite half its number of tubes.
        let start = frame(&mut p, vec![]);
        let liquid: Vec<_> = start
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Rect(r) if r.rect.height() == 18. && COLORS.contains(&r.fill) => Some((r.fill, r.rect)),
                _ => None,
            })
            .collect();
        let a: Vec<_> = liquid.iter().filter(|(color, _)| *color == COLORS[0]).collect();
        let b: Vec<_> = liquid.iter().filter(|(color, _)| *color == COLORS[1]).collect();
        assert_eq!(a.len(), 3);
        assert_eq!(b.len(), 1);
        assert_eq!(a[0].1.top(), b[0].1.top());
        assert!((b[0].1.width() - 2. * a[0].1.width()).abs() < 0.01);
        let initial = p.evidence();
        let receipt = copy(&mut p, &mut frame);
        assert!(receipt.contains("A\t1024\t4\t128\t768\t1/8\t3/4\tbetween\tbetween\t4194304\n"));
        assert!(receipt.contains("C\t512\t4\t-512\t0\t-1/1\t0/1\tabove_recede\tabove_recede\t1048576\n"));
        assert!(receipt.contains("wet_to_target\t192\ttrue\ttrue\tfalse\t12582912\t1048576\t12/13\n"));
        assert!(receipt.contains("dry_to_target\t192\tfalse\tfalse\tfalse\t0\t13631488\t0/1\n"));
        assert!(receipt.contains("reversal_to_target\t192\ttrue\tfalse\tfalse\t4194304\t9437184\t4/13\n"));
        set(&mut p, 5, 769, &mut frame);
        assert_eq!(copy(&mut p, &mut frame), receipt);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.notice, Some(Error::Angles));
        assert_eq!(p.evidence(), initial);
        assert_eq!(copy(&mut p, &mut frame), receipt);
        set(&mut p, 5, 128, &mut frame);
        set(&mut p, 0, 256, &mut frame);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.evidence().thresholds[1].target_position, Position::AtRecede);
        assert!(copy(&mut p, &mut frame).contains("wet_to_target\t256\ttrue\ttrue\tfalse\t"));
        set(&mut p, 0, 257, &mut frame);
        evaluate(&mut p, &mut frame);
        let high = copy(&mut p, &mut frame);
        assert!(high.contains("wet_to_target\t257\ttrue\tfalse\tfalse\t"));
        set(&mut p, 1, 256, &mut frame);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.notice, Some(Error::Order));
        assert_eq!(copy(&mut p, &mut frame), high);
        set(&mut p, 1, 640, &mut frame);
        set(&mut p, 0, -1024, &mut frame);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.evidence().thresholds[2].target_position, Position::AtAdvance);
        assert!(copy(&mut p, &mut frame).contains("dry_to_target\t-1024\ttrue\ttrue\tfalse\t"));
        set(&mut p, 0, -1025, &mut frame);
        evaluate(&mut p, &mut frame);
        assert!(copy(&mut p, &mut frame).contains("dry_to_target\t-1025\ttrue\ttrue\ttrue\t13631488\t0\t1/1\n"));
    }
}
