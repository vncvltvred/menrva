//! Exactly one admitted finite-volume ledger comparison. Deliberately
//! separate from surface-tracer, evaporative-rim, paper and canvas solvers.
use egui::Ui;
use menrva_core::{
    paint_film_lab::counterflow::{self as lab, AREAS, Branch, Cell, Comparison, Error, Input},
    tr,
};
use std::fmt::Write;

#[cfg(test)]
#[derive(Default)]
struct Hits {
    fields: [Option<egui::Id>; 7],
    evaluate: Option<egui::Rect>,
    copy: Option<egui::Rect>,
}
pub(super) struct CounterflowPanel {
    draft: Input,
    evaluated: Option<Comparison>,
    notice: Option<Error>,
    #[cfg(test)]
    hits: Hits,
}
impl Default for CounterflowPanel {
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
impl CounterflowPanel {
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
        writeln!(&mut s, "menrva_virtual_evaporation_counterflow_v1").ok()?;
        writeln!(&mut s, "scope\tone_prescribed_closed_compartment_pulse_no_deposition").ok()?;
        writeln!(&mut s, "initial_height_per_compartment\t{}", i.height).ok()?;
        writeln!(&mut s, "upper_base_evap_per_area\t{}", i.evaporation_base).ok()?;
        writeln!(&mut s, "upper_rim_extra_evap_per_area\t{}", i.evaporation_rim_extra).ok()?;
        writeln!(&mut s, "replenishment_upper_share_q1024\t{}", i.upper_share).ok()?;
        writeln!(&mut s, "signed_closed_circulation\t{}", i.circulation).ok()?;
        writeln!(&mut s, "tracer_upper_lower_ratio_q1024\t{}\t{}", i.tracer_ratio[0], i.tracer_ratio[1]).ok()?;
        writeln!(&mut s, "reference_replenishment\t{}", c.replenishment).ok()?;
        writeln!(&mut s, "cell\tarea\tinitial_solvent\tinitial_tracer\tevaporation\treference_solvent\treference_tracer\tcirculation_solvent\tcirculation_tracer").ok()?;
        for (((((name, area), init), evaporation), a), b) in ["inner_upper", "rim_upper", "inner_lower", "rim_lower"]
            .into_iter()
            .zip(AREAS)
            .zip(c.initial)
            .zip(c.evaporation)
            .zip(c.reference.after)
            .zip(c.circulation.after)
        {
            writeln!(
                &mut s,
                "{name}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                area, init.solvent, init.tracer, evaporation, a.solvent, a.tracer, b.solvent, b.tracer
            )
            .ok()?;
        }
        writeln!(&mut s, "face\treference_solvent\treference_tracer\tcirculation_solvent\tcirculation_tracer").ok()?;
        for ((((name, rf), rt), cf), ct) in ["upper_radial", "lower_radial", "inner_downward", "rim_downward"]
            .into_iter()
            .zip(c.reference.faces)
            .zip(c.reference.tracer_faces)
            .zip(c.circulation.faces)
            .zip(c.circulation.tracer_faces)
        {
            writeln!(&mut s, "{name}\t{}\t{}\t{}\t{}", rf, rt, cf, ct).ok()?;
        }
        writeln!(
            &mut s,
            "net_radial_solvent\t{}\t{}",
            c.reference.net_radial_solvent(),
            c.circulation.net_radial_solvent()
        )
        .ok()?;
        writeln!(
            &mut s,
            "net_radial_tracer\t{}\t{}",
            c.reference.net_radial_tracer(),
            c.circulation.net_radial_tracer()
        )
        .ok()?;
        let seed = c.initial_inventory();
        let a = c.reference.inventory();
        let b = c.circulation.inventory();
        writeln!(
            &mut s,
            "inventory_initial_reference_circulation_solvent\t{}\t{}\t{}",
            seed.solvent, a.solvent, b.solvent
        )
        .ok()?;
        writeln!(&mut s, "inventory_initial_reference_circulation_tracer\t{}\t{}\t{}", seed.tracer, a.tracer, b.tracer)
            .ok()?;
        writeln!(&mut s, "evaporated_solvent\t{}", c.evaporation.into_iter().sum::<u32>()).ok()?;
        Some(s)
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Evaporation and counterflow · one-pulse ledger"));
        ui.small(tr("A fixed-footprint two-annulus, two-depth virtual reference separates net radial replenishment from a prescribed four-face circulation with zero net volume divergence. Identical final solvent stocks can conceal different tracer transport."));
        ui.small(tr("This is not a solved surface-tension gradient, Marangoni velocity field, droplet, final coffee-ring stain, or actual paint process."));
        ui.separator();
        ui.strong(tr("Virtual source and face offers (draft)"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Initial solvent height per depth compartment"));
            let _h = ui.add(egui::DragValue::new(&mut self.draft.height).range(0..=lab::ONE));
            ui.label(tr("Upper loss per area"));
            let _base = ui.add(egui::DragValue::new(&mut self.draft.evaporation_base).range(0..=lab::MAX_EVAP));
            ui.label(tr("Extra rim upper loss per area"));
            let _edge = ui.add(egui::DragValue::new(&mut self.draft.evaporation_rim_extra).range(0..=lab::MAX_EVAP));
            #[cfg(test)]
            {
                self.hits.fields[0] = Some(_h.id);
                self.hits.fields[1] = Some(_base.id);
                self.hits.fields[2] = Some(_edge.id);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Upper share of reference radial replenishment (per 1024)"));
            let _share = ui.add(egui::DragValue::new(&mut self.draft.upper_share).range(0..=lab::ONE));
            ui.label(tr("Signed prescribed closed-loop volume"));
            let _loop = ui.add(
                egui::DragValue::new(&mut self.draft.circulation).range(-lab::MAX_CIRCULATION..=lab::MAX_CIRCULATION),
            );
            #[cfg(test)]
            {
                self.hits.fields[3] = Some(_share.id);
                self.hits.fields[4] = Some(_loop.id);
            }
        });
        ui.small(tr("Positive loop circulation adds inward upper flow, outward lower flow, downward inner transfer and upward rim transfer. Negative reverses all four components. The actual signed flow of each face is the sum of its prescribed components."));
        ui.horizontal_wrapped(|ui| {
            for ((label, tracer), _hit) in
                [tr("Upper tracer ratio (per 1024 solvent)"), tr("Lower tracer ratio (per 1024 solvent)")]
                    .into_iter()
                    .zip(&mut self.draft.tracer_ratio)
                    .zip([5, 6])
            {
                ui.label(label);
                let _c = ui.add(egui::DragValue::new(tracer).range(0..=lab::ONE));
                #[cfg(test)]
                {
                    if let Some(hit) = self.hits.fields.get_mut(_hit) {
                        *hit = Some(_c.id);
                    }
                }
            }
        });
        ui.small(tr("Initial virtual solvent height must be positive, at most 1024 in each depth per projected area. The inner disk area is 1, rim area 3; upper evaporation removes solvent alone. Tracer is separate nonvolatile stock, not physical concentration or pigment color."));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Illustrative counterflow example")).clicked() {
                self.draft = Input::default();
            }
            if ui.button(tr("Exchange upper and lower tracer ratios")).clicked() {
                self.draft.tracer_ratio.swap(0, 1);
            }
            let evaluate = ui.button(tr("Evaluate one pulse in both branches"));
            #[cfg(test)]
            {
                self.hits.evaluate = Some(evaluate.rect);
            }
            if evaluate.clicked() {
                self.evaluate();
            }
        });
        if let Some(e) = self.notice {
            let branch = |b| match b {
                Branch::Reference => tr("Reference-only"),
                Branch::Circulation => tr("With circulation"),
            };
            let why = match e {
                Error::Input => tr("Virtual flow ledger input outside bounded range").to_owned(),
                Error::Custody => tr("Virtual flow ledger custody mismatch").to_owned(),
                Error::Donor { branch: b, cell } => format!(
                    "{} · {}: {}",
                    branch(b),
                    cell_name(cell),
                    tr("Original donor solvent cannot cover evaporation and all outgoing faces")
                ),
                Error::Receiver { branch: b, cell } => format!(
                    "{} · {}: {}",
                    branch(b),
                    cell_name(cell),
                    tr("Original recipient capacity cannot cover all incoming faces")
                ),
                Error::Dry { branch: b, cell } => format!(
                    "{} · {}: {}",
                    branch(b),
                    cell_name(cell),
                    tr("Compartment would exhaust its wet solvent stock")
                ),
            };
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{}: {why}", tr("Evaluated reference and circulation ledgers unchanged")),
            );
        }
        let Some(c) = self.evaluated else {
            return;
        };
        if self.draft != c.input {
            ui.small(tr("Draft changed; the loaded source, ledgers and Copy retain the last admitted comparison until Evaluate succeeds."));
        }
        ui.small(tr("Both branches must fit original donor stock after reserving evaporation and original recipient capacity. No incoming stock is re-donated, no outgoing space is borrowed, no face is separately clipped. Every compartment remains wet."));
        ui.separator();
        ui.strong(tr("Evaluated source conditions (frozen)"));
        let i = c.input;
        ui.monospace(format!(
            "{} {} · {} {} · {} {}",
            tr("Initial height"),
            i.height,
            tr("Upper base loss"),
            i.evaporation_base,
            tr("Rim extra loss"),
            i.evaporation_rim_extra
        ));
        ui.monospace(format!(
            "{} {}/1024 · {} {}",
            tr("Upper reference share"),
            i.upper_share,
            tr("Closed-loop prescribed volume"),
            i.circulation
        ));
        ui.monospace(format!(
            "{} {}/1024 · {} {}/1024",
            tr("Upper tracer ratio"),
            i.tracer_ratio[0],
            tr("Lower tracer ratio"),
            i.tracer_ratio[1]
        ));
        ui.separator();
        ui.strong(tr("Same net liquid, potentially different tracer transport"));
        ui.small(tr("Reference-only / With circulation. Positive radial amounts are outward, negative inward; positive vertical amounts downward, negative upward. Face values use one signed net accepted transfer and the original donor tracer ratio."));
        ui.monospace(format!(
            "{} {} / {}",
            tr("Net radial solvent"),
            c.reference.net_radial_solvent(),
            c.circulation.net_radial_solvent()
        ));
        ui.monospace(format!(
            "{} {} / {}",
            tr("Net radial tracer"),
            c.reference.net_radial_tracer(),
            c.circulation.net_radial_tracer()
        ));
        for ((((label, rf), cf), rt), ct) in
            [tr("Upper radial"), tr("Lower radial"), tr("Inner downward"), tr("Rim downward")]
                .into_iter()
                .zip(c.reference.faces)
                .zip(c.circulation.faces)
                .zip(c.reference.tracer_faces)
                .zip(c.circulation.tracer_faces)
        {
            ui.label(label);
            ui.monospace(format!("{} {} / {} · {} {} / {}", tr("Solvent"), rf, cf, tr("Tracer"), rt, ct));
        }
        ui.separator();
        ui.small(tr("Initial → Reference-only / With circulation. Tracer values are exact stock per enclosed compartment; all four final solvent stocks agree by construction. Bars of tracer use the same total initial tracer stock as denominator."));
        let tracer_total = c.initial_inventory().tracer;
        for (j, ((((area, evaporation), initial), reference), circulation)) in AREAS
            .into_iter()
            .zip(c.evaporation)
            .zip(c.initial)
            .zip(c.reference.after)
            .zip(c.circulation.after)
            .enumerate()
        {
            ui.strong(cell_name(j));
            ui.monospace(format!("{} {area} · {} {}", tr("Projected area"), tr("Emitted solvent"), evaporation));
            cell(ui, tr("Initial"), initial, tracer_total);
            cell(ui, tr("Reference-only"), reference, tracer_total);
            cell(ui, tr("With circulation"), circulation, tracer_total);
        }
        let seed = c.initial_inventory();
        let a = c.reference.inventory();
        let b = c.circulation.inventory();
        ui.separator();
        ui.monospace(format!("{} {} → {} / {}", tr("Total solvent stock"), seed.solvent, a.solvent, b.solvent));
        ui.monospace(format!("{} {}", tr("Total emitted solvent"), c.evaporation.into_iter().sum::<u32>()));
        ui.monospace(format!("{} {} → {} / {}", tr("Total nonvolatile tracer stock"), seed.tracer, a.tracer, b.tracer));
        let copy = ui.button(tr("Copy evaluated counterflow ledger (TSV)"));
        #[cfg(test)]
        {
            self.hits.copy = Some(copy.rect);
        }
        if copy.clicked()
            && let Some(receipt) = self.receipt()
        {
            ui.ctx().copy_text(receipt);
        }
        ui.small(tr("Net transport within this one wet snapshot is not a prediction of the final deposit. Real contact-line motion, thermal and solutal gradients, three-dimensional flow, particles, diffusion, adsorption, sedimentation, drying and physical paint properties are not inferred. No canvas or other science study changes."));
        ui.hyperlink_to(
            tr("Ristenpart et al. · measured circulation reversal"),
            "https://doi.org/10.1103/PhysRevLett.99.234502",
        );
    }
}
fn cell_name(n: usize) -> &'static str {
    [tr("Inner upper"), tr("Rim upper"), tr("Inner lower"), tr("Rim lower")]
        .get(n)
        .copied()
        .unwrap_or_else(|| tr("Virtual flow ledger custody mismatch"))
}
fn cell(ui: &mut Ui, label: &str, c: Cell, total: u32) {
    ui.horizontal_wrapped(|ui| {
        ui.monospace(format!("{label} · {} {} · {} {}", tr("Solvent"), c.solvent, tr("Tracer"), c.tracer));
        if total > 0 {
            ui.add(egui::ProgressBar::new(c.tracer as f32 / total as f32).desired_width(120.));
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_counterflow_equal_solvent_vary_depth_tracer_and_refusal_copy() {
        use egui::{
            Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, RawInput, Rect,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
            vec2,
        };
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 2000.));
        let mut p = CounterflowPanel::default();
        let mut time = 0.;
        let mut frame = |p: &mut CounterflowPanel, events| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let click = |p: &mut CounterflowPanel,
                     at: Pos2,
                     frame: &mut dyn FnMut(&mut CounterflowPanel, Vec<Event>) -> FullOutput| {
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
        let set = |p: &mut CounterflowPanel,
                   field: usize,
                   value: i32,
                   frame: &mut dyn FnMut(&mut CounterflowPanel, Vec<Event>) -> FullOutput| {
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
        let evaluate = |p: &mut CounterflowPanel,
                        frame: &mut dyn FnMut(&mut CounterflowPanel, Vec<Event>) -> FullOutput| {
            let at = p.hits.evaluate.unwrap().center();
            click(p, at, frame)
        };
        let copy = |p: &mut CounterflowPanel,
                    frame: &mut dyn FnMut(&mut CounterflowPanel, Vec<Event>) -> FullOutput| {
            let at = p.hits.copy.unwrap().center();
            click(p, at, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|cmd| match cmd {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .expect("actual evaluated counterflow clipboard")
        };
        let _ = frame(&mut p, vec![]);
        let original = p.evidence();
        let exact = copy(&mut p, &mut frame);
        assert!(exact.contains("net_radial_solvent\t96\t96\nnet_radial_tracer\t30\t-6\n"));
        assert!(exact.contains("inner_upper\t1\t512\t256\t0\t464\t232\t464\t232\n"));
        assert!(exact.contains("rim_upper\t3\t1536\t768\t384\t1200\t792\t1200\t756\n"));
        assert!(exact.contains("inner_lower\t1\t512\t64\t0\t464\t58\t464\t94\n"));
        assert!(exact.contains("rim_lower\t3\t1536\t192\t0\t1584\t198\t1584\t198\n"));
        set(&mut p, 4, 512, &mut frame);
        assert_eq!(copy(&mut p, &mut frame), exact);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.notice, Some(Error::Donor { branch: Branch::Circulation, cell: 2 }));
        assert_eq!(p.evidence(), original);
        assert_eq!(copy(&mut p, &mut frame), exact);
        set(&mut p, 4, 96, &mut frame);
        set(&mut p, 5, 128, &mut frame);
        set(&mut p, 6, 512, &mut frame);
        evaluate(&mut p, &mut frame);
        assert!(p.notice.is_none());
        assert_eq!(p.evidence().circulation.after.map(|c| c.solvent), original.circulation.after.map(|c| c.solvent));
        assert!(copy(&mut p, &mut frame).contains("net_radial_tracer\t30\t66\n"));
        set(&mut p, 5, 512, &mut frame);
        set(&mut p, 6, 128, &mut frame);
        set(&mut p, 4, 0, &mut frame);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.evidence().reference, p.evidence().circulation);
        assert!(copy(&mut p, &mut frame).contains("net_radial_tracer\t30\t30\n"));
        set(&mut p, 4, -96, &mut frame);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.evidence().circulation.faces, [144, -48, -96, 96]);
        assert!(copy(&mut p, &mut frame).contains("net_radial_tracer\t30\t66\n"));
    }
}
