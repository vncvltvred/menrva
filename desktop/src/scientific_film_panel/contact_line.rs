//! Geometry-only equal-volume contact-line comparison. No physical
//! clock, actual wetting, pigment, canvas or other study mutation.
use egui::{Color32, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::contact_line::{self as lab, Cap, Comparison, Error, Input, Phase},
    tr,
};

const CAP_FILL: Color32 = Color32::from_rgb(69, 139, 153);
const CAP_EDGE: Color32 = Color32::from_rgb(191, 218, 221);
#[cfg(test)]
#[derive(Default)]
struct Hits {
    fields: [Option<egui::Id>; 3],
    evaluate: Option<Rect>,
    copy: Option<Rect>,
    plots: [Option<Rect>; 3],
}
/// The built-in example is admitted by the same checked core constructor as user drafts.
pub(super) struct ContactLinePanel(Result<LoadedContactLinePanel, Error>);

impl Default for ContactLinePanel {
    fn default() -> Self {
        Self(LoadedContactLinePanel::try_new())
    }
}

impl ContactLinePanel {
    pub(super) fn show(&mut self, ui: &mut Ui) {
        match &mut self.0 {
            Ok(panel) => panel.show(ui),
            Err(error) => {
                ui.colored_label(ui.visuals().warn_fg_color, error.to_string());
            }
        }
    }

    #[cfg(test)]
    pub(super) fn evidence(&self) -> Comparison {
        self.0.as_ref().unwrap().evidence()
    }
}

