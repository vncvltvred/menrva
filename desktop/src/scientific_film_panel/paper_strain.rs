//! Detached paper dimensional comparison, operating on explicitly declared
//! entered measurements or an invented example. No canvas or specimen I/O.
use egui::{Color32, Rect, Sense, Stroke, TextEdit, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::paper_strain::{
        self as lab, Affine, Geometry, Input, LengthUnit, Moisture, MoistureBasis, Receipt, State,
    },
    tr,
};
const SOURCE: &str = "https://doi.org/10.1007/s10570-023-05473-5";
const MAX_NUMBER_BYTES: usize = 64;
const MAX_PROVENANCE_CHARS: usize = 256;
const BEFORE_COLOR: Color32 = Color32::from_rgb(90, 171, 222);
const AFTER_COLOR: Color32 = Color32::from_rgb(227, 167, 82);
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Origin {
    #[default]
    Entered,
    Synthetic,
}
impl Origin {
    fn label(self) -> &'static str {
        match self {
            Self::Entered => tr("User-declared measurements · not independently verified"),
            Self::Synthetic => tr("Synthetic example or edited synthetic derivative · NOT measured"),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Lengths,
    Coordinates,
}
impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Lengths => tr("Independent gauge lengths"),
            Self::Coordinates => tr("Matched planar coordinates"),
        }
    }
}
fn state_name(s: State) -> &'static str {
    match s {
        State::Before => tr("Before"),
        State::After => tr("After"),
    }
}
fn gauge_name(i: usize) -> &'static str {
    if i == 0 { tr("Gauge OA / A") } else { tr("Gauge OB / B") }
}
fn point_name(i: usize) -> &'static str {
    [tr("Origin O"), tr("Point A"), tr("Point B"), tr("Independent witness D")]
        .get(i)
        .copied()
        .unwrap_or_else(|| tr("Unknown point"))
}
fn basis_name(b: Option<MoistureBasis>) -> &'static str {
    match b {
        None => tr("Moisture not supplied"),
        Some(MoistureBasis::RelativeHumidity) => tr("Ambient relative humidity (%)"),
        Some(MoistureBasis::DryMassPercent) => tr("Water / dry material mass (%)"),
        Some(MoistureBasis::WetMassPercent) => tr("Water / total sample mass (%)"),
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Draft {
    mode: Mode,
    units: [LengthUnit; 2],
    lengths: [[String; 2]; 2],
    coords: [[String; 8]; 2],
    witness: bool,
    basis: Option<MoistureBasis>,
    moisture: [String; 2],
    provenance: String,
    origin: Origin,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    Gauge(usize),
    Coordinate(usize, usize),
    Moisture,
}
impl Slot {
    fn text(self) -> String {
        match self {
            Self::Gauge(i) => gauge_name(i).to_owned(),
            Self::Coordinate(i, axis) => format!("{} {}", point_name(i), if axis == 0 { "x" } else { "y" }),
            Self::Moisture => tr("Moisture value").to_owned(),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Problem {
    Missing(State, Slot),
    Number(State, Slot),
    Provenance,
    EditTooLong,
    Calculation(lab::Error),
}
impl Problem {
    fn text(self) -> String {
        use lab::Error as E;
        let named = |s: State, detail: &str, reason: &str| format!("{} · {}: {}", state_name(s), detail, reason);
        match self {
            Self::Missing(s, slot) => named(s, &slot.text(), tr("Required input missing")),
            Self::Number(s, slot) => named(s, &slot.text(), tr("Invalid, nonfinite or nonzero-underflowed number")),
            Self::Provenance => tr("Declare specimen and measurement context in a single line of at most 256 characters, without control characters.").to_owned(),
            Self::EditTooLong => tr("Oversized edit refused without truncation. Prior text retained; no calculation carried forward.").to_owned(),
            Self::Calculation(e) => match e {
                E::Length(s, i) => named(s, gauge_name(i), tr("Gauge length outside admission range or too small for entered coordinate scale")),
                E::Coordinate(s, i) => named(s, point_name(i), tr("Coordinate outside the finite absolute millimetre admission range")),
                E::IllConditioned(s) => format!("{}: {}", state_name(s), tr("Non-collinear, adequately separated gauge vectors are required")),
                E::Witness(s) => named(s, point_name(3), tr("Witness must be independently separated from all fitted points, inside the bounded range")),
                E::Orientation => tr("Before and after triangles have opposite handedness. Reflection, mirrored coordinates or point mismatch is not treated as strain.").to_owned(),
                E::Stretch => tr("Gauge or principal stretch outside the application range 0.001–1000.").to_owned(),
                E::Moisture(s) => named(s, tr("Moisture value"), tr("Outside the admitted range for the explicitly declared basis")),
                E::Numerical => tr("Nonfinite or inadmissible numerical result.").to_owned(),
            },
        }
    }
}
fn read(raw: &str, state: State, slot: Slot) -> Result<f64, Problem> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(Problem::Missing(state, slot));
    }
    if raw.len() > MAX_NUMBER_BYTES {
        return Err(Problem::Number(state, slot));
    }
    let value = raw.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or(Problem::Number(state, slot))?;
    let mantissa = raw.split(['e', 'E']).next().unwrap_or("");
    if value == 0. && mantissa.bytes().any(|c| matches!(c, b'1'..=b'9')) {
        return Err(Problem::Number(state, slot));
    }
    Ok(value)
}
impl Draft {
    fn synthetic(mode: Mode) -> Self {
        let mut d = Self {
            mode,
            basis: Some(MoistureBasis::RelativeHumidity),
            moisture: ["40".to_owned(), "60".to_owned()],
            provenance: tr("Invented two-state example; no actual specimen, moisture reading or measurement device.")
                .to_owned(),
            origin: Origin::Synthetic,
            ..Default::default()
        };
        match mode {
            Mode::Lengths => {
                d.lengths = [["100", "80"], ["101", "82.4"]].map(|row| row.map(String::from)); // i18n: literal
            }
            Mode::Coordinates => {
                d.coords = [
                    ["10", "20", "110", "20", "10", "100", "60", "60"],
                    ["30", "40", "30", "141", "-52.4", "42", "-11.2", "91.5"],
                ]
                .map(|row| row.map(String::from)); // i18n: literal
                d.witness = true;
            }
        }
        d
    }
    fn input(&self) -> Result<Input, Problem> {
        let geometry = match self.mode {
            Mode::Lengths => {
                let mut a = [[0.; 2]; 2];
                for ((state, values), source) in State::ALL.into_iter().zip(&mut a).zip(&self.lengths) {
                    for (i, (value, raw)) in values.iter_mut().zip(source).enumerate() {
                        *value = read(raw, state, Slot::Gauge(i))?;
                    }
                }
                Geometry::Lengths { before: a[0], after: a[1] }
            }
            Mode::Coordinates => {
                let mut a = [[[0.; 2]; 3]; 2];
                let mut witness = [[0.; 2]; 2];
                for (((state, points), witness), source) in
                    State::ALL.into_iter().zip(&mut a).zip(&mut witness).zip(&self.coords)
                {
                    let [ox, oy, ax, ay, bx, by, dx, dy] = source;
                    for (i, (p, raw)) in points.iter_mut().zip([[ox, oy], [ax, ay], [bx, by]]).enumerate() {
                        for (axis, (coordinate, raw)) in p.iter_mut().zip(raw).enumerate() {
                            *coordinate = read(raw, state, Slot::Coordinate(i, axis))?;
                        }
                    }
                    if self.witness {
                        for (axis, (coordinate, raw)) in witness.iter_mut().zip([dx, dy]).enumerate() {
                            *coordinate = read(raw, state, Slot::Coordinate(3, axis))?;
                        }
                    }
                }
                Geometry::Coordinates { before: a[0], after: a[1], witness: self.witness.then_some(witness) }
            }
        };
        let moisture = self
            .basis
            .map(|basis| {
                Ok::<_, Problem>(Moisture {
                    basis,
                    before: read(&self.moisture[0], State::Before, Slot::Moisture)?,
                    after: read(&self.moisture[1], State::After, Slot::Moisture)?,
                })
            })
            .transpose()?;
        if self.provenance.trim().is_empty()
            || self.provenance.chars().count() > MAX_PROVENANCE_CHARS
            || self.provenance.chars().any(char::is_control)
        {
            return Err(Problem::Provenance);
        }
        Ok(Input { geometry, units: self.units, moisture })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Report {
    draft: Draft,
    result: Receipt,
}
fn notice() -> &'static str {
    tr(
        "Three points determine an affine approximation exactly, not a full-field measurement; an independent fourth point gives only a local consistency residual. Projection, registration, out-of-plane warping and measurement uncertainty are not corrected. No moisture uptake, stress, elastic modulus, rate, causal response, specimen treatment or artwork change is inferred.",
    )
}
fn angle_text(v: Option<f64>) -> String {
    v.map_or_else(|| tr("Undefined near numerical isotropy").to_owned(), |r| format!("{:.17e}°", r.to_degrees()))
}
impl Report {
    fn text(&self) -> String {
        let mut out = format!(
            "{}\n{}\n{}: {}\n{}: {}\n{}\n{}\n",
            tr("Paper dimensional strain · two-state comparison"),
            self.draft.origin.label(),
            tr("Mode"),
            self.draft.mode.name(),
            tr("Declared specimen and measurement context"),
            self.draft.provenance,
            tr(
                "Vonk et al. (2023), sheet-scale in-plane correlation, pp.11139–40; original Menrva arithmetic, no measurement embedded."
            ),
            SOURCE,
        );
        for (((state, unit), lengths), coords) in
            State::ALL.into_iter().zip(self.draft.units).zip(&self.draft.lengths).zip(&self.draft.coords)
        {
            out.push_str(&format!("{} · {}\n", state_name(state), unit.symbol()));
            match self.draft.mode {
                Mode::Lengths => {
                    for (g, raw) in lengths.iter().enumerate() {
                        out.push_str(&format!("{}: {}\n", gauge_name(g), raw));
                    }
                }
                Mode::Coordinates => {
                    for (p, [x, y]) in
                        coords.as_chunks::<2>().0.iter().take(if self.draft.witness { 4 } else { 3 }).enumerate()
                    {
                        out.push_str(&format!("{}: x {} · y {}\n", point_name(p), x, y));
                    }
                }
            }
        }
        for (i, g) in self.result.gauges.iter().enumerate() {
            out.push_str(&format!(
                "{} · {} {:.17e} mm · {} {:.17e} mm · {} {:.17e} · {} {:+.17e}%\n",
                gauge_name(i),
                tr("Before"),
                g.before_mm,
                tr("After"),
                g.after_mm,
                tr("Stretch"),
                g.stretch,
                tr("Engineering strain"),
                100. * g.strain
            ));
        }
        if let Some(a) = self.result.affine {
            out.push_str(&format!(
                "F = [[{:.17e}, {:.17e}], [{:.17e}, {:.17e}]]\nE_xx = {:.17e}\nE_xy = {:.17e}\nE_yy = {:.17e}\n",
                a.deformation[0][0],
                a.deformation[0][1],
                a.deformation[1][0],
                a.deformation[1][1],
                a.green[0],
                a.green[1],
                a.green[2]
            )); // i18n: literal
            out.push_str(&format!(
                "{}: [{:.17e}, {:.17e}]\n{}: [{:.17e}, {:.17e}]\n{}: {}\n{}: {:.17e}°\n{} {:.17e} mm² · {} {:.17e} mm²\n{} {:.17e} · {} {:+.17e}%\n",
                tr("Principal stretches"),a.principal_stretches[0],a.principal_stretches[1],
                tr("Principal Green-Lagrange strains"),a.principal_green[0],a.principal_green[1],
                tr("Major axis in original coordinates"),angle_text(a.major_axis_radians),
                tr("Polar rotation between frames"),a.polar_rotation_radians.to_degrees(),
                tr("Before triangle area"),a.area_before_mm2,tr("After triangle area"),a.area_after_mm2,
                tr("Area ratio"),a.area_ratio,tr("In-plane fractional area change"),100.*(a.area_ratio-1.)
            ));
            if let Some(w) = a.witness {
                out.push_str(&format!(
                    "{}: [{:.17e}, {:.17e}] mm\n{}: [{:.17e}, {:.17e}] mm\n{}: [{:+.17e}, {:+.17e}] mm · {:.17e} mm · {:.17e}\n",
                    tr("Independent actual witness relative to O"),w.actual_after_mm[0],w.actual_after_mm[1],
                    tr("Affine-predicted witness relative to O"),w.predicted_after_mm[0],w.predicted_after_mm[1],
                    tr("Witness residual vector · norm · relative norm"),w.residual_mm[0],w.residual_mm[1],w.residual_norm_mm,w.residual_fraction
                ));
            } else {
                out.push_str(tr("No independent witness supplied."));
                out.push('\n');
            }
        } else {
            out.push_str(tr(
                "Two gauge lengths do not establish shear, area, independent principal axes, or rotation.",
            ));
            out.push('\n');
        }
        match self.result.moisture {
            None => {
                out.push_str(basis_name(None));
                out.push('\n');
            }
            Some(m) => {
                out.push_str(&format!(
                    "{}\n{}: {} · {}: {}\n{} {:+.17e}\n",
                    basis_name(Some(m.source.basis)),
                    tr("Before"),
                    self.draft.moisture[0],
                    tr("After"),
                    self.draft.moisture[1],
                    tr("Change in declared basis, percentage points"),
                    m.delta_percentage_points
                ));
                if let Some(sec) = m.gauge_percent_per_point {
                    for (i, v) in sec.into_iter().enumerate() {
                        out.push_str(&format!(
                            "{} · {} {:+.17e}\n",
                            gauge_name(i),
                            tr("Endpoint strain percent per percentage point"),
                            v
                        ));
                    }
                } else {
                    out.push_str(tr("Equal or numerically near-equal moisture endpoints: secant undefined."));
                    out.push('\n');
                }
                out.push_str(tr("RH is ambient, not sample moisture. Dry-mass and wet-mass bases are not converted. This endpoint secant is not a fitted or causal material coefficient."));
                out.push('\n');
            }
        }
        out.push_str(notice());
        out
    }
}
#[derive(Default)]
pub(super) struct PaperStrainPanel {
    draft: Draft,
    report: Option<Report>,
    error: Option<Problem>,
    #[cfg(test)]
    fields: [[Option<Rect>; 8]; 2],
    #[cfg(test)]
    moisture_fields: [Option<Rect>; 2],
    #[cfg(test)]
    buttons: [Option<Rect>; 4],
    #[cfg(test)]
    modes: [Option<Rect>; 2],
    #[cfg(test)]
    unit_controls: [Option<Rect>; 2],
    #[cfg(test)]
    unit_choices: [[Option<Rect>; 5]; 2],
    #[cfg(test)]
    witness_control: Option<Rect>,
    #[cfg(test)]
    provenance_rect: Option<Rect>,
}
impl PaperStrainPanel {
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
        match self.draft.input().and_then(|input| lab::evaluate(input).map_err(Problem::Calculation)) {
            Ok(result) => self.report = Some(Report { draft: self.draft.clone(), result }),
            Err(e) => self.error = Some(e),
        }
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.heading(tr("Paper · measured dimensional strain"));
        ui.small(tr("Compare two declared sets of gauge lengths or matched planar coordinates. Coordinate mode separates rigid frame rotation from in-plane strain and can check a fourth independent point. No image correlation, moisture experiment or material response is performed by the app."));
        ui.hyperlink_to(tr("Vonk et al. (2023) · sheet and fibre hygro-expansion"), SOURCE);
        ui.strong(self.draft.origin.label());
        let mut edited = false;
        let mut refused = false;
        ui.horizontal_wrapped(|ui| {
            for (i, mode) in [Mode::Lengths, Mode::Coordinates].into_iter().enumerate() {
                let r = ui.selectable_label(self.draft.mode == mode, mode.name());
                #[cfg(test)]
                {
                    self.modes[i] = Some(r.rect);
                }
                #[cfg(not(test))]
                let _ = i;
                if r.clicked() && self.draft.mode != mode {
                    self.draft.mode = mode;
                    edited = true;
                }
            }
            let load = ui.button(tr("Load synthetic paper dimensions"));
            let clear = ui.button(tr("Clear local paper measurement"));
            #[cfg(test)]
            {
                self.buttons[0] = Some(load.rect);
                self.buttons[1] = Some(clear.rect);
            }
            if load.clicked() {
                self.draft = Draft::synthetic(self.draft.mode);
                edited = true;
            }
            if clear.clicked() {
                self.draft = Draft { mode: self.draft.mode, ..Default::default() };
                edited = true;
            }
        });
        if self.draft.mode == Mode::Coordinates {
            ui.small(tr("O, A and B must be the same non-collinear points in both states, measured in consistent Cartesian handedness and axis convention. Do not infer machine/cross direction without declared orientation. Use local origins to avoid subtractive loss."));
            let control =
                ui.checkbox(&mut self.draft.witness, tr("Independent fourth point D in both states (not fitted)"));
            edited |= control.changed();
            #[cfg(test)]
            {
                self.witness_control = Some(control.rect);
            }
        } else {
            ui.small(tr("Enter two independently measured gauge lengths in each state. No orthogonality, angle, area, shear, rotation or principal-axis estimate is assumed."));
            #[cfg(test)]
            {
                self.witness_control = None;
            }
        }
        #[cfg(test)]
        {
            self.fields = [[None; 8]; 2];
            self.unit_choices = [[None; 5]; 2];
        }
        for (i, state) in State::ALL.into_iter().enumerate() {
            let (Some(unit), Some(lengths), Some(coords)) =
                (self.draft.units.get_mut(i), self.draft.lengths.get_mut(i), self.draft.coords.get_mut(i))
            else {
                continue;
            };
            ui.horizontal_wrapped(|ui| {
                ui.strong(state_name(state));
                let selection = egui::ComboBox::from_id_salt(("paper_strain_unit", i))
                    .selected_text(unit.symbol())
                    .show_ui(ui, |ui| {
                        for (j, choice) in LengthUnit::ALL.into_iter().enumerate() {
                            let r = ui.selectable_value(unit, choice, choice.symbol());
                            edited |= r.changed();
                            #[cfg(test)]
                            {
                                self.unit_choices[i][j] = Some(r.rect);
                            }
                            #[cfg(not(test))]
                            let _ = j;
                        }
                    });
                #[cfg(test)]
                {
                    self.unit_controls[i] = Some(selection.response.rect);
                }
                #[cfg(not(test))]
                let _ = selection;
            });
            ui.horizontal_wrapped(|ui| match self.draft.mode {
                Mode::Lengths => {
                    for (j, raw) in lengths.iter_mut().enumerate() {
                        ui.label(gauge_name(j));
                        let (r, lost) = number_edit(ui, raw);
                        edited |= r.changed();
                        refused |= lost;
                        #[cfg(test)]
                        {
                            self.fields[i][j] = Some(r.rect);
                        }
                    }
                }
                Mode::Coordinates => {
                    for (p, raw_pair) in coords
                        .as_chunks_mut::<2>()
                        .0
                        .iter_mut()
                        .take(if self.draft.witness { 4 } else { 3 })
                        .enumerate()
                    {
                        ui.label(point_name(p));
                        for (_axis, raw) in raw_pair.iter_mut().enumerate() {
                            ui.small(if _axis == 0 { "x" } else { "y" });
                            let _j = p * 2 + _axis;
                            let (r, lost) = number_edit(ui, raw);
                            edited |= r.changed();
                            refused |= lost;
                            #[cfg(test)]
                            {
                                self.fields[i][_j] = Some(r.rect);
                            }
                        }
                    }
                }
            });
        }
        ui.small(tr("Units reinterpret the entered numbers, not in-place conversion. Both gauges and coordinate differences are normalized to millimetres. Geometry checks use application numerical bounds, not specimen validity or uncertainty."));
        let select = egui::ComboBox::from_id_salt("paper_strain_moisture")
            .selected_text(basis_name(self.draft.basis))
            .show_ui(ui, |ui| {
                for basis in [
                    None,
                    Some(MoistureBasis::RelativeHumidity),
                    Some(MoistureBasis::DryMassPercent),
                    Some(MoistureBasis::WetMassPercent),
                ] {
                    edited |= ui.selectable_value(&mut self.draft.basis, basis, basis_name(basis)).changed();
                }
            });
        let _ = select;
        #[cfg(test)]
        {
            self.moisture_fields = [None; 2];
        }
        if self.draft.basis.is_some() {
            ui.horizontal_wrapped(|ui| {
                for ((_i, state), raw) in (0..).zip(State::ALL).zip(&mut self.draft.moisture) {
                    ui.label(state_name(state));
                    let (r, lost) = number_edit(ui, raw);
                    edited |= r.changed();
                    refused |= lost;
                    #[cfg(test)]
                    {
                        self.moisture_fields[_i] = Some(r.rect);
                    }
                }
            });
            ui.small(tr("Enter both percentages in the same declared basis. Ambient RH is not sample moisture. No dry-mass to wet-mass conversion, equilibrium or causality is assumed."));
        }
        ui.label(tr("Declared specimen, matching-point axes and measurement context"));
        let old = self.draft.provenance.clone();
        let r = ui.add(TextEdit::singleline(&mut self.draft.provenance).desired_width(f32::INFINITY));
        edited |= r.changed();
        if r.changed() && self.draft.provenance.chars().count() > MAX_PROVENANCE_CHARS {
            self.draft.provenance = old;
            refused = true;
        }
        #[cfg(test)]
        {
            self.provenance_rect = Some(r.rect);
        }
        if edited {
            self.invalidate();
            if refused {
                self.error = Some(Problem::EditTooLong);
            }
        }
        let calculate = ui.button(tr("Calculate paper dimensions"));
        #[cfg(test)]
        {
            self.buttons[2] = Some(calculate.rect);
        }
        if calculate.clicked() && !refused {
            self.calculate();
        }
        if let Some(e) = self.error {
            ui.colored_label(ui.visuals().error_fg_color, e.text());
        }
        let mut copy_rect: Option<Rect> = None;
        if let Some(r) = self.current_report() {
            ui.separator();
            ui.strong(tr("Local two-state result · supplied dimensional arithmetic"));
            ui.small(r.draft.origin.label());
            gauge_diagram(ui, &r.result);
            for (i, g) in r.result.gauges.iter().enumerate() {
                ui.label(format!(
                    "{}: {:.9e} → {:.9e} mm · {} {:.9e} · {} {:+.9e}%",
                    gauge_name(i),
                    g.before_mm,
                    g.after_mm,
                    tr("Stretch"),
                    g.stretch,
                    tr("Engineering strain"),
                    100. * g.strain
                ));
            }
            if let Some(a) = r.result.affine {
                affine_diagram(ui, a);
                ui.monospace(format!(
                    "F = [[{:.8e}, {:.8e}], [{:.8e}, {:.8e}]]",
                    a.deformation[0][0], a.deformation[0][1], a.deformation[1][0], a.deformation[1][1]
                )); // i18n: literal
                ui.monospace(format!("E_xx {:.8e} · E_xy {:.8e} · E_yy {:.8e}", a.green[0], a.green[1], a.green[2])); // i18n: literal
                ui.small(tr("Green-Lagrange tensor in original coordinate axes; E_xy is tensor shear, not engineering shear. Coordinates and axes are user-declared."));
                ui.label(format!(
                    "{}: {:.9e} · {:.9e}",
                    tr("Principal stretches"),
                    a.principal_stretches[0],
                    a.principal_stretches[1]
                ));
                ui.label(format!(
                    "{}: {:.9e} · {:.9e}",
                    tr("Principal Green-Lagrange strains"),
                    a.principal_green[0],
                    a.principal_green[1]
                ));
                ui.label(format!("{}: {}", tr("Major axis in original coordinates"), angle_text(a.major_axis_radians)));
                ui.label(format!(
                    "{}: {:.9e}°",
                    tr("Polar rotation between frames"),
                    a.polar_rotation_radians.to_degrees()
                ));
                ui.label(format!(
                    "{} {:.9e} mm² · {} {:.9e} mm²",
                    tr("Before triangle area"),
                    a.area_before_mm2,
                    tr("After triangle area"),
                    a.area_after_mm2
                ));
                ui.strong(format!(
                    "{} {:.9e} · {} {:+.9e}%",
                    tr("Area ratio"),
                    a.area_ratio,
                    tr("In-plane fractional area change"),
                    100. * (a.area_ratio - 1.)
                ));
                if let Some(w) = a.witness {
                    ui.label(format!(
                        "{} {:.9e} mm · {} {:.9e}",
                        tr("Independent witness residual norm"),
                        w.residual_norm_mm,
                        tr("Relative to larger after gauge"),
                        w.residual_fraction
                    ));
                    ui.small(tr("Witness is not fitted. Zero residual does not establish a global affine or undistorted measurement."));
                } else {
                    ui.small(tr("No independent witness supplied."));
                }
            } else {
                ui.small(tr(
                    "Gauge lengths alone cannot establish area, shear, independent principal axes or rotation.",
                ));
            }
            if let Some(m) = r.result.moisture {
                ui.label(format!(
                    "{} · {} {:+.9e}",
                    basis_name(Some(m.source.basis)),
                    tr("Change in declared basis, percentage points"),
                    m.delta_percentage_points
                ));
                if let Some([a, b]) = m.gauge_percent_per_point {
                    ui.label(format!(
                        "{}: A {:+.9e} · B {:+.9e}",
                        tr("Endpoint strain percent per percentage point"),
                        a,
                        b
                    ));
                } else {
                    ui.small(tr("Equal or numerically near-equal moisture endpoints: secant undefined."));
                }
                ui.small(tr("Endpoint secants are not fitted or causal material coefficients."));
            }
            let copy = ui.button(tr("Copy paper dimensions receipt"));
            copy_rect = Some(copy.rect);
            if copy.clicked() {
                ui.ctx().copy_text(r.text());
            }
        } else {
            ui.small(tr("No current result. Complete the active geometry and declared context, then calculate."));
        }
        #[cfg(test)]
        {
            self.buttons[3] = copy_rect;
        }
        #[cfg(not(test))]
        let _ = copy_rect;
        ui.small(notice());
        ui.collapsing(tr("Numerical admission and geometry"),|ui|{
            ui.monospace("F = [a',b'] [a,b]⁻¹; E=(FᵀF−I)/2; J=det(F)"); // i18n: literal
            ui.small(tr("Length 0.0001–1,000,000 mm; absolute coordinate at most 1,000,000 mm; coordinate gauge must also exceed one million binary64 epsilon times absolute coordinate scale. Triangle sine at least 0.001 and ratio of larger to smaller gauge at most 1000; no mirrored handedness. Stretch bounds 0.001–1000. Major axis withheld near numerical isotropy. Moisture secants withheld below 1e−8 percentage-point difference."));
        });
    }
}
fn number_edit(ui: &mut Ui, value: &mut String) -> (egui::Response, bool) {
    let old = value.clone();
    let r = ui.add(TextEdit::singleline(value).desired_width(84.));
    let refused = r.changed() && value.len() > MAX_NUMBER_BYTES;
    if refused {
        *value = old;
    }
    (r, refused)
}
fn gauge_diagram(ui: &mut Ui, r: &Receipt) {
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(BEFORE_COLOR, tr("Before"));
        ui.colored_label(AFTER_COLOR, tr("After"));
        ui.small(tr("Common length scale"));
    });
    let max = r.gauges.iter().fold(0.0f64, |m, g| m.max(g.before_mm).max(g.after_mm));
    for (i, g) in r.gauges.iter().enumerate() {
        ui.small(gauge_name(i));
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(1., 450.), 18.), Sense::hover());
        for (j, (length, color)) in [(g.before_mm, BEFORE_COLOR), (g.after_mm, AFTER_COLOR)].into_iter().enumerate() {
            let top = rect.top() + j as f32 * 9.;
            let bar = Rect::from_min_max(
                pos2(rect.left(), top),
                pos2(rect.left() + rect.width() * (length / max) as f32, top + 7.),
            );
            ui.painter().rect_filled(bar, 0., color);
        }
    }
}
fn affine_diagram(ui: &mut Ui, a: Affine) {
    ui.small(tr("Both coordinate triangles use one spatial scale, with origins aligned but frame rotation retained. Points D, if supplied, are independent of the fit; the connecting segment shows the witness discrepancy."));
    let mut bounds = [[0.0f64; 2]; 2];
    let mut extend = |p: lab::Point| {
        let [min, max] = &mut bounds;
        for ((low, high), value) in min.iter_mut().zip(max).zip(p) {
            *low = low.min(value);
            *high = high.max(value);
        }
    };
    for p in a.before_vectors_mm.into_iter().chain(a.after_vectors_mm) {
        extend(p);
    }
    if let Some(w) = a.witness {
        for p in [w.before_mm, w.actual_after_mm, w.predicted_after_mm] {
            extend(p);
        }
    }
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(1., 450.), 220.), Sense::hover());
    if rect.width() < 20. {
        return;
    }
    let plot = rect.shrink(8.);
    let center = [(bounds[0][0] + bounds[1][0]) * 0.5, (bounds[0][1] + bounds[1][1]) * 0.5];
    let sx = f64::from(plot.width()) / (bounds[1][0] - bounds[0][0]);
    let sy = f64::from(plot.height()) / (bounds[1][1] - bounds[0][1]);
    let scale = sx.min(sy);
    let position = |v: lab::Point| {
        pos2(
            plot.center().x + ((v[0] - center[0]) * scale) as f32,
            plot.center().y - ((v[1] - center[1]) * scale) as f32,
        )
    };
    let painter = ui.painter();
    let origin = position([0., 0.]);
    for (vs, color) in [(a.before_vectors_mm, BEFORE_COLOR), (a.after_vectors_mm, AFTER_COLOR)] {
        let p = position(vs[0]);
        let q = position(vs[1]);
        for pair in [[origin, p], [p, q], [q, origin]] {
            painter.line_segment(pair, Stroke::new(1.7, color));
        }
        for v in [origin, p, q] {
            painter.circle_filled(v, 2.5, color);
        }
    }
    if let Some(w) = a.witness {
        let before = position(w.before_mm);
        let after = position(w.actual_after_mm);
        let predicted = position(w.predicted_after_mm);
        painter.circle_stroke(before, 4., Stroke::new(1.5, BEFORE_COLOR));
        painter.circle_stroke(after, 4., Stroke::new(1.5, AFTER_COLOR));
        painter.circle_stroke(predicted, 3., Stroke::new(1.5, ui.visuals().text_color()));
        painter.line_segment([after, predicted], Stroke::new(1.5, ui.visuals().text_color()));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, OutputCommand, PointerButton, Pos2, RawInput};
    #[test]
    fn missing_values_nonzero_underflow_witness_and_origin() {
        let mut p = PaperStrainPanel::default();
        p.calculate();
        assert_eq!(p.error, Some(Problem::Missing(State::Before, Slot::Gauge(0))));
        p.draft = Draft::synthetic(Mode::Coordinates);
        p.draft.coords[1][7].clear();
        p.calculate();
        assert_eq!(p.error, Some(Problem::Missing(State::After, Slot::Coordinate(3, 1))));
        p.draft.coords[1][7] = "1e-999".to_owned();
        p.calculate();
        assert_eq!(p.error, Some(Problem::Number(State::After, Slot::Coordinate(3, 1))));
        p.draft.witness = false;
        p.calculate();
        assert!(p.current_report().unwrap().result.affine.unwrap().witness.is_none());
        assert_eq!(p.draft.origin, Origin::Synthetic);
        p.draft.provenance.clear();
        p.calculate();
        assert_eq!(p.error, Some(Problem::Provenance));
    }
    #[test]
    fn native_two_state_modes_input_units_receipt_custody_witness() {
        let mut p = PaperStrainPanel::default();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 1700.));
        let mut time = 0.;
        let mut frame = |p: &mut PaperStrainPanel, events: Vec<Event>| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
            out
        };
        let at = |p: &mut PaperStrainPanel,
                  r: Rect,
                  frame: &mut dyn FnMut(&mut PaperStrainPanel, Vec<Event>) -> egui::FullOutput| {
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
            |p: &mut PaperStrainPanel,
             i: usize,
             frame: &mut dyn FnMut(&mut PaperStrainPanel, Vec<Event>) -> egui::FullOutput| {
                frame(p, vec![]);
                let r = p.buttons[i].unwrap();
                at(p, r, frame)
            };
        let edit = |p: &mut PaperStrainPanel,
                    r: Rect,
                    value: &str,
                    frame: &mut dyn FnMut(&mut PaperStrainPanel, Vec<Event>) -> egui::FullOutput| {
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
                    Event::Paste(value.to_owned()),
                ],
            );
        };
        frame(&mut p, vec![]);
        assert!(p.draft.lengths.iter().flatten().all(String::is_empty));
        button(&mut p, 2, &mut frame);
        assert_eq!(p.error, Some(Problem::Missing(State::Before, Slot::Gauge(0))));
        button(&mut p, 0, &mut frame);
        assert!(p.current_report().is_none());
        button(&mut p, 2, &mut frame);
        let first = p.current_report().unwrap().clone();
        assert!(first.result.affine.is_none());
        assert!((first.result.gauges[1].strain - 0.03).abs() < 1e-12);
        let copy = button(&mut p, 3, &mut frame);
        assert!(
            copy.platform_output.commands.iter().any(|c| matches!(c,OutputCommand::CopyText(t) if t==&first.text()))
        );
        let r = p.unit_controls[0].unwrap();
        at(&mut p, r, &mut frame);
        let r = p.unit_choices[0][2].unwrap();
        at(&mut p, r, &mut frame);
        assert_eq!(p.draft.units[0], LengthUnit::Centimetre);
        assert_eq!(p.draft.lengths[0], [String::from("100"), String::from("80")]);
        assert!(p.current_report().is_none() && p.buttons[3].is_none());
        let r = p.modes[1].unwrap();
        at(&mut p, r, &mut frame);
        assert_eq!(p.draft.mode, Mode::Coordinates);
        button(&mut p, 0, &mut frame);
        button(&mut p, 2, &mut frame);
        let a = p.current_report().unwrap().result.affine.unwrap();
        assert!((a.area_ratio - 1.0403).abs() < 1e-12);
        assert!(a.witness.unwrap().residual_norm_mm < 1e-12);
        let r = p.fields[1][7].unwrap();
        edit(&mut p, r, "92.5", &mut frame);
        assert!(p.current_report().is_none());
        button(&mut p, 2, &mut frame);
        let b = p.current_report().unwrap().result.affine.unwrap();
        assert_eq!(a.deformation, b.deformation);
        assert!((b.witness.unwrap().residual_norm_mm - 1.).abs() < 1e-12);
        let r = p.moisture_fields[1].unwrap();
        edit(&mut p, r, "40", &mut frame);
        button(&mut p, 2, &mut frame);
        assert!(p.current_report().unwrap().result.moisture.unwrap().gauge_percent_per_point.is_none());
        let r = p.witness_control.unwrap();
        at(&mut p, r, &mut frame);
        assert!(p.current_report().is_none());
        button(&mut p, 2, &mut frame);
        assert!(p.current_report().unwrap().result.affine.unwrap().witness.is_none());
        let r = p.fields[1][4].unwrap();
        edit(&mut p, r, "110", &mut frame);
        button(&mut p, 2, &mut frame);
        assert_eq!(p.error, Some(Problem::Calculation(lab::Error::Orientation)));
        assert_eq!(p.draft.origin, Origin::Synthetic);
        assert!(p.current_report().is_none());
        button(&mut p, 1, &mut frame);
        assert_eq!(p.draft.origin, Origin::Entered);
        assert!(p.draft.coords.iter().flatten().all(String::is_empty));
    }
}
