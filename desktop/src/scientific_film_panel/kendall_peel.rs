//! Detached published-equation flexible-strip calculator. No painting,
//! real adhesive testing, measurement, or file owner is reachable.
#[cfg(test)]
use egui::Rect;
use egui::{Color32, ComboBox, Sense, TextEdit, Ui, vec2};
use menrva_core::{
    paint_film_lab::kendall_peel::{self as lab, Field, Inextensible, Input, Mode, Quantity, Receipt, Strip, Unit},
    tr,
};

const MAX_NUMBER: usize = 64;
const MAX_PROVENANCE: usize = 256;
const DOI: &str = "https://doi.org/10.1088/0022-3727/8/13/005";
const PDF: &str = "https://bdml.stanford.edu/twiki/pub/Rise/AdhesionModels/Kendall75peeling.pdf";
const SWEEP: [f64; 7] = [0., 30., 60., 90., 120., 150., 180.];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Choice {
    #[default]
    Forward,
    Inverse,
}
impl Choice {
    fn index(self) -> usize {
        if self == Self::Forward { 4 } else { 5 }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Forward => tr("Energy from tensile force"),
            Self::Inverse => tr("Tensile force for target energy"),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Origin {
    #[default]
    Entered,
    Synthetic,
}
impl Origin {
    fn label(self) -> &'static str {
        match self {
            Self::Entered => tr("User-entered strip data · not independently verified"),
            Self::Synthetic => tr("Synthetic example or edited synthetic derivative · NOT measured"),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Draft {
    values: [String; 6],
    units: [Unit; 6],
    choice: Choice,
    origin: Origin,
    provenance: String,
}
impl Default for Draft {
    fn default() -> Self {
        Self {
            values: Default::default(),
            units: [
                Unit::Millimetre,
                Unit::Micrometre,
                Unit::Megapascal,
                Unit::Degree,
                Unit::Newton,
                Unit::JoulePerSquareMetre,
            ],
            choice: Choice::Forward,
            origin: Origin::Entered,
            provenance: String::new(),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Problem {
    Missing(Field),
    Number(Field),
    Underflow(Field),
    Provenance,
    Calculation(lab::Error),
}
fn field_label(f: Field) -> &'static str {
    match f {
        Field::Width => tr("Strip width b"),
        Field::Thickness => tr("Strip thickness d"),
        Field::Modulus => tr("Strip Young’s modulus E"),
        Field::Angle => tr("Peel angle θ"),
        Field::Force => tr("Applied tensile force F"),
        Field::Energy => tr("Target effective fracture energy R"),
    }
}
impl Problem {
    fn text(self) -> String {
        match self {
            Self::Missing(f) => format!("{}: {}", tr("Required strip input missing"), field_label(f)),
            Self::Number(f) => {
                format!("{}: {}", tr("Enter a finite decimal number with the explicit unit"), field_label(f))
            }
            Self::Underflow(f) => format!(
                "{}: {}",
                tr(
                    "A nonzero decimal entry rounds to zero at numerical precision. Enter a representable value or explicit zero; no numeric result admitted."
                ),
                field_label(f)
            ),
            Self::Provenance => tr("Provenance must be a bounded single line without control characters").to_owned(),
            Self::Calculation(lab::Error::WrongUnit(f)) => {
                format!("{}: {}", tr("Unit dimension does not match the strip input"), field_label(f))
            }
            Self::Calculation(lab::Error::Invalid(f)) => {
                format!("{}: {}", tr("Strip input outside the stated numerical admission range"), field_label(f))
            }
            Self::Calculation(lab::Error::NotThinStrip) => {
                tr("Strip thickness must be smaller than its width").to_owned()
            }
            Self::Calculation(lab::Error::Numerical) => tr("Strip calculation outside numerical admission").to_owned(),
        }
    }
}
impl Draft {
    fn synthetic(choice: Choice) -> Self {
        Self {
            values: ["20", "100", "10", "90", "1", "51.25"].map(String::from),
            choice,
            origin: Origin::Synthetic,
            ..Default::default()
        } // i18n: literal
    }
    fn active(&self) -> [usize; 5] {
        [0, 1, 2, 3, self.choice.index()]
    }
    fn input(&self) -> Result<Input, Problem> {
        if self.provenance.chars().count() > MAX_PROVENANCE || self.provenance.chars().any(char::is_control) {
            return Err(Problem::Provenance);
        }
        let mut quantities = self.units.map(|unit| Quantity { value: 0., unit });
        for (i, ((field, raw), quantity)) in Field::ALL.into_iter().zip(&self.values).zip(&mut quantities).enumerate() {
            if !self.active().contains(&i) {
                continue;
            }
            if raw.len() > MAX_NUMBER || raw.chars().any(char::is_control) {
                return Err(Problem::Number(field));
            }
            let token = raw.trim();
            if token.is_empty() {
                return Err(Problem::Missing(field));
            }
            let val = token.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or(Problem::Number(field))?;
            if val == 0. && token.bytes().take_while(|&b| b != b'e' && b != b'E').any(|b| matches!(b, b'1'..=b'9')) {
                return Err(Problem::Underflow(field));
            }
            quantity.value = val;
        }
        let [width, thickness, modulus, angle, force, energy] = quantities;
        let strip = Strip { width, thickness, modulus, angle };
        let mode = match self.choice {
            Choice::Forward => Mode::EnergyFromForce(force),
            Choice::Inverse => Mode::ForceForEnergy(energy),
        };
        Ok(Input { strip, mode })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Report {
    draft: Draft,
    result: Receipt,
    sweep: [Result<Receipt, lab::Error>; 7],
}
fn geometry_notice() -> &'static str {
    tr(
        "Thickness/width is at or above 0.1. The arithmetic is shown, but the thin flexible-strip assumption is not established. This is an application diagnostic, not a validated cutoff.",
    )
}
fn strain_notice() -> &'static str {
    tr(
        "Inferred linear tensile strain is at or above 0.1. The arithmetic is shown, but the small-strain assumption is not established. Do not interpret this as a physical force prediction.",
    )
}
fn zero_notice() -> &'static str {
    tr(
        "Zero angle is the mathematical parallel-pull limit of the elastic equation, not a validated peel configuration or evidence of a real failure path.",
    )
}
fn comparison_text(c: Inextensible) -> String {
    match c {
        Inextensible::Finite { force_n, tension_n_m } => format!("{force_n:.17e} N · {tension_n_m:.17e} N/m"), // i18n: literal
        Inextensible::NoFiniteForce => {
            tr("No finite inextensible force for this positive target at zero angle").to_owned()
        }
        Inextensible::Indeterminate => {
            tr("Inextensible zero-angle zero-energy equation is indeterminate (any force)").to_owned()
        }
    }
}
impl Report {
    fn text(&self) -> String {
        let r = self.result;
        let n = r.normalized;
        let mut out = format!(
            "{}\n{}\n{}\n{}\n{}",
            tr("Flexible strip adhesion · Kendall equation"),
            self.draft.origin.label(),
            self.draft.choice.label(),
            DOI,
            tr("Source values and entered units")
        ); // i18n: literal
        for (i, ((field, raw), unit)) in
            Field::ALL.into_iter().zip(&self.draft.values).zip(self.draft.units).enumerate()
        {
            if self.draft.active().contains(&i) {
                out.push_str(&format!("\n{}: {} {}", field_label(field), raw.trim(), unit.symbol()));
            }
        } // i18n: literal
        out.push_str(&format!(
            "\n{}: {}",
            tr("User provenance"),
            if self.draft.provenance.is_empty() { tr("Not specified") } else { &self.draft.provenance }
        )); // i18n: literal
        out.push_str(&format!(
            "\n{}\nb = {:.17e} m\nd = {:.17e} m\nE = {:.17e} Pa\nθ = {:.17e} rad\nEd = {:.17e} N/m\n1−cos θ = {:.17e}", // i18n: literal
            tr("Normalized calculation inputs"),
            n.width_m,
            n.thickness_m,
            n.modulus_pa,
            n.angle_rad,
            r.rigidity_n_m,
            r.angle_factor
        )); // i18n: literal
        out.push_str(&format!("\n{} {:.17e} N\n{} {:.17e} N/m\n{} {:.17e}\n{} {:.17e} Pa\n{} {:.17e} J/m²\n{} {:.17e} J/m²\n{} {:.17e} J/m²",
            tr("Tensile force"),r.force_n,tr("Force per strip width"),r.tension_n_m,tr("Linear tensile strain"),r.tensile_strain,tr("Linear tensile stress"),r.tensile_stress_pa,
            tr("Geometric term"),r.geometric_j_m2,tr("Elastic term"),r.elastic_j_m2,tr("Model energy release"),r.energy_j_m2)); // i18n: literal
        if let (Some(target), Some(residual)) = (r.target_j_m2, r.residual_j_m2) {
            out.push_str(&format!(
                "\n{} {:.17e} J/m²\n{} {:+.17e} J/m²",
                tr("Declared target"),
                target,
                tr("Algebraic residual"),
                residual
            )); // i18n: literal
        }
        if let Some(c) = r.inextensible {
            out.push_str(&format!("\n{}: {}", tr("Inextensible comparison"), comparison_text(c)));
        } // i18n: literal
        if r.relatively_thick {
            out.push('\n');
            out.push_str(geometry_notice());
        }
        if r.relatively_large_strain {
            out.push('\n');
            out.push_str(strain_notice());
        }
        if r.zero_angle_limit {
            out.push('\n');
            out.push_str(zero_notice());
        }
        out.push('\n');
        out.push_str(tr("Kendall (1975) Eq. (2); effective fracture energy is not thermodynamic work of adhesion. Model arithmetic only, not a certified test, a conservation recommendation, or a digital paint measurement."));
        out
    }
}

#[derive(Default)]
pub(super) struct KendallPeelPanel {
    draft: Draft,
    report: Option<Report>,
    error: Option<Problem>,
    #[cfg(test)]
    fields: [Option<Rect>; 6],
    #[cfg(test)]
    buttons: [Option<Rect>; 4],
    #[cfg(test)]
    modes: [Option<Rect>; 2],
    #[cfg(test)]
    unit_buttons: [Option<Rect>; 6],
    #[cfg(test)]
    unit_choices: [[Option<Rect>; 5]; 6],
}
impl KendallPeelPanel {
    fn current_report(&self) -> Option<&Report> {
        self.report.as_ref().filter(|r| r.draft == self.draft)
    }
    fn clear_report(&mut self) {
        self.report = None;
        self.error = None;
    }
    fn calculate(&mut self) {
        self.clear_report();
        match self
            .draft
            .input()
            .and_then(|input| input.calculate().map(|result| (input, result)).map_err(Problem::Calculation))
        {
            Ok((input, result)) => {
                let sweep = SWEEP.map(|angle| {
                    Input {
                        strip: Strip { angle: Quantity { value: angle, unit: Unit::Degree }, ..input.strip },
                        ..input
                    }
                    .calculate()
                });
                self.report = Some(Report { draft: self.draft.clone(), result, sweep });
            }
            Err(e) => self.error = Some(e),
        }
    }
    #[cfg(test)]
    pub(super) fn evidence(&self) -> (Draft, Option<Report>, Option<Problem>) {
        (self.draft.clone(), self.current_report().cloned(), self.error)
    }
    #[cfg(test)]
    pub(super) fn button_rect(&self, i: usize) -> Option<Rect> {
        self.buttons.get(i).copied().flatten()
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Flexible strip adhesion · Kendall equation"));
        ui.small(tr("Separate dimensional calculation for a thin linear-elastic strip on a rigid substrate under tensile force, from Kendall (1975), Eq. (2). Enter strip-specific information from a declared source. No actual material constants, test protocol, artwork, or adhesive handling recommendation is supplied."));
        ui.hyperlink_to(tr("Kendall (1975) · primary paper"), DOI);
        ui.hyperlink_to(tr("Original paper scan"), PDF);
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let r = ui.button(tr("Load synthetic example (NOT measured)"));
            #[cfg(test)]
            {
                self.buttons[0] = Some(r.rect);
            }
            if r.clicked() {
                self.draft = Draft::synthetic(self.draft.choice);
                self.clear_report();
            }
            let r = ui.button(tr("Clear strip and receipt"));
            #[cfg(test)]
            {
                self.buttons[1] = Some(r.rect);
            }
            if r.clicked() {
                self.draft = Draft { choice: self.draft.choice, ..Default::default() };
                self.clear_report();
            }
        });
        let prior = self.draft.clone();
        ui.horizontal_wrapped(|ui| {
            for (_i, m) in [(0, Choice::Forward), (1, Choice::Inverse)] {
                let _r = ui.selectable_value(&mut self.draft.choice, m, m.label());
                #[cfg(test)]
                {
                    self.modes[_i] = Some(_r.rect);
                }
            }
        });
        ui.strong(self.draft.origin.label());
        if self.draft.origin == Origin::Synthetic {
            ui.small(tr(
                "Every edit remains synthetic-derived until the explicit clear action starts a new user-entered strip.",
            ));
        }
        let active = self.draft.active();
        for (i, ((field, value), u)) in
            Field::ALL.into_iter().zip(&mut self.draft.values).zip(&mut self.draft.units).enumerate()
        {
            if !active.contains(&i) {
                continue;
            }
            ui.push_id(("kendall_input", i), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(field_label(field));
                    let _r = ui.add(
                        TextEdit::singleline(value)
                            .hint_text(tr("Required"))
                            .desired_width(114.)
                            .char_limit(MAX_NUMBER),
                    );
                    #[cfg(test)]
                    {
                        self.fields[i] = Some(_r.rect);
                        self.unit_choices[i] = [None; 5];
                    }
                    let _menu = ComboBox::from_id_salt("unit").selected_text(u.symbol()).show_ui(ui, |ui| {
                        for (_j, &v) in (0..).zip(Unit::for_dimension(field.dimension())) {
                            let _r = ui.selectable_value(u, v, v.symbol());
                            #[cfg(test)]
                            {
                                self.unit_choices[i][_j] = Some(_r.rect);
                            }
                        }
                    });
                    #[cfg(test)]
                    {
                        self.unit_buttons[i] = Some(_menu.response.rect);
                    }
                });
            });
        }
        ui.small(tr("Unit changes reinterpret the same number. Numerical admission (not measurement limits): length 10⁻¹²–10³ m, modulus 10⁻³–10¹² Pa, nonzero angle 10⁻¹⁵ rad to π (or explicit zero), positive entered force / energy 10⁻¹⁵–10¹² N or J/m² (or explicit zero); thickness below width."));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Optional user provenance"));
            ui.add(
                TextEdit::singleline(&mut self.draft.provenance)
                    .hint_text(tr("Strip / source / conditions"))
                    .desired_width(245.)
                    .char_limit(MAX_PROVENANCE),
            );
        });
        if self.draft != prior || self.report.as_ref().is_some_and(|r| r.draft != self.draft) {
            self.clear_report();
        }
        ui.small(tr("No actual load is applied. Reset virtual examples does not erase these independent dimensional inputs. Use the clear action here."));
        let calc = ui.button(tr("Calculate strip"));
        #[cfg(test)]
        {
            self.buttons[2] = Some(calc.rect);
        }
        if calc.clicked() {
            self.calculate();
        }
        if let Some(e) = self.error {
            ui.colored_label(ui.visuals().warn_fg_color, e.text());
        }
        ui.separator();
        let mut copy_rect = None;
        if let Some(report) = self.current_report() {
            let r = report.result;
            let n = r.normalized;
            ui.strong(tr("Published-equation result · model arithmetic"));
            ui.small(report.draft.origin.label());
            ui.monospace(format!(
                "b {:.9e} m · d {:.9e} m · E {:.9e} Pa · θ {:.9e} rad",
                n.width_m, n.thickness_m, n.modulus_pa, n.angle_rad
            )); // i18n: literal
            ui.label(format!(
                "{} {:.9e} N/m · {} {:.9e}",
                tr("Extensional rigidity Ed"),
                r.rigidity_n_m,
                tr("Angular factor"),
                r.angle_factor
            ));
            ui.strong(format!("{} {:.9e} N", tr("Tensile force"), r.force_n));
            ui.label(format!("{} {:.9e} N/m", tr("Force per strip width"), r.tension_n_m));
            ui.label(format!("{} {:.9e}", tr("Linear tensile strain"), r.tensile_strain));
            ui.label(format!("{} {:.9e} Pa", tr("Linear tensile stress"), r.tensile_stress_pa));
            ui.strong(format!("{} {:.9e} J/m²", tr("Model energy release"), r.energy_j_m2));
            ui.label(format!(
                "{} {:.9e} J/m² · {} {:.9e} J/m²",
                tr("Geometric term"),
                r.geometric_j_m2,
                tr("Elastic term"),
                r.elastic_j_m2
            ));
            energy_bar(ui, r);
            if let (Some(target), Some(residual)) = (r.target_j_m2, r.residual_j_m2) {
                ui.monospace(format!(
                    "{} {:.9e} J/m² · {} {:+.2e} J/m²",
                    tr("Declared target"),
                    target,
                    tr("Algebraic residual"),
                    residual
                ));
            }
            if let Some(comp) = r.inextensible {
                ui.label(format!("{}: {}", tr("Inextensible comparison"), comparison_text(comp)));
            }
            if r.relatively_thick {
                ui.colored_label(ui.visuals().warn_fg_color, geometry_notice());
            }
            if r.relatively_large_strain {
                ui.colored_label(ui.visuals().warn_fg_color, strain_notice());
            }
            if r.zero_angle_limit {
                ui.colored_label(ui.visuals().warn_fg_color, zero_notice());
            }
            ui.small(tr("Displayed precision does not establish source uncertainty. Effective fracture energy R is not thermodynamic work of adhesion and can depend on crack speed. The algebraic residual is numerical, not measurement error."));
            if !report.draft.provenance.is_empty() {
                ui.label(format!("{}: {}", tr("User provenance"), report.draft.provenance));
            }
            let copy = ui.button(tr("Copy strip calculation receipt"));
            if copy.clicked() {
                ui.ctx().copy_text(report.text());
            }
            copy_rect = Some(copy.rect);
            ui.collapsing(tr("Same entered strip and load or target, varied mathematical angle"), |ui| {
                egui::Grid::new("kendall_sweep").striped(true).show(ui, |ui| {
                    ui.strong(tr("Angle"));
                    ui.strong(if report.draft.choice == Choice::Forward { tr("Energy J/m²") } else { tr("Force N") });
                    ui.strong(tr("Elastic share"));
                    ui.strong(tr("Model diagnostic"));
                    ui.end_row();
                    for (angle, s) in SWEEP.into_iter().zip(&report.sweep) {
                        ui.label(format!("{angle:.0}°"));
                        match s {
                            Ok(s) => {
                                ui.monospace(format!(
                                    "{:.6e}",
                                    if report.draft.choice == Choice::Forward { s.energy_j_m2 } else { s.force_n }
                                ));
                                ui.monospace(
                                    s.elastic_share
                                        .map_or_else(|| tr("Undefined").to_owned(), |v| format!("{:.3}%", 100. * v)),
                                );
                                ui.small(if s.zero_angle_limit {
                                    tr("Mathematical limit")
                                } else if s.relatively_large_strain || s.relatively_thick {
                                    tr("Assumption not established")
                                } else {
                                    tr("Arithmetic only")
                                });
                            }
                            Err(e) => {
                                ui.label(Problem::Calculation(*e).text());
                                ui.label("—");
                                ui.label("—");
                            }
                        }
                        ui.end_row();
                    }
                });
            });
        } else {
            ui.small(tr("No current calculation. Complete the active inputs and Calculate strip."));
        }
        #[cfg(test)]
        {
            self.buttons[3] = copy_rect;
        }
        #[cfg(not(test))]
        let _ = copy_rect;
        ui.collapsing(tr("Published equation and scope"),|ui|{
            ui.monospace("T = F/b; K = Ed; A = 2 sin²(θ/2)"); // i18n: literal
            ui.monospace("G = TA + T²/(2K)"); // i18n: literal
            ui.monospace("T = 2R/(A + √(A² + 2R/K))"); // i18n: literal
            ui.monospace("A = 0: T = √(2KR)"); // i18n: literal
            ui.small(tr("The inverse uses the rationalized nonnegative root to avoid cancellation. With no elasticity, positive target at zero angle has no finite force and zero target at zero angle is indeterminate. The full elastic equation has a unique nonnegative root. No bending, stress history, substrate compliance, viscoelasticity, crack speed law, actual separation, or conservation decision is predicted."));
        });
    }
}
fn energy_bar(ui: &mut Ui, r: Receipt) {
    let geo = Color32::from_rgb(104, 174, 198);
    let elastic = Color32::from_rgb(218, 158, 88);
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(geo, tr("Geometric contribution"));
        ui.colored_label(elastic, tr("Elastic contribution"));
    });
    if let Some(share) = r.elastic_share {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(1., 420.), 12.), Sense::hover());
        let split = rect.left() + rect.width() * (1. - share) as f32;
        let a = egui::Rect::from_min_max(rect.min, egui::pos2(split, rect.bottom()));
        let b = egui::Rect::from_min_max(egui::pos2(split, rect.top()), rect.max);
        ui.painter().rect_filled(a, 0., geo);
        ui.painter().rect_filled(b, 0., elastic);
        ui.small(format!("{} {:.6}%", tr("Elastic share of model energy"), 100. * share));
    } else {
        ui.small(tr("Zero total energy; fractional contributions are undefined."));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, OutputCommand, PointerButton, Pos2, RawInput};
    #[test]
    fn input_missing_underflow_wrong_dimension_and_origin() {
        let mut p = KendallPeelPanel::default();
        p.calculate();
        assert_eq!(p.error, Some(Problem::Missing(Field::Width)));
        p.draft = Draft::synthetic(Choice::Inverse);
        for (i, field) in p.draft.active().into_iter().map(|i| (i, Field::ALL[i])) {
            let old = p.draft.values[i].clone();
            p.draft.values[i].clear();
            p.calculate();
            assert_eq!(p.error, Some(Problem::Missing(field)));
            p.draft.values[i] = "1e-999".to_owned();
            p.calculate();
            assert_eq!(p.error, Some(Problem::Underflow(field)));
            p.draft.values[i] = old;
        }
        p.draft.values[5] = "0e-999".to_owned();
        p.calculate();
        assert_eq!(p.current_report().unwrap().result.force_n, 0.);
        p.draft.units[5] = Unit::Newton;
        p.calculate();
        assert_eq!(p.error, Some(Problem::Calculation(lab::Error::WrongUnit(Field::Energy))));
        assert!(p.current_report().is_none());
    }
    #[test]
    fn native_strip_input_mode_unit_receipt_custody_and_parallel_limit() {
        let mut p = KendallPeelPanel::default();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 1700.));
        let mut time = 0.;
        let mut frame = |p: &mut KendallPeelPanel, events: Vec<Event>| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
            out
        };
        let at = |p: &mut KendallPeelPanel,
                  r: Rect,
                  frame: &mut dyn FnMut(&mut KendallPeelPanel, Vec<Event>) -> egui::FullOutput| {
            let pos = r.center();
            assert!(screen.contains(pos));
            let pointer = |pressed| {
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
                ]
            };
            frame(p, pointer(true));
            let out = frame(p, pointer(false));
            frame(p, vec![]);
            out
        };
        let button =
            |p: &mut KendallPeelPanel,
             i: usize,
             frame: &mut dyn FnMut(&mut KendallPeelPanel, Vec<Event>) -> egui::FullOutput| {
                frame(p, vec![]);
                let r = p.buttons[i].unwrap();
                at(p, r, frame)
            };
        let edit = |p: &mut KendallPeelPanel,
                    i: usize,
                    text: &str,
                    frame: &mut dyn FnMut(&mut KendallPeelPanel, Vec<Event>) -> egui::FullOutput| {
            frame(p, vec![]);
            let r = p.fields[i].unwrap();
            at(p, r, frame);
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
        frame(&mut p, vec![]);
        assert!(p.draft.values.iter().all(String::is_empty));
        button(&mut p, 2, &mut frame);
        assert_eq!(p.error, Some(Problem::Missing(Field::Width)));
        button(&mut p, 0, &mut frame);
        assert!(p.current_report().is_none());
        button(&mut p, 2, &mut frame);
        let a = p.current_report().unwrap().clone();
        assert!((a.result.energy_j_m2 - 51.25).abs() < 1e-12);
        let copy = button(&mut p, 3, &mut frame);
        assert!(copy.platform_output.commands.iter().any(|c| matches!(c,OutputCommand::CopyText(t) if t==&a.text())));
        let r = p.modes[1].unwrap();
        at(&mut p, r, &mut frame);
        assert!(p.current_report().is_none() && p.buttons[3].is_none());
        assert_eq!(p.draft.choice, Choice::Inverse);
        button(&mut p, 2, &mut frame);
        assert!((p.current_report().unwrap().result.force_n - 1.).abs() < 1e-12);
        let r = p.unit_buttons[5].unwrap();
        at(&mut p, r, &mut frame);
        let r = p.unit_choices[5][3].unwrap();
        at(&mut p, r, &mut frame); // J/m² to N/m
        assert_eq!(p.draft.values[5], "51.25");
        assert_eq!(p.draft.units[5], Unit::NewtonPerMetre);
        assert!(p.current_report().is_none());
        button(&mut p, 2, &mut frame);
        assert!((p.current_report().unwrap().result.force_n - 1.).abs() < 1e-12);
        edit(&mut p, 3, "0", &mut frame);
        edit(&mut p, 5, "5", &mut frame);
        button(&mut p, 2, &mut frame);
        let zero = p.current_report().unwrap();
        assert!((zero.result.force_n - 2.).abs() < 1e-12);
        assert_eq!(zero.result.inextensible, Some(Inextensible::NoFiniteForce));
        edit(&mut p, 5, "1e-999", &mut frame);
        assert!(p.current_report().is_none());
        button(&mut p, 2, &mut frame);
        assert_eq!(p.error, Some(Problem::Underflow(Field::Energy)));
        assert_eq!(p.draft.origin, Origin::Synthetic);
        assert!(p.buttons[3].is_none());
        button(&mut p, 1, &mut frame);
        assert!(p.draft.values.iter().all(String::is_empty));
        assert_eq!(p.draft.origin, Origin::Entered);
        assert!(p.current_report().is_none());
    }
}