struct LoadedContactLinePanel {
    draft: Input,
    evaluated: Comparison,
    notice: Option<Error>,
    #[cfg(test)]
    hits: Hits,
}
impl LoadedContactLinePanel {
    fn try_new() -> Result<Self, Error> {
        let draft = Input::default();
        Ok(Self {
            draft,
            evaluated: lab::compare(draft)?,
            notice: None,
            #[cfg(test)]
            hits: Hits::default(),
        })
    }
}
impl LoadedContactLinePanel {
    #[cfg(test)]
    fn evidence(&self) -> Comparison {
        self.evaluated
    }
    fn evaluate(&mut self) {
        match lab::compare(self.draft) {
            Ok(result) => {
                self.evaluated = result;
                self.notice = None;
            }
            Err(error) => self.notice = Some(error),
        }
    }
    fn receipt(&self) -> String {
        let c = self.evaluated;
        let i = c.input;
        let mut out = String::new();
        out.push_str("menrva_virtual_contact_line_geometry_v1\n");
        out.push_str("scope\tequal_prescribed_volume_not_elapsed_time\n");
        out.push_str(&format!("initial_angle_tenths_deg\t{}\n", i.initial_angle));
        out.push_str(&format!("receding_angle_tenths_deg\t{}\n", i.receding_angle));
        out.push_str(&format!("remaining_volume_per_million\t{}\n", i.remaining));
        out.push_str(&format!("transition_remaining_volume_fraction\t{}\n", c.transition_fraction));
        out.push_str("mode\tphase\tcontact_radius_over_initial\theight_over_initial_radius\tcontact_angle_deg\tcontact_area_fraction\tfree_surface_area_fraction\treconstructed_volume_fraction\n");
        for (mode, row) in ["pinned_radius", "constant_initial_angle", "prescribed_switch"].into_iter().zip(c.rows) {
            let phase = match row.phase {
                Phase::Pinned => "pinned",
                Phase::Sliding => "sliding",
                Phase::Threshold => "threshold",
                Phase::NoLiquid => "no_liquid",
            };
            if let Some(g) = row.cap {
                // Shortest round-trip dependent f64s, exact raw authored
                // controls above. No visually rounded zero or invented
                // dry-state angle in the copied receipt.
                out.push_str(&format!(
                    "{mode}\t{phase}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                    g.radius(),
                    g.height(),
                    g.angle_degrees(),
                    g.contact_area_fraction(),
                    g.free_surface_area_fraction(c.initial),
                    g.volume_fraction(c.initial)
                ));
            } else {
                out.push_str(&format!("{mode}\t{phase}\tnone\tnone\tnone\tnone\tnone\tnone\n"));
            }
        }
        out
    }
    fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Contact-line mobility · equal-volume cap geometry"));
        ui.small(tr("Compare three idealized spherical-cap paths at the exact same prescribed remaining volume. The initial contact radius is one arbitrary reference length. A cap is assumed small enough that gravity does not determine its shape; this assumption is declared, not assessed against an actual liquid."));
        ui.separator();
        ui.strong(tr("Declared virtual conditions (draft)"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Initial contact angle (tenths of a degree)"));
            let _initial = ui.add(egui::DragValue::new(&mut self.draft.initial_angle).range(0..=lab::MAX_ANGLE_TENTHS));
            ui.label(tr("Prescribed receding angle (tenths of a degree)"));
            let _receding =
                ui.add(egui::DragValue::new(&mut self.draft.receding_angle).range(0..=lab::MAX_ANGLE_TENTHS));
            #[cfg(test)]
            {
                self.hits.fields[0] = Some(_initial.id);
                self.hits.fields[1] = Some(_receding.id);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Remaining liquid volume (per million of original)"));
            let _v = ui.add(egui::DragValue::new(&mut self.draft.remaining).range(0..=lab::VOLUME_SCALE).speed(1000));
            #[cfg(test)]
            {
                self.hits.fields[2] = Some(_v.id);
            }
        });
        ui.small(tr("Angles are through the liquid and must be 1–150 degrees; the prescribed receding angle must not exceed the initial angle. The positive lower bound excludes a degenerate authored zero-angle cap. Remaining volume is a fraction, not a drying clock or a solvent-evaporation rate."));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Initial volume")).clicked() {
                self.draft.remaining = lab::VOLUME_SCALE;
            }
            if ui.button(tr("One eighth volume")).clicked() {
                self.draft.remaining = lab::VOLUME_SCALE / 8;
            }
            if ui.button(tr("No liquid remaining")).clicked() {
                self.draft.remaining = 0;
            }
            let run = ui.button(tr("Evaluate equal-volume paths"));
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
                Error::AngleRange => tr("Both authored contact angles must be within 1–150 degrees"),
                Error::RecedingOrder => tr("Receding contact angle must not exceed the initial angle"),
                Error::Volume => tr("Remaining volume fraction must be within zero and one"),
                Error::Numerical => tr("Normalized spherical-cap volume check failed"),
            };
            ui.colored_label(ui.visuals().warn_fg_color, format!("{}: {why}", tr("Evaluated cap geometry unchanged")));
        }
        if self.draft != self.evaluated.input {
            ui.small(tr("Draft changed; the diagrams and Copy retain the last admitted volume and angles until Evaluate succeeds."));
        }
        ui.separator();
        ui.strong(tr("Evaluated virtual conditions (frozen)"));
        let c = self.evaluated;
        let i = c.input;
        ui.monospace(format!(
            "{} {}/10° · {} {}/10° · {} {}/1000000",
            tr("Initial angle"),
            i.initial_angle,
            tr("Receding angle"),
            i.receding_angle,
            tr("Remaining volume"),
            i.remaining
        ));
        ui.monospace(format!("{} {:.9}", tr("Prescribed switch volume fraction"), c.transition_fraction));
        if i.initial_angle == i.receding_angle {
            ui.small(tr("Equal initial and receding angles remove the pinned interval from the switch path."));
        }
        ui.small(tr("Fixed-radius path: the contact angle decreases. Fixed-initial-angle path: the footprint radius decreases. Prescribed switch: initially fixed radius, then fixed receding angle after reaching the declared threshold."));
        ui.small(tr("All diagrams use one common equal horizontal and vertical length scale set by the initial cap. Dashes mark its original contact radius, not an actual stain. Above 90 degrees a cap can overhang beyond that radius. Very small wet caps are not artificially enlarged."));
        for ((_j, name), row) in [
            (0, tr("A · Constant contact radius")),
            (1, tr("B · Constant initial contact angle")),
            (2, tr("C · Prescribed pinned-to-receding path")),
        ]
        .into_iter()
        .zip(c.rows)
        {
            ui.separator();
            ui.strong(name);
            ui.label(match row.phase {
                Phase::Pinned => tr("Pinned radius"),
                Phase::Sliding => tr("Receding radius"),
                Phase::Threshold => tr("At the declared transition"),
                Phase::NoLiquid => tr("No liquid geometry"),
            });
            let _rect = diagram(ui, c.initial, row.cap);
            #[cfg(test)]
            {
                self.hits.plots[_j] = Some(_rect);
            }
            if let Some(g) = row.cap {
                ui.monospace(format!(
                    "{} {} · {} {}",
                    tr("Contact radius"),
                    num(g.radius()),
                    tr("Height"),
                    num(g.height())
                ));
                ui.monospace(format!(
                    "{} {}° · {} {}",
                    tr("Contact angle"),
                    num(g.angle_degrees()),
                    tr("Contact area fraction"),
                    num(g.contact_area_fraction())
                ));
                ui.monospace(format!(
                    "{} {} · {} {}",
                    tr("Free surface area fraction"),
                    num(g.free_surface_area_fraction(c.initial)),
                    tr("Reconstructed volume fraction"),
                    num(g.volume_fraction(c.initial))
                ));
            } else {
                ui.small(tr(
                    "No contact angle, occupied footprint or free surface is inferred at exactly zero liquid volume.",
                ));
            }
        }
        ui.small(tr("Both areas are geometric fractions of their respective initial areas, not a predicted evaporation rate or a pigment deposit. The volume equation has no time dependence in this worksheet."));
        let copy = ui.button(tr("Copy evaluated cap comparison (TSV)"));
        #[cfg(test)]
        {
            self.hits.copy = Some(copy.rect);
        }
        if copy.clicked() {
            ui.ctx().copy_text(self.receipt());
        }
        ui.small(tr("No surface-energy prediction, physical pinning force, hysteresis fit, evaporation law, flow, particles, final stain or actual wettability is calculated. Real droplets may have repeated pinning and receding or simultaneous radius/angle changes."));
        ui.hyperlink_to(
            tr("Stauber et al. · spherical-cap geometry and stick–slide paths"),
            "https://doi.org/10.1017/jfm.2014.94",
        );
    }
}
fn num(x: f64) -> String {
    if x != 0. && x.abs() < 0.0001 { format!("{x:.6e}") } else { format!("{x:.6}") }
}
fn chart_scale(rect: Rect, initial: Cap) -> f32 {
    // Common scale, based on the true horizontal overhang extent and
    // height of the initial cap. Both panel dimensions can constrain.
    let w = (rect.width() - 16.).max(0.) / 2.;
    let h = (rect.height() - 18.).max(0.);
    (f64::from(w) / initial.max_half_width()).min(f64::from(h) / initial.height()) as f32
}
fn diagram(ui: &mut Ui, initial: Cap, cap: Option<Cap>) -> Rect {
    let size = vec2(ui.available_width().clamp(0., 480.), 124.);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let scale = chart_scale(rect, initial);
    if scale <= 0. {
        return rect;
    }
    let origin = pos2(rect.center().x, rect.bottom() - 8.);
    let to_screen = |point: [f64; 2]| -> Pos2 { origin + vec2(point[0] as f32 * scale, -(point[1] as f32) * scale) };
    let painter = ui.painter().with_clip_rect(rect);
    let line = ui.visuals().widgets.noninteractive.fg_stroke;
    painter.line_segment([pos2(rect.left() + 3., origin.y), pos2(rect.right() - 3., origin.y)], line);
    for sign in [-1., 1.] {
        let at = to_screen([sign, 0.]);
        painter.line_segment([at - vec2(0., 4.), at + vec2(0., 4.)], line);
    }
    if let Some(g) = cap {
        let points: Vec<_> = (0..=64).filter_map(|i| g.section(f64::from(i) / 32. - 1.)).map(to_screen).collect();
        if points.len() >= 3 {
            // Arc plus footprint chord bounds the convex cross-section
            // even for overhanging caps; no y(x) flattening at 90°.
            painter.add(Shape::convex_polygon(points, CAP_FILL, Stroke::new(1., CAP_EDGE)));
        }
    }
    rect
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_contact_line_equal_volume_overhang_and_loaded_refusal_copy() {
        use egui::{
            Event, FullOutput, Modifiers, OutputCommand, PointerButton, RawInput,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
        };
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 1800.));
        let mut p = LoadedContactLinePanel::try_new().unwrap();
        let mut time = 0.;
        let mut frame = |p: &mut LoadedContactLinePanel, events| {
            time += 1. / 60.;
            let mut o = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            o.textures_delta.clear();
            o
        };
        let click = |p: &mut LoadedContactLinePanel,
                     at: Pos2,
                     frame: &mut dyn FnMut(&mut LoadedContactLinePanel, Vec<Event>) -> FullOutput| {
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
        let set = |p: &mut LoadedContactLinePanel,
                   field: usize,
                   value: u32,
                   frame: &mut dyn FnMut(&mut LoadedContactLinePanel, Vec<Event>) -> FullOutput| {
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
            |p: &mut LoadedContactLinePanel,
             frame: &mut dyn FnMut(&mut LoadedContactLinePanel, Vec<Event>) -> FullOutput| {
                let at = p.hits.evaluate.unwrap().center();
                click(p, at, frame)
            };
        let copy = |p: &mut LoadedContactLinePanel,
                    frame: &mut dyn FnMut(&mut LoadedContactLinePanel, Vec<Event>) -> FullOutput| {
            let at = p.hits.copy.unwrap().center();
            click(p, at, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|cmd| match cmd {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .expect("actual cap geometry clipboard")
        };
        fn cap_paths<'a>(s: &'a Shape, paths: &mut Vec<&'a egui::epaint::PathShape>) {
            match s {
                Shape::Path(p) if p.fill == CAP_FILL => paths.push(p),
                Shape::Vec(ss) => ss.iter().for_each(|s| cap_paths(s, paths)),
                _ => (),
            }
        }
        let _ = frame(&mut p, vec![]);
        set(&mut p, 2, lab::VOLUME_SCALE, &mut frame);
        evaluate(&mut p, &mut frame);
        let full = frame(&mut p, vec![]);
        let rect = p.hits.plots[0].unwrap();
        let scale = chart_scale(rect, p.evaluated.initial);
        let mut paths = Vec::new();
        for s in &full.shapes {
            cap_paths(&s.shape, &mut paths);
        }
        assert_eq!(paths.len(), 3);
        let bounds = Rect::from_points(&paths[0].points);
        assert!(rect.contains_rect(bounds));
        assert!(
            bounds.right() > rect.center().x + scale * 1.1,
            "actual painted overhang beyond original contact footprint"
        );
        let full_receipt = copy(&mut p, &mut frame);
        assert!(full_receipt.contains("remaining_volume_per_million\t1000000\n"));
        set(&mut p, 2, 125_000, &mut frame);
        assert_eq!(copy(&mut p, &mut frame), full_receipt);
        evaluate(&mut p, &mut frame);
        let old = p.evaluated;
        assert!((old.rows[1].cap.unwrap().radius() - 0.5).abs() < 2e-14);
        let receipt = copy(&mut p, &mut frame);
        assert!(receipt.contains("remaining_volume_per_million\t125000\n"));
        let b = receipt.lines().find(|line| line.starts_with("constant_initial_angle\t")).unwrap();
        let radius = b.split('\t').nth(2).unwrap().parse::<f64>().unwrap();
        assert!((radius - 0.5).abs() < 2e-14);
        set(&mut p, 1, 1300, &mut frame);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.notice, Some(Error::RecedingOrder));
        assert_eq!(p.evaluated, old);
        assert_eq!(copy(&mut p, &mut frame), receipt);
        set(&mut p, 1, 600, &mut frame);
        set(&mut p, 2, 185_186, &mut frame);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.evaluated.rows[2].phase, Phase::Pinned);
        set(&mut p, 2, 185_185, &mut frame);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.evaluated.rows[2].phase, Phase::Sliding);
        set(&mut p, 2, 0, &mut frame);
        evaluate(&mut p, &mut frame);
        let dry = frame(&mut p, vec![]);
        let mut paths = Vec::new();
        for s in &dry.shapes {
            cap_paths(&s.shape, &mut paths);
        }
        assert!(paths.is_empty(), "no cap is drawn at zero liquid volume");
        let copied = copy(&mut p, &mut frame);
        assert!(copied.contains("prescribed_switch\tno_liquid\tnone\tnone\tnone\tnone\tnone\tnone\n"));
        assert!(p.evaluated.rows.iter().all(|r| r.cap.is_none()));
    }
}
