//! Exact virtual pigment population ledger. No color inference, physical
//! rate, painting clock, brush or document access.
use egui::Ui;
use menrva_core::{
    paint_film_lab::flocculation::{self as lab, CLASSES, Error, Population, Quotas, Study},
    tr,
};
use std::fmt::Write;

const EXAMPLE: [u32; 5] = [16, 8, 4, 2, 1];

#[cfg(test)]
#[derive(Default)]
struct Hits {
    counts: [Option<egui::Id>; 5],
    quotas: [Option<egui::Id>; 2],
    buttons: [Option<egui::Rect>; 5],
}
pub(super) struct FlocculationPanel {
    draft: [u32; 5],
    quotas: Quotas,
    study: Option<Study>,
    notice: Option<Error>,
    #[cfg(test)]
    hits: Hits,
}
impl Default for FlocculationPanel {
    fn default() -> Self {
        let study = Study::new(EXAMPLE);
        Self {
            draft: EXAMPLE,
            quotas: Quotas { merge: lab::ONE, split: 0 },
            notice: study.as_ref().err().copied(),
            study: study.ok(),
            #[cfg(test)]
            hits: Hits::default(),
        }
    }
}
impl FlocculationPanel {
    #[cfg(test)]
    pub(super) fn evidence(&self) -> &Study {
        self.study.as_ref().expect("admitted test population") // i18n: literal — test diagnostic.
    }
    fn load(&mut self) {
        match Study::new(self.draft) {
            Ok(study) => {
                self.study = Some(study);
                self.notice = None;
            }
            Err(error) => self.notice = Some(error),
        }
    }
    fn pulse(&mut self) {
        if let Some(study) = self.study.as_mut() {
            self.notice = study.advance(self.quotas).err();
        }
    }
    fn receipt(&self) -> Option<String> {
        let study = self.study.as_ref()?;
        // Stable, exact ASCII schema, deliberately independent of localized
        // UI labels and the unadmitted draft or next pulse request.
        let mut out = String::new();
        writeln!(&mut out, "menrva_virtual_pigment_population_v1").ok()?;
        writeln!(&mut out, "class_primary_particles\tinitial_objects\tcurrent_objects\tinitial_stock\tcurrent_stock")
            .ok()?;
        let seed = study.initial();
        let current = study.current();
        for ((((size, initial_count), count), initial_stock), stock) in CLASSES
            .into_iter()
            .zip(seed.counts())
            .zip(current.counts())
            .zip(seed.stock_by_class())
            .zip(current.stock_by_class())
        {
            writeln!(&mut out, "{size}\t{}\t{}\t{}\t{}", initial_count, count, initial_stock, stock).ok()?;
        }
        writeln!(&mut out, "primary_stock\t{}\t{}", seed.stock(), current.stock()).ok()?;
        writeln!(&mut out, "object_count\t{}\t{}", seed.objects(), current.objects()).ok()?;
        writeln!(&mut out, "pulse_count\t{}", study.receipts().len()).ok()?;
        writeln!(
            &mut out,
            "pulse\tmerge_q1024\tsplit_q1024\tdonor_class\tbefore_count\tmerged_pairs\tsplit_objects\tafter_count"
        )
        .ok()?;
        for (step, receipt) in study.receipts().iter().enumerate() {
            for ((((size, before), merged), split), after) in CLASSES
                .into_iter()
                .zip(receipt.before.counts())
                .zip(receipt.merged_pairs)
                .zip(receipt.split_objects)
                .zip(receipt.after.counts())
            {
                writeln!(
                    &mut out,
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    step + 1,
                    receipt.quotas.merge,
                    receipt.quotas.split,
                    size,
                    before,
                    merged,
                    split,
                    after
                )
                .ok()?;
            }
        }
        Some(out)
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Pigment clusters · reversible population"));
        ui.small(tr("Compare equal-size mergers and equal binary splits at unchanged total pigment stock. These explicitly prescribed pulses are a virtual population ledger, not a measured or fitted pigment dispersion process."));
        ui.separator();
        ui.strong(tr("Virtual initial cluster counts (draft)"));
        ui.small(tr("Each class contains the indicated number of equal primary-particle units per object. Enter object counts, not a particle diameter or volume concentration. Total admitted stock: 1–4096 units."));
        ui.horizontal_wrapped(|ui| {
            for ((size, count), _i) in CLASSES.into_iter().zip(&mut self.draft).zip([0, 1, 2, 3, 4]) {
                ui.label(format!("{} {size}", tr("Class")));
                let _count = ui.add(egui::DragValue::new(count).range(0..=lab::STOCK_LIMIT));
                #[cfg(test)]
                {
                    self.hits.counts[_i] = Some(_count.id);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Dispersed example")).clicked() {
                self.draft = [80, 0, 0, 0, 0];
            }
            if ui.button(tr("Mixed population example")).clicked() {
                self.draft = EXAMPLE;
            }
            if ui.button(tr("Clustered example")).clicked() {
                self.draft = [0, 0, 0, 0, 5];
            }
            let load = ui.button(tr("Load virtual population"));
            #[cfg(test)]
            {
                self.hits.buttons[0] = Some(load.rect);
            }
            if load.clicked() {
                self.load();
            }
        });
        if self.study.as_ref().is_some_and(|study| self.draft != study.initial().counts()) {
            ui.small(tr(
                "Initial draft changed; the loaded population and pulse history remain unchanged until Load succeeds.",
            ));
        }
        ui.separator();
        ui.strong(tr("Next prescribed pulse (draft)"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Objects offered to pair merger (per 1024)"));
            let _merge = ui.add(egui::DragValue::new(&mut self.quotas.merge).range(0..=lab::ONE));
            ui.label(tr("Objects offered to equal split (per 1024)"));
            let _split = ui.add(egui::DragValue::new(&mut self.quotas.split).range(0..=lab::ONE));
            #[cfg(test)]
            {
                self.hits.quotas = [Some(_merge.id), Some(_split.id)];
            }
        });
        ui.small(tr("The two quotas must total at most 1024. Each event takes whole original objects; too-small offers round down. Largest class cannot merge, and singles cannot split. Newly formed objects may participate only from the next pulse."));
        ui.horizontal_wrapped(|ui| {
            let pulse = ui.add_enabled(
                self.study.as_ref().is_some_and(|study| study.receipts().len() < lab::PULSE_LIMIT),
                egui::Button::new(tr("Apply one prescribed pulse")),
            );
            #[cfg(test)]
            {
                self.hits.buttons[1] = Some(pulse.rect);
            }
            if pulse.clicked() {
                self.pulse();
            }
            let undo = ui.add_enabled(
                self.study.as_ref().is_some_and(|study| !study.receipts().is_empty()),
                egui::Button::new(tr("Return one ledger pulse")),
            );
            #[cfg(test)]
            {
                self.hits.buttons[2] = Some(undo.rect);
            }
            if undo.clicked()
                && let Some(study) = self.study.as_mut()
            {
                study.undo();
                self.notice = None;
            }
            let reset = ui.button(tr("Reset loaded population"));
            #[cfg(test)]
            {
                self.hits.buttons[3] = Some(reset.rect);
            }
            if reset.clicked()
                && let Some(study) = self.study.as_mut()
            {
                study.reset();
                self.notice = None;
            }
        });
        if let Some(error) = self.notice {
            let reason = match error {
                Error::Stock => tr("Virtual primary-particle stock must be between 1 and 4096"),
                Error::Quotas => tr("Each quota must be in 0..1024 and their sum must not exceed 1024"),
                Error::PulseLimit => tr("Virtual pulse limit reached"),
            };
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{}: {reason}", tr("Loaded population and history unchanged")),
            );
        }
        let Some(study) = self.study.as_ref() else { return };
        ui.separator();
        ui.strong(tr("Loaded population · admitted ledger"));
        ui.monospace(format!("{} {}/{}", tr("Applied pulses"), study.receipts().len(), lab::PULSE_LIMIT));
        let seed = study.initial();
        let current = study.current();
        totals(ui, tr("Loaded initial"), seed);
        totals(ui, tr("Current"), current);
        ui.small(tr("Object count changes; primary-particle stock does not. The exact stock/object ratio is the mean primary-particle count per object, not a diameter."));
        // The charts have a fixed common denominator, not separately
        // normalized amplitudes. Display exact counts beside every bar.
        ui.strong(tr("Primary-particle stock by class"));
        ui.small(tr(
            "Loaded initial above current. Each bar uses the same total primary-particle stock as its denominator.",
        ));
        for (i, size) in CLASSES.into_iter().enumerate() {
            ui.label(format!("{} {size}", tr("Class")));
            for (label, population) in [(tr("Initial"), seed), (tr("Current"), current)] {
                let (Some(stock), Some(count)) =
                    (population.stock_by_class().get(i).copied(), population.counts().get(i).copied())
                else {
                    continue;
                };
                ui.horizontal_wrapped(|ui| {
                    ui.monospace(format!("{label} · {} {} · {stock}/{}", tr("Objects"), count, seed.stock()));
                    ui.add(egui::ProgressBar::new(stock as f32 / seed.stock() as f32).desired_width(120.));
                });
            }
        }
        if let Some(last) = study.receipts().last() {
            ui.strong(tr("Last admitted pulse"));
            ui.monospace(format!(
                "{} {}/1024 · {} {}/1024",
                tr("Merger quota"),
                last.quotas.merge,
                tr("Split quota"),
                last.quotas.split
            ));
            for ((size, merged), split) in CLASSES.into_iter().zip(last.merged_pairs).zip(last.split_objects) {
                ui.horizontal_wrapped(|ui| {
                    ui.monospace(format!(
                        "{} {size} · {} {} · {} {}",
                        tr("Donor class"),
                        tr("Merged pairs"),
                        merged,
                        tr("Split objects"),
                        split
                    ));
                });
            }
        }
        let copy = ui.button(tr("Copy loaded pigment population ledger (TSV)"));
        #[cfg(test)]
        {
            self.hits.buttons[4] = Some(copy.rect);
        }
        if copy.clicked()
            && let Some(receipt) = self.receipt()
        {
            ui.ctx().copy_text(receipt);
        }
        ui.small(tr("No real seconds, shear stress, collision efficiency, particle diameters, optical properties, sedimentation, viscosity or drying are inferred. Some real pigment flocs do not recover completely. The class cap and integer event quantization are deliberate study limits, not physical equilibrium."));
    }
}
fn totals(ui: &mut Ui, label: &str, p: Population) {
    let (stock, objects) = p.mean_ratio();
    ui.monospace(format!(
        "{label} · {} {stock} · {} {objects} · {} {stock}/{objects}",
        tr("Primary-particle stock"),
        tr("Objects"),
        tr("Mean stock/object")
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_flocculation_population_load_pulses_copy_refusal_and_reset() {
        use egui::{
            Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, RawInput, Rect,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
            vec2,
        };
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 1600.));
        let mut p = FlocculationPanel::default();
        let mut time = 0.;
        let mut frame = |p: &mut FlocculationPanel, events| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let click = |p: &mut FlocculationPanel,
                     number: usize,
                     frame: &mut dyn FnMut(&mut FlocculationPanel, Vec<Event>) -> FullOutput| {
            let at = p.hits.buttons[number].unwrap().center();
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
        let set = |p: &mut FlocculationPanel,
                   id: egui::Id,
                   value: u32,
                   frame: &mut dyn FnMut(&mut FlocculationPanel, Vec<Event>) -> FullOutput| {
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
        let copy = |p: &mut FlocculationPanel,
                    frame: &mut dyn FnMut(&mut FlocculationPanel, Vec<Event>) -> FullOutput| {
            click(p, 4, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|c| match c {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .expect("actual population ledger clipboard")
        };
        let _ = frame(&mut p, vec![]);
        for (i, n) in [9, 5, 3, 2, 1].into_iter().enumerate() {
            let id = p.hits.counts[i].unwrap();
            set(&mut p, id, n, &mut frame);
        }
        assert_eq!(p.draft, [9, 5, 3, 2, 1]);
        assert_eq!(p.evidence().initial().counts(), EXAMPLE);
        click(&mut p, 0, &mut frame);
        assert_eq!(p.evidence().initial().counts(), [9, 5, 3, 2, 1]);
        for i in 0..2 {
            let id = p.hits.quotas[i].unwrap();
            set(&mut p, id, 512, &mut frame);
        }
        click(&mut p, 1, &mut frame);
        assert_eq!(p.evidence().current().counts(), [9, 5, 5, 1, 1]);
        assert_eq!(p.evidence().current().mean_ratio(), (63, 21));
        let old = p.evidence().clone();
        let exact = copy(&mut p, &mut frame);
        assert!(exact.contains("primary_stock\t63\t63\nobject_count\t20\t21\npulse_count\t1\n"));
        // Original donors, exact independent event ledger, current count.
        for row in [
            "1\t512\t512\t1\t9\t2\t0\t9",
            "1\t512\t512\t2\t5\t1\t2\t5",
            "1\t512\t512\t4\t3\t0\t1\t5",
            "1\t512\t512\t8\t2\t0\t1\t1",
            "1\t512\t512\t16\t1\t0\t0\t1",
        ] {
            assert!(exact.lines().any(|line| line == row), "{row}");
        }
        let id = p.hits.quotas[0].unwrap();
        set(&mut p, id, 513, &mut frame);
        click(&mut p, 1, &mut frame);
        assert_eq!(p.notice, Some(Error::Quotas));
        assert_eq!(p.evidence(), &old);
        assert_eq!(copy(&mut p, &mut frame), exact);
        let id = p.hits.counts[4].unwrap();
        set(&mut p, id, 257, &mut frame);
        click(&mut p, 0, &mut frame);
        assert_eq!(p.notice, Some(Error::Stock));
        assert_eq!(p.evidence(), &old);
        assert_eq!(copy(&mut p, &mut frame), exact);
        click(&mut p, 2, &mut frame);
        assert_eq!(p.evidence().current(), old.initial());
        assert!(p.evidence().receipts().is_empty());
        assert!(copy(&mut p, &mut frame).contains("object_count\t20\t20\npulse_count\t0\n"));
        let id = p.hits.quotas[0].unwrap();
        set(&mut p, id, 512, &mut frame);
        click(&mut p, 1, &mut frame);
        assert_eq!(p.evidence(), &old, "replaying admitted requests reproduces the exact previous ledger");
        click(&mut p, 3, &mut frame);
        assert_eq!(p.evidence().current(), old.initial());
        assert!(p.evidence().receipts().is_empty());
        assert_eq!(p.draft[4], 257, "reset does not admit the changed initial draft");
    }
}
