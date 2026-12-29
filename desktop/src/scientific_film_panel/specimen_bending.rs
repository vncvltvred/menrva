//! Specimen-input calculation, separate from every virtual film sample.
//! Only typed local data enters it; no CanvasSession, files, pigment,
//! paint layer, time, chemistry, or measurement instrument is reachable.
#[cfg(test)]
use egui::Rect;
use egui::{ComboBox, TextEdit, Ui};
use menrva_core::{
    paint_film_lab::specimen_bending::{self as lab, Field, Input, Length, LengthUnit, Modulus, ModulusUnit, Receipt},
    tr,
};
const MAX_NUMBER_CHARS: usize = 64;
const MAX_PROVENANCE_CHARS: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Origin {
    #[default]
    Entered,
    /// Editing the example never silently reclassifies it as measurements.
    SyntheticDerived,
}
impl Origin {
    fn label(self) -> &'static str {
        match self {
            Self::Entered => tr("User-entered specimen data · not independently verified"),
            Self::SyntheticDerived => tr("Synthetic example or edited synthetic derivative · NOT measured"),
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Draft {
    values: [String; 8],
    length_units: [LengthUnit; 4],
    modulus_units: [ModulusUnit; 2],
    origin: Origin,
    provenance: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Problem {
    Missing(Field),
    Number(Field),
    Provenance,
    Calculation(lab::Error),
}
fn field_label(field: Field) -> &'static str {
    match field {
        Field::Deflection => tr("Deflection magnitude h"),
        Field::Span => tr("Contact span L"),
        Field::SubstrateThickness => tr("Substrate thickness t"),
        Field::CoatingThickness => tr("Coating thickness c"),
        Field::SubstrateModulus => tr("Substrate modulus E_s"),
        Field::CoatingModulus => tr("Coating modulus E_c"),
        Field::SubstratePoisson => tr("Substrate apparent Poisson ratio ν_s"),
        Field::CoatingPoisson => tr("Coating apparent Poisson ratio ν_c"),
    }
}
impl Problem {
    fn text(self) -> String {
        match self {
            Self::Missing(f) => format!("{}: {}", tr("Required specimen input missing"), field_label(f)),
            Self::Number(f) => format!(
                "{}: {}",
                tr("Enter a finite decimal number, with an explicit unit where applicable"),
                field_label(f)
            ),
            Self::Provenance => tr("Provenance must be a bounded single line without control characters").to_owned(),
            Self::Calculation(lab::Error::Invalid(f)) => {
                format!("{}: {}", tr("Specimen input outside the stated admission range"), field_label(f))
            }
            Self::Calculation(lab::Error::DeflectionNotBelowSpan) => {
                tr("Deflection magnitude must be smaller than contact span").to_owned()
            }
            Self::Calculation(lab::Error::ThicknessNotBelowSpan) => {
                tr("Combined thickness must be smaller than contact span").to_owned()
            }
            Self::Calculation(lab::Error::Numerical) => {
                tr("Specimen calculation produced a nonfinite or inadmissible result").to_owned()
            }
        }
    }
}
impl Draft {
    /// Only reached from a clearly labelled actual Load button: these are
    /// invented arithmetic examples, not any paint in the source study.
    fn synthetic() -> Self {
        Self {
            values: ["200", "20", "400", "100", "2.5", "1", "0.30", "0.25"].map(String::from),
            length_units: [
                LengthUnit::Micrometre,
                LengthUnit::Millimetre,
                LengthUnit::Micrometre,
                LengthUnit::Micrometre,
            ],
            modulus_units: [ModulusUnit::Gigapascal, ModulusUnit::Gigapascal],
            origin: Origin::SyntheticDerived,
            provenance: String::new(),
        }
    }
    fn input(&self) -> Result<Input, Problem> {
        if self.provenance.chars().count() > MAX_PROVENANCE_CHARS || self.provenance.chars().any(char::is_control) {
            return Err(Problem::Provenance);
        }
        let mut values = [0.; 8];
        for ((field, raw), value) in Field::ALL.into_iter().zip(&self.values).zip(&mut values) {
            let raw = raw.trim();
            if raw.is_empty() {
                return Err(Problem::Missing(field));
            }
            if raw.len() > MAX_NUMBER_CHARS {
                return Err(Problem::Number(field));
            }
            *value = raw.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or(Problem::Number(field))?;
        }
        let [h, l, t, c, es, ec, ns, nc] = values;
        let [hu, lu, tu, cu] = self.length_units;
        let [esu, ecu] = self.modulus_units;
        Ok(Input {
            deflection: Length { value: h, unit: hu },
            span: Length { value: l, unit: lu },
            substrate_thickness: Length { value: t, unit: tu },
            coating_thickness: Length { value: c, unit: cu },
            substrate_modulus: Modulus { value: es, unit: esu },
            coating_modulus: Modulus { value: ec, unit: ecu },
            substrate_poisson: ns,
            coating_poisson: nc,
        })
    }
    fn unit(&self, i: usize) -> &'static str {
        if let Some(unit) = self.length_units.get(i) {
            unit.label()
        } else if let Some(unit) = i.checked_sub(4).and_then(|j| self.modulus_units.get(j)) {
            unit.label()
        } else {
            tr("dimensionless")
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Report {
    draft: Draft,
    result: Receipt,
}
const PAPER_DOI: &str = "https://doi.org/10.1186/s40494-022-00814-2";
fn apparent_notice() -> &'static str {
    tr(
        "A supplied apparent Poisson ratio is at or above 0.5. The arithmetic is shown, but isotropic linear-elastic properties are not established. Verify the measured ratio and its interpretation.",
    )
}
fn geometry_notice() -> &'static str {
    tr(
        "At least one deflection/span or thickness/span ratio is ≥0.1. This is an application diagnostic, not a validity limit established in the paper. Check the measurement configuration.",
    )
}
impl Report {
    fn text(&self) -> String {
        let r = self.result;
        let n = r.normalized;
        let mut out = format!(
            "{}\n{}\n{}\n{}\n{}\n",
            tr("Specimen bending · inferred calculation"),
            self.draft.origin.label(),
            tr("Published Janas et al. (2022) equations, pp. 3–4; not an independent measurement or certified test."),
            PAPER_DOI,
            tr("Source values and entered units")
        );
        for (i, (field, raw)) in Field::ALL.into_iter().zip(&self.draft.values).enumerate() {
            out.push_str(&format!("{}: {} {}\n", field_label(field), raw.trim(), self.draft.unit(i)));
        }
        out.push_str(&format!(
            "{}: {}\n",
            tr("User provenance"),
            if self.draft.provenance.is_empty() { tr("Not specified") } else { &self.draft.provenance }
        ));
        out.push_str(&format!(
            "{}\nh = {:.17e} mm\nL = {:.17e} mm\nt = {:.17e} mm\nc = {:.17e} mm\nE_s = {:.17e} MPa\nE_c = {:.17e} MPa\nν_s = {:.17e}\nν_c = {:.17e}\n",
            tr("Normalized calculation inputs"),n.deflection_mm,n.span_mm,n.substrate_thickness_mm,n.coating_thickness_mm,
            n.substrate_modulus_mpa,n.coating_modulus_mpa,n.substrate_poisson,n.coating_poisson));
        out.push_str(&format!(
            "{} {:.17e} MPa\n{} {:.17e} MPa\n{} {:.17e} MPa\n{} {:.17e}\n{} {:.17e}%\nh/L = {:.17e}\n(t+c)/L = {:.17e}\n",
            tr("Substrate term"),r.substrate_term_mpa,tr("Coating term"),r.coating_term_mpa,
            tr("Inferred coating internal stress"),r.inferred_stress_mpa,tr("Inferred shrinkage fraction"),r.inferred_shrinkage_fraction,
            tr("Inferred shrinkage percent"),r.inferred_shrinkage_percent,r.deflection_span_ratio,r.combined_thickness_span_ratio));
        if r.apparent_substrate_ratio || r.apparent_coating_ratio {
            out.push_str(apparent_notice());
            out.push('\n');
        }
        if r.relatively_large_geometry {
            out.push_str(geometry_notice());
            out.push('\n');
        }
        out.push_str(tr("No chemical rate, actual-paint age, crack prediction or artwork change. Numerical digits do not establish measurement uncertainty."));
        out
    }
}

#[derive(Default)]
pub(super) struct SpecimenBendingPanel {
    draft: Draft,
    report: Option<Report>,
    error: Option<Problem>,
    #[cfg(test)]
    fields: [Option<Rect>; 8],
    #[cfg(test)]
    buttons: [Option<Rect>; 4],
    #[cfg(test)]
    unit_buttons: [Option<Rect>; 6],
    #[cfg(test)]
    unit_choices: [[Option<Rect>; 4]; 6],
}
impl SpecimenBendingPanel {
    #[cfg(test)]
    pub(super) fn evidence(&self) -> (Draft, Option<Report>, Option<Problem>) {
        (self.draft.clone(), self.current_report().cloned(), self.error)
    }
    #[cfg(test)]
    pub(super) fn button_rect(&self, i: usize) -> Option<Rect> {
        self.buttons[i]
    }
    fn current_report(&self) -> Option<&Report> {
        self.report.as_ref().filter(|r| r.draft == self.draft)
    }
    fn invalidate(&mut self) {
        self.report = None;
        self.error = None;
    }
    fn calculate(&mut self) {
        self.invalidate();
        match self.draft.input().and_then(|input| lab::calculate(input).map_err(Problem::Calculation)) {
            Ok(result) => self.report = Some(Report { draft: self.draft.clone(), result }),
            Err(e) => self.error = Some(e),
        }
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Specimen bending · inferred calculation"));
        ui.small(tr("A separate dimensional calculator for the coated-specimen deflection equations reported by Janas et al. (2022), pp. 3–4. Enter specimen-specific observations and material properties you already have. No pigment or substrate constants are supplied; no actual measurements are inferred from a digital layer."));
        ui.hyperlink_to(tr("Janas et al. (2022) · primary paper"), PAPER_DOI);
        ui.small(tr("Use a nonnegative deflection magnitude h from the paper's shrinkage-oriented measurement configuration, not an arbitrary signed displacement or curved image. The output is inferred coating stress and contraction under that equation; it is not a generic bending measurement, an ASTM-certified test, or actual-paint guidance."));
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let example = ui.button(tr("Load synthetic example (NOT measured)"));
            #[cfg(test)]
            {
                self.buttons[0] = Some(example.rect);
            }
            if example.clicked() {
                self.draft = Draft::synthetic();
                self.invalidate();
            }
            let clear = ui.button(tr("Clear specimen and receipt"));
            #[cfg(test)]
            {
                self.buttons[1] = Some(clear.rect);
            }
            if clear.clicked() {
                self.draft = Draft::default();
                self.invalidate();
            }
        });
        ui.strong(self.draft.origin.label());
        if self.draft.origin == Origin::SyntheticDerived {
            ui.small(tr("All edits remain synthetic-derived until Clear specimen and receipt starts a new user-entered specimen."));
        }
        let mut changed = false;
        // Each input has its own explicit length/modulus unit, avoiding
        // accidental mixing of coating thickness with span units.
        for (i, (field, raw)) in Field::ALL.into_iter().zip(&mut self.draft.values).enumerate() {
            ui.push_id(("specimen field", i), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(field_label(field));
                    let response = ui.add(
                        TextEdit::singleline(raw)
                            .hint_text(tr("Required"))
                            .desired_width(112.)
                            .char_limit(MAX_NUMBER_CHARS),
                    );
                    #[cfg(test)]
                    {
                        self.fields[i] = Some(response.rect);
                    }
                    changed |= response.changed();
                    if let Some(u) = self.draft.length_units.get_mut(i) {
                        let prior = *u;
                        #[cfg(test)]
                        {
                            self.unit_choices[i] = [None; 4];
                        }
                        let _menu = ComboBox::from_id_salt("length unit").selected_text(u.label()).show_ui(ui, |ui| {
                            for (_choice, value) in (0..).zip(LengthUnit::ALL) {
                                let _response = ui.selectable_value(u, value, value.label());
                                #[cfg(test)]
                                {
                                    self.unit_choices[i][_choice] = Some(_response.rect);
                                }
                            }
                        });
                        #[cfg(test)]
                        {
                            self.unit_buttons[i] = Some(_menu.response.rect);
                        }
                        changed |= *u != prior;
                    } else if let Some(u) = i.checked_sub(4).and_then(|j| self.draft.modulus_units.get_mut(j)) {
                        let prior = *u;
                        #[cfg(test)]
                        {
                            self.unit_choices[i] = [None; 4];
                        }
                        let _menu = ComboBox::from_id_salt("modulus unit").selected_text(u.label()).show_ui(ui, |ui| {
                            for (_choice, value) in (0..).zip(ModulusUnit::ALL) {
                                let _response = ui.selectable_value(u, value, value.label());
                                #[cfg(test)]
                                {
                                    self.unit_choices[i][_choice] = Some(_response.rect);
                                }
                            }
                        });
                        #[cfg(test)]
                        {
                            self.unit_buttons[i] = Some(_menu.response.rect);
                        }
                        changed |= *u != prior;
                    } else {
                        ui.small(tr("dimensionless"));
                    }
                });
            });
        }
        ui.small(tr("Choosing another unit interprets the unchanged number in that unit; no automatic value rewriting. Decimal point or scientific notation. Numerical admission: nonzero lengths 10⁻⁹–10⁶ mm, deflection may be zero; moduli 10⁻⁶–10⁶ MPa; apparent ratios strictly between −1 and +1; deflection and combined thickness each less than span. These are calculator guards, not validated measurement limits."));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Optional user provenance"));
            let r = ui.add(
                TextEdit::singleline(&mut self.draft.provenance)
                    .hint_text(tr("Specimen ID / source / conditions"))
                    .desired_width(240.)
                    .char_limit(MAX_PROVENANCE_CHARS),
            );
            changed |= r.changed();
        });
        if changed || self.report.as_ref().is_some_and(|r| r.draft != self.draft) {
            self.invalidate();
        }
        ui.small(tr(
            "Reset virtual examples does not erase this separate specimen. Use Clear specimen and receipt here.",
        ));
        let calculate = ui.button(tr("Calculate specimen"));
        #[cfg(test)]
        {
            self.buttons[2] = Some(calculate.rect);
        }
        if calculate.clicked() {
            self.calculate();
        }
        if let Some(e) = self.error {
            ui.colored_label(ui.visuals().warn_fg_color, e.text());
        }
        ui.separator();
        // Display only a current explicitly calculated receipt, never stale
        // output after a field, unit, provenance or origin change.
        if let Some(report) = self.current_report() {
            let r = report.result;
            ui.strong(tr("Published-equation inference from the supplied values"));
            ui.small(report.draft.origin.label());
            let n = r.normalized;
            ui.monospace(format!(
                "h {:.9e} mm · L {:.9e} mm · t {:.9e} mm · c {:.9e} mm",
                n.deflection_mm, n.span_mm, n.substrate_thickness_mm, n.coating_thickness_mm
            ));
            ui.monospace(format!(
                "E_s {:.9e} MPa · E_c {:.9e} MPa · ν_s {:.9e} · ν_c {:.9e}",
                n.substrate_modulus_mpa, n.coating_modulus_mpa, n.substrate_poisson, n.coating_poisson
            ));
            ui.label(format!("{} {:.9e} MPa", tr("Substrate term"), r.substrate_term_mpa));
            ui.label(format!("{} {:.9e} MPa", tr("Coating term"), r.coating_term_mpa));
            ui.strong(format!("{} {:.9e} MPa", tr("Inferred coating internal stress"), r.inferred_stress_mpa));
            ui.strong(format!("{} {:.9e}%", tr("Inferred shrinkage percent"), r.inferred_shrinkage_percent));
            ui.label(format!("{} {:.9e}", tr("Inferred shrinkage fraction"), r.inferred_shrinkage_fraction));
            ui.monospace(format!(
                "h/L {:.9e} · (t+c)/L {:.9e}",
                r.deflection_span_ratio, r.combined_thickness_span_ratio
            ));
            if r.apparent_substrate_ratio || r.apparent_coating_ratio {
                ui.colored_label(ui.visuals().warn_fg_color, apparent_notice());
            }
            if r.relatively_large_geometry {
                ui.colored_label(ui.visuals().warn_fg_color, geometry_notice());
            }
            if !report.draft.provenance.is_empty() {
                ui.label(format!("{}: {}", tr("User provenance"), report.draft.provenance));
            }
            let copy = ui.button(tr("Copy specimen calculation receipt"));
            if copy.clicked() {
                ui.ctx().copy_text(report.text());
            }
            #[cfg(test)]
            {
                self.buttons[3] = Some(copy.rect);
            }
        } else {
            #[cfg(test)]
            {
                self.buttons[3] = None;
            }
            ui.small(tr("No current calculation. Complete the inputs and Calculate specimen."));
        }
        ui.collapsing(tr("Published equations and scope"),|ui|{
            ui.monospace("S = h E_s t³ / [3 L² c(t+c)(1−ν_s)] + h E_c(t+c) / [L²(1−ν_c)]");
            ui.monospace("ε (%) = 100 S (1−ν_c) / E_c");
            ui.small(tr("Both terms retained, including the coating contribution. The equation returns inferred stress and cumulative shrinkage, not a chemical rate or direct free-strain measurement. Unit normalization uses mm and MPa. No measured specimen, uncertainty model, formula-derived crack risk, or artwork modification is supplied."));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Key, Modifiers, OutputCommand, PointerButton, Pos2, RawInput, vec2};

    #[test]
    fn blank_draft_rejects_missing_number_invalid_provenance_and_all_invalid_inputs() {
        let mut p = SpecimenBendingPanel::default();
        assert_eq!(p.draft.values, [(); 8].map(|_| String::new()));
        assert_eq!(p.draft.origin, Origin::Entered);
        assert!(p.current_report().is_none());
        p.calculate();
        assert_eq!(p.error, Some(Problem::Missing(Field::Deflection)));
        p.draft = Draft::synthetic();
        for (i, field) in Field::ALL.into_iter().enumerate() {
            let saved = p.draft.values[i].clone();
            p.draft.values[i].clear();
            p.calculate();
            assert_eq!(p.error, Some(Problem::Missing(field)));
            assert!(p.current_report().is_none());
            for bad in ["invalid", "NaN", "inf", "1,2", "1e999"] {
                p.draft.values[i] = bad.to_owned();
                p.calculate();
                assert_eq!(p.error, Some(Problem::Number(field)));
                assert!(p.current_report().is_none());
            }
            p.draft.values[i] = saved;
        }
        p.draft.provenance = "line\ncontrol".to_owned();
        p.calculate();
        assert_eq!(p.error, Some(Problem::Provenance));
        assert!(p.current_report().is_none());
        p.draft.provenance = "x".repeat(MAX_PROVENANCE_CHARS + 1);
        p.calculate();
        assert_eq!(p.error, Some(Problem::Provenance));
    }

    #[test]
    fn native_specimen_calculation_blank_synthetic_units_provenance_and_receipt_custody() {
        let mut p = SpecimenBendingPanel::default();
        let ctx = Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 1700.));
        let mut now = 0.;
        let mut frame = |panel: &mut SpecimenBendingPanel, events: Vec<Event>| {
            now += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(now), events, ..Default::default() }, |ui| {
                    panel.show(ui)
                });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
            out
        };
        let pointer = |at, pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        let at = |p: &mut SpecimenBendingPanel,
                  rect: Rect,
                  frame: &mut dyn FnMut(&mut SpecimenBendingPanel, Vec<Event>) -> egui::FullOutput| {
            let point = rect.center();
            assert!(screen.contains(point));
            frame(p, pointer(point, true));
            let out = frame(p, pointer(point, false));
            frame(p, vec![]);
            out
        };
        let button =
            |p: &mut SpecimenBendingPanel,
             i: usize,
             frame: &mut dyn FnMut(&mut SpecimenBendingPanel, Vec<Event>) -> egui::FullOutput| {
                frame(p, vec![]);
                let rect = p.buttons[i].expect("actual specimen action");
                at(p, rect, frame)
            };
        let edit =
            |p: &mut SpecimenBendingPanel,
             i: usize,
             text: &str,
             frame: &mut dyn FnMut(&mut SpecimenBendingPanel, Vec<Event>) -> egui::FullOutput| {
                frame(p, vec![]);
                let rect = p.fields[i].expect("actual specimen text box");
                at(p, rect, frame);
                let mods = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
                frame(
                    p,
                    vec![
                        Event::Key {
                            key: Key::A,
                            physical_key: Some(Key::A),
                            pressed: true,
                            repeat: false,
                            modifiers: mods,
                        },
                        Event::Key {
                            key: Key::A,
                            physical_key: Some(Key::A),
                            pressed: false,
                            repeat: false,
                            modifiers: mods,
                        },
                        Event::Text(text.to_owned()),
                    ],
                );
                assert_eq!(p.draft.values[i], text);
            };
        let length_unit =
            |p: &mut SpecimenBendingPanel,
             i: usize,
             choice: usize,
             frame: &mut dyn FnMut(&mut SpecimenBendingPanel, Vec<Event>) -> egui::FullOutput| {
                frame(p, vec![]);
                let rect = p.unit_buttons[i].expect("actual unit chooser");
                at(p, rect, frame);
                let rect = p.unit_choices[i][choice].expect("actual open unit option");
                at(p, rect, frame);
            };

        frame(&mut p, vec![]);
        assert!(p.draft.values.iter().all(String::is_empty));
        assert!(p.buttons[3].is_none());
        button(&mut p, 2, &mut frame); // Calculate while blank
        assert_eq!(p.error, Some(Problem::Missing(Field::Deflection)));
        assert!(p.current_report().is_none() && p.buttons[3].is_none());
        button(&mut p, 0, &mut frame); // Explicit synthetic example
        assert_eq!(p.draft, Draft::synthetic());
        assert_eq!(p.draft.origin, Origin::SyntheticDerived);
        assert!(p.current_report().is_none() && p.error.is_none(), "loading values is not calculation");
        button(&mut p, 2, &mut frame);
        let first = p.current_report().unwrap().clone();
        assert_eq!(first.result, lab::calculate(Draft::synthetic().input().unwrap()).unwrap());
        assert!((first.result.inferred_shrinkage_percent - 23. / 280.).abs() < 1e-13);
        let copy = button(&mut p, 3, &mut frame);
        let text = first.text();
        assert!(copy.platform_output.commands.iter().any(|c| matches!(c,OutputCommand::CopyText(t) if t==&text)));
        assert!(text.contains(PAPER_DOI) && text.contains(Origin::SyntheticDerived.label()));
        assert!(text.contains("200 µm"));

        // A real unit selection interprets the same entered number in
        // the chosen unit; it must immediately invalidate the old receipt.
        length_unit(&mut p, 0, 1, &mut frame); // µm -> mm
        assert_eq!(p.draft.length_units[0], LengthUnit::Millimetre);
        assert_eq!(p.draft.values[0], "200");
        assert!(p.current_report().is_none() && p.buttons[3].is_none());
        button(&mut p, 2, &mut frame);
        assert_eq!(p.error, Some(Problem::Calculation(lab::Error::DeflectionNotBelowSpan)));
        length_unit(&mut p, 0, 0, &mut frame); // mm -> µm
        assert_eq!(p.draft.length_units[0], LengthUnit::Micrometre);
        button(&mut p, 2, &mut frame);
        assert_eq!(p.current_report(), Some(&first));

        edit(&mut p, 0, "NaN", &mut frame);
        assert!(p.current_report().is_none() && p.buttons[3].is_none());
        button(&mut p, 2, &mut frame);
        assert_eq!(p.error, Some(Problem::Number(Field::Deflection)));
        edit(&mut p, 0, "0", &mut frame);
        button(&mut p, 2, &mut frame);
        let zero = p.current_report().unwrap();
        assert_eq!(zero.result.inferred_shrinkage_percent, 0.);
        assert_eq!(zero.result.inferred_stress_mpa, 0.);
        assert_eq!(zero.draft.origin, Origin::SyntheticDerived);
        // Optional provenance is a receipt owner too, even when the
        // arithmetic result would be identical. It cannot promote origin.
        p.draft.provenance = "Edited synthetic fixture".to_owned();
        frame(&mut p, vec![]);
        assert!(p.current_report().is_none() && p.buttons[3].is_none());
        button(&mut p, 2, &mut frame);
        let receipt = p.current_report().unwrap().text();
        assert!(receipt.contains("Edited synthetic fixture") && receipt.contains(Origin::SyntheticDerived.label()));
        button(&mut p, 1, &mut frame);
        assert_eq!(p.draft, Draft::default());
        assert!(p.current_report().is_none() && p.error.is_none());
        assert!(p.buttons[3].is_none());

        // Enter a new specimen from a genuinely blank draft through the
        // eight actual controls, with its independent entered-data label.
        // These test numbers are synthetic, not actual specimen observations.
        for (i, value) in ["0.2", "20", "0.4", "0.1", "2500", "1000", "0.3", "0.25"].into_iter().enumerate() {
            edit(&mut p, i, value, &mut frame);
        }
        assert!(p.current_report().is_none());
        button(&mut p, 2, &mut frame);
        let entered = p.current_report().unwrap();
        assert_eq!(entered.result, first.result);
        assert_eq!(entered.draft.origin, Origin::Entered);
        assert!(entered.text().contains(Origin::Entered.label()));
        assert!(!entered.text().contains(Origin::SyntheticDerived.label()));
        let stable = p.evidence();
        frame(&mut p, vec![]);
        assert_eq!(p.evidence(), stable);
    }
}
