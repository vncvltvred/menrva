//! Native, local, read-only measurement study. User-declared numerical
//! values are not captured from the canvas or a camera. No color commit,
//! palette, profile, adaptation, pigment or sensor owner is modified.

use crate::colours::{of_hex, srgb};
use egui::{ComboBox, Event, Id, ImeEvent, Sense, TextBuffer, TextEdit, Ui, text::CharIndex, vec2};
use menrva_core::munsell::{
    chips,
    measurement::{
        AtlasMatch, Backing, Basis, Condition, Error, Geometry, Illuminant, Input, Measurement, Method, Observer,
        Origin, Uv, compare, compare_hyab, compare_reference, nearest_reference,
    },
    notation,
};
mod repeatability;
mod spectra;
mod uncertainty;
mod y_uncertainty;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Format {
    Xyz,
    #[default]
    Lab,
}
#[derive(Clone, Debug, PartialEq)]
struct Draft {
    name: String,
    format: Format,
    values: [String; 3],
    basis: Option<Basis>,
    illuminant: Illuminant,
    observer: Observer,
    white: [String; 2],
    other: String,
    geometry: Geometry,
    backing: Backing,
    uv: Uv,
    setup: String,
    confirmed: bool,
    origin: Origin,
}
impl Default for Draft {
    fn default() -> Self {
        Self {
            name: String::new(),
            format: Format::Lab,
            values: std::array::from_fn(|_| String::new()),
            basis: None,
            illuminant: Illuminant::D50,
            observer: Observer::Cie1931,
            white: std::array::from_fn(|_| String::new()),
            other: String::new(),
            geometry: Geometry::Unknown,
            backing: Backing::Unknown,
            uv: Uv::Unknown,
            setup: String::new(),
            confirmed: false,
            origin: Origin::Declared,
        }
    }
}
const NUMERIC_BYTES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NumericRefusal {
    Length(usize),
    Control,
}
impl NumericRefusal {
    fn message(self) -> String {
        match self {
            Self::Length(bytes) => {
                format!("Numeric edit refused ({bytes} UTF-8 bytes; maximum {NUMERIC_BYTES}). Previous text retained.")
            }
            Self::Control => "Numeric edit refused: control characters or line breaks. Previous text retained.".into(),
        }
    }
    fn message_at(self, limit: usize) -> String {
        if limit == NUMERIC_BYTES {
            return self.message();
        }
        match self {
            Self::Length(bytes) => menrva_core::trf(
                "Numeric edit refused ({0} UTF-8 bytes; maximum {1}). Previous text retained.",
                &[("0", &bytes), ("1", &limit)],
            ),
            Self::Control => {
                menrva_core::tr("Numeric edit refused: control characters or line breaks. Previous text retained.")
                    .to_owned()
            }
        }
    }
}
fn numeric_refusal(s: &str) -> Option<NumericRefusal> {
    numeric_refusal_at(s, NUMERIC_BYTES)
}
fn numeric_refusal_at(s: &str, limit: usize) -> Option<NumericRefusal> {
    if s.len() > limit {
        Some(NumericRefusal::Length(s.len()))
    } else if s.chars().any(char::is_control) {
        Some(NumericRefusal::Control)
    } else {
        None
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DraftError {
    Invalid(Error),
    Underflow,
}
impl From<Error> for DraftError {
    fn from(error: Error) -> Self {
        Self::Invalid(error)
    }
}
impl DraftError {
    fn message(self) -> &'static str {
        match self {
            Self::Invalid(error) => error.message(),
            Self::Underflow => menrva_core::tr(
                "A nonzero decimal entry rounds to zero at numerical precision. Enter a representable value or explicit zero; no numeric result admitted.",
            ),
        }
    }
}
fn number(s: &str, error: Error) -> Result<f64, DraftError> {
    if numeric_refusal(s).is_some() {
        return Err(error.into());
    }
    let token = s.trim();
    let v = token.parse::<f64>().map_err(|_| error)?;
    if !v.is_finite() {
        return Err(error.into());
    }
    // The complete token has already passed the standard float grammar.
    // Exponent digits alone do not make a zero significand nonzero.
    // Preserve signed/explicit zero and representable subnormals; only
    // refuse a mathematically nonzero decimal whose parsed value is zero.
    if v == 0. && token.bytes().take_while(|&b| b != b'e' && b != b'E').any(|b| matches!(b, b'1'..=b'9')) {
        return Err(DraftError::Underflow);
    }
    Ok(v)
}
impl Draft {
    fn condition(&self) -> Result<Condition, DraftError> {
        match self.basis {
            None => Err(Error::White.into()),
            Some(Basis::AtlasC2) => Ok(Condition::atlas_c2()),
            Some(Basis::DeclaredWhite) => Ok(Condition::declared(
                self.illuminant,
                self.observer,
                number(&self.white[0], Error::White)?,
                number(&self.white[1], Error::White)?,
                if self.illuminant == Illuminant::Other { &self.other } else { "" },
            )?),
        }
    }
    fn record(&self) -> Result<Measurement, DraftError> {
        let [a, b, c] = [
            number(&self.values[0], Error::Input)?,
            number(&self.values[1], Error::Input)?,
            number(&self.values[2], Error::Input)?,
        ];
        let input = match self.format {
            Format::Xyz => Input::Xyz([a, b, c]),
            Format::Lab => Input::Lab([a, b, c]),
        };
        Ok(Measurement::new(
            &self.name,
            self.condition()?,
            Method::new(self.geometry, self.backing, self.uv, &self.setup)?,
            input,
            self.origin,
            self.confirmed,
        )?)
    }
    fn example(i: usize) -> Self {
        let vals = if i == 0 { ["51", "18", "-24"] } else { ["54", "20", "-23"] };
        Self {
            name: if i == 0 { "Synthetic study A".into() } else { "Synthetic study B".into() },
            format: Format::Lab,
            values: vals.map(str::to_owned),
            basis: Some(Basis::AtlasC2),
            geometry: Geometry::FortyFive0,
            backing: Backing::Opaque,
            uv: Uv::Controlled,
            setup: "Hypothetical numerical exercise; no instrument".into(),
            confirmed: true,
            origin: Origin::Synthetic,
            ..Self::default()
        }
    }
}

#[derive(Default)]
struct Slot {
    draft: Draft,
    record: Option<Measurement>,
    error: Option<DraftError>,
    numeric_refusals: [Option<NumericRefusal>; 5],
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct AtlasReport {
    slot: usize,
    index: usize,
    result: Result<(AtlasMatch, AtlasMatch), Error>,
}
#[derive(Default)]
pub(super) struct MeasurementState {
    slots: [Slot; 2],
    active: usize,
    report: Option<AtlasReport>,
    hyab_open: bool,
    spectral_open: bool,
    spectra: spectra::SpectralState,
    uncertainty: uncertainty::UncertaintyState,
    y_uncertainty: y_uncertainty::State,
    repeatability: repeatability::State,
    #[cfg(test)]
    hits: Hits,
}
#[cfg(test)]
#[derive(Default)]
struct Hits {
    demo: Option<egui::Rect>,
    atlas: Option<egui::Rect>,
    hyab: Option<egui::Rect>,
    pair_copy: Option<egui::Rect>,
    first_value: Option<egui::Rect>,
    first_value_id: Option<Id>,
    values: [Option<egui::Rect>; 3],
    xyz_format: Option<egui::Rect>,
    white: [Option<egui::Rect>; 2],
    spectral_entry: Option<egui::Rect>,
    spectral_back: Option<egui::Rect>,
    record: Option<egui::Rect>,
    b: Option<egui::Rect>,
    declared: Option<egui::Rect>,
}

fn field(ui: &mut Ui, name: &str, v: &mut String, limit: usize) -> egui::Response {
    ui.label(name);
    ui.add(TextEdit::singleline(v).char_limit(limit).desired_width((ui.available_width() - 4.0).max(65.0)))
}

// Native TextEdit's char_limit truncates an insertion *after* deleting
// the selected text. Keep a bounded complete edit transaction instead:
// no partial numerical token ever reaches Draft::record or its receipt.
struct NumericBuffer {
    original: String,
    value: String,
    limit: usize,
    refusal: Option<NumericRefusal>,
}
impl NumericBuffer {
    fn reject(&mut self, reason: NumericRefusal) {
        if self.refusal.is_none() {
            self.refusal = Some(reason);
        }
        self.value.clone_from(&self.original);
    }
}
impl TextBuffer for NumericBuffer {
    fn is_mutable(&self) -> bool {
        true
    }
    fn as_str(&self) -> &str {
        &self.value
    }
    fn insert_text(&mut self, text: &str, char_index: CharIndex) -> usize {
        if self.refusal.is_some() {
            return 0;
        }
        let bytes = self.value.len().saturating_add(text.len());
        if bytes > self.limit {
            self.reject(NumericRefusal::Length(bytes));
            return 0;
        }
        if let Some(reason) = numeric_refusal_at(text, self.limit) {
            self.reject(reason);
            return 0;
        }
        TextBuffer::insert_text(&mut self.value, text, char_index)
    }
    fn delete_char_range(&mut self, range: std::ops::Range<CharIndex>) {
        if self.refusal.is_none() {
            TextBuffer::delete_char_range(&mut self.value, range);
        }
    }
    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Self>()
    }
}

// The single-line native paste path normalizes CR/LF to spaces before
// calling TextBuffer. Consult original offered input at this exact field
// owner as well, so a line break cannot turn into a valid numeric token.
fn offered_numeric_text(event: &Event, id: Id, focused: bool, middle: bool) -> Option<&str> {
    match event {
        Event::Paste(s) if focused => Some(s),
        Event::Text(s) if focused && s != "\n" && s != "\r" => Some(s),
        Event::Ime(ImeEvent::Commit(s) | ImeEvent::Preedit { text: s, .. }) if focused && s != "\n" && s != "\r" => {
            Some(s)
        }
        Event::MiddleClickPaste { text, .. } if middle => Some(text),
        Event::AccessKitActionRequest(request)
            if request.target_node == id.accesskit_id()
                && request.target_tree == egui::accesskit::TreeId::ROOT
                && matches!(
                    request.action,
                    egui::accesskit::Action::SetValue | egui::accesskit::Action::ReplaceSelectedText
                ) =>
        {
            match &request.data {
                Some(egui::accesskit::ActionData::Value(text)) => Some(text),
                _ => None,
            }
        }
        _ => None,
    }
}

fn numeric_field(ui: &mut Ui, name: &str, value: &mut String, refused: &mut Option<NumericRefusal>) -> egui::Response {
    numeric_field_with_limit(ui, name, value, refused, "measurement number", NUMERIC_BYTES) // i18n: literal — stable widget identity.
}

// Local Estimate has its own existing 32-byte admission bound and
// widget namespace. Keep the Measurement wrapper's exact 64-byte
// contract, IDs, diagnostics and edit semantics unchanged.
pub(super) fn numeric_field_with_limit(
    ui: &mut Ui,
    name: &str,
    value: &mut String,
    refused: &mut Option<NumericRefusal>,
    owner: &str,
    limit: usize,
) -> egui::Response {
    ui.label(name);
    let id = ui.make_persistent_id((owner, name));
    let focused = ui.memory(|m| m.has_focus(id));
    let middle = ui.ctx().read_response(id).is_some_and(|r| r.contains_pointer());
    let (raw_refusal, editing) = ui.input(|i| {
        let reason = i
            .events
            .iter()
            .filter_map(|e| offered_numeric_text(e, id, focused, middle))
            .find_map(|s| numeric_refusal_at(s, limit));
        // Focus may arrive by Tab during the native widget's own pass.
        // Snapshot potential insertion frames, not idle frames.
        let editing = focused && !i.events.is_empty()
            || i.events.iter().any(|e| {
                matches!(
                    e,
                    Event::Text(_)
                        | Event::Paste(_)
                        | Event::Ime(_)
                        | Event::MiddleClickPaste { .. }
                        | Event::AccessKitActionRequest(_)
                )
            });
        (reason, editing)
    });
    let previous_state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    // Native state clones share the undoer. Snapshot it only on an edit
    // frame so a rejected paste cannot become an undo/redo entry.
    let undo = editing.then(|| previous_state.undoer());
    let mut buffer = NumericBuffer { original: value.clone(), value: value.clone(), limit, refusal: raw_refusal };
    let output = TextEdit::singleline(&mut buffer).id(id).desired_width((ui.available_width() - 4.).max(65.)).show(ui);
    let response = output.response.response;
    // The first visible middle-click target or a field gaining keyboard
    // focus in this pass may not have been recognized before TextEdit.
    // Validate raw offers against the actual response as well.
    let newly_focused_edit = !focused && response.has_focus() && response.changed();
    let actual_middle = response.contains_pointer();
    if newly_focused_edit || actual_middle {
        let reason = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| offered_numeric_text(e, id, newly_focused_edit, actual_middle))
                .find_map(|s| numeric_refusal_at(s, limit))
        });
        if let Some(reason) = reason {
            buffer.reject(reason);
        }
    }
    if let Some(reason) = buffer.refusal {
        *refused = Some(reason);
        let mut previous_state = previous_state;
        if let Some(undo) = undo {
            previous_state.set_undoer(undo);
        }
        TextEdit::store_state(ui.ctx(), id, previous_state);
        ui.ctx().request_repaint();
    } else {
        // A successfully accepted full edit, including an explicit
        // replacement with the same value, clears an earlier refusal.
        if response.changed() {
            *refused = None;
        }
        *value = buffer.value;
    }
    if let Some(reason) = refused {
        ui.label(reason.message_at(limit));
    }
    response
}

fn select<T: Copy + PartialEq>(ui: &mut Ui, id: &str, value: &mut T, all: &[T], label: impl Fn(T) -> &'static str) {
    ComboBox::from_id_salt(id).width((ui.available_width() - 4.0).max(60.0)).selected_text(label(*value)).show_ui(
        ui,
        |ui| {
            for &v in all {
                ui.selectable_value(value, v, label(v));
            }
        },
    );
}

impl MeasurementState {
    pub(super) fn show(&mut self, ui: &mut Ui, candidate: usize) {
        #[cfg(test)]
        {
            self.hits = Hits::default();
        }
        if self.spectral_open {
            let back = ui.button("Back to Measurement Lab");
            #[cfg(test)]
            {
                self.hits.spectral_back = Some(back.rect);
            }
            if back.clicked() {
                self.spectral_open = false;
            } else {
                self.spectra.show(ui);
                return;
            }
        }
        ui.strong("Measurement Lab");
        let open = ui.button("Spectral Pair Lab");
        #[cfg(test)]
        {
            self.hits.spectral_entry = Some(open.rect);
        }
        if open.clicked() {
            self.spectral_open = true;
            return;
        }
        ui.label("Enter user-declared object colorimetry (relative XYZ Yw=100 or CIELAB with the reported reference white). No camera or screen-pixel measurement. Numerical comparison only; not calibration, spectrum recovery or pigment matching.");
        ui.label("The existing footer still applies the atlas candidate only, not a measurement.");
        let can_example = self.slots.iter().all(|s| s.draft == Draft::default() || s.draft.origin == Origin::Synthetic);
        let demo = ui.add_enabled(can_example, egui::Button::new("Load synthetic exercise"));
        #[cfg(test)]
        {
            self.hits.demo = Some(demo.rect);
        }
        if demo.clicked() {
            for i in 0..2 {
                let draft = Draft::example(i);
                let (record, error) = match draft.record() {
                    Ok(m) => (Some(m), None),
                    Err(e) => (None, Some(e)),
                };
                self.slots[i] = Slot { draft, record, error, ..Slot::default() };
            }
            self.active = 0;
            self.report = None;
        }
        if !can_example {
            ui.label("Synthetic exercise won't overwrite a user declaration. Clear a draft explicitly if desired.");
        }
        ui.horizontal_wrapped(|ui| {
            for i in 0..2 {
                let r = ui.selectable_value(&mut self.active, i, if i == 0 { "Sample A" } else { "Sample B" });
                #[cfg(test)]
                if i == 1 {
                    self.hits.b = Some(r.rect);
                }
            }
        });
        if self.report.is_some_and(|p| p.slot != self.active || p.index != candidate) {
            self.report = None;
        }
        let i = self.active;
        ui.push_id(("measurement slot",i),|ui|{
            if ui.button("Clear this draft/sample").clicked(){self.slots[i]=Slot::default();self.report=None;}
            let slot=&mut self.slots[i];
            let before=slot.draft.clone();
            let d=&mut slot.draft;
            ui.strong(d.origin.label());
            field(ui,"Sample label",&mut d.name,64);
            let fmt=d.format;
            ui.horizontal_wrapped(|ui|{
                let _xyz=ui.selectable_value(&mut d.format,Format::Xyz,"XYZ");
                #[cfg(test)]{self.hits.xyz_format=Some(_xyz.rect);}
                ui.selectable_value(&mut d.format,Format::Lab,"Lab");
            });
            // Changing numeric interpretation clears the field values; a
            // copied XYZ triple is never reinterpreted automatically as Lab.
            if d.format!=fmt{
                d.values=std::array::from_fn(|_|String::new());
                slot.numeric_refusals[..3].fill(None);
            }
            let names=match d.format{Format::Xyz=>["X (relative)","Y (relative)","Z (relative)"],Format::Lab=>["L*","a*","b*"]};
            for j in 0..3{
                let _r=numeric_field(ui,names[j],&mut d.values[j], &mut slot.numeric_refusals[j]);
                #[cfg(test)]{
                    self.hits.values[j]=Some(_r.rect);
                    if j==0{self.hits.first_value=Some(_r.rect);self.hits.first_value_id=Some(_r.id);}
                }
            }
            ui.separator();
            ui.label("Explicit white basis");
            ui.horizontal_wrapped(|ui|{
                ui.selectable_value(&mut d.basis,Some(Basis::AtlasC2),"Atlas C / 2°");
                let r=ui.selectable_value(&mut d.basis,Some(Basis::DeclaredWhite),"Declared white");
                #[cfg(test)]{self.hits.declared=Some(r.rect);}
            });
            match d.basis{
                Some(Basis::AtlasC2)=>{
                    let w=Condition::atlas_c2().white();
                    ui.label(format!("Unadapted renotation C / CIE 1931 2° white: Xn {:.9}, Yn 100, Zn {:.9}",w[0],w[2]));
                    ui.label("Use this basis only for values already reported under that condition.");
                }
                Some(Basis::DeclaredWhite)=>{
                    ui.label("Reported illuminant");select(ui,"illuminant",&mut d.illuminant,&Illuminant::ALL,Illuminant::label);
                    if d.illuminant==Illuminant::Other{field(ui,"Declared illuminant name / source",&mut d.other,64);}
                    ui.label("Reported observer");select(ui,"observer",&mut d.observer,&Observer::ALL,Observer::label);
                    let _x=numeric_field(ui,"Reported reference white Xn",&mut d.white[0],&mut slot.numeric_refusals[3]);
                    #[cfg(test)]{self.hits.white[0]=Some(_x.rect);}
                    ui.label("Yn = 100 (relative diffuser normalization)");
                    let _z=numeric_field(ui,"Reported reference white Zn",&mut d.white[1],&mut slot.numeric_refusals[4]);
                    #[cfg(test)]{self.hits.white[1]=Some(_z.rect);}
                    ui.label("No guessed white, CCT→SPD or relighting. A declared white basis is not silently assigned to atlas C/2.");
                }
                None=>{ui.label("Choose the white basis; no default colorimetric condition is assumed.");}
            }
            ui.separator();
            ui.label("Measurement protocol");
            ui.label("Geometry");select(ui,"geometry",&mut d.geometry,&Geometry::ALL,Geometry::label);
            ui.label("Backing");select(ui,"backing",&mut d.backing,&Backing::ALL,Backing::label);
            ui.label("UV");select(ui,"uv",&mut d.uv,&Uv::ALL,Uv::label);
            field(ui,"Setup ID (same instrument/reference, aperture, finish and protocol)",&mut d.setup,96);
            ui.label("Unreported protocol is allowed for numerical atlas target comparison, but not matched A/B. A setup ID is your declaration, not an instrument certification.");
            ui.checkbox(&mut d.confirmed,"Confirm opaque, nonfluorescent, non-emissive sample and diffuser-relative values (bounded pilot)");
            if *d!=before{
                slot.record=None;slot.error=None;self.report=None;
            }
            let active_refusal_count=if d.basis==Some(Basis::DeclaredWhite){5}else{3};
            let refused=slot.numeric_refusals[..active_refusal_count].iter().any(Option::is_some);
            if refused{
                ui.label("Correct the rejected numeric field before recording. Any recorded values below are the previous admitted sample.");
            }
            let record=ui.add_enabled(!refused,egui::Button::new("Record numeric values"));
            #[cfg(test)]{self.hits.record=Some(record.rect);}
            if record.clicked(){
                match d.record(){
                    Ok(m)=>{slot.record=Some(m);slot.error=None;}
                    Err(e)=>{slot.record=None;slot.error=Some(e);}
                }
                self.report=None;
            }
            if let Some(e)=slot.error{ui.label(e.message());}
            if let Some(m)=&slot.record{
                ui.label("Recorded locally in this study only.");
                ui.label(m.receipt());
                if ui.button("Copy recorded coordinates").clicked(){ui.ctx().copy_text(m.receipt());}
            }else{ui.label("No current admitted sample.");}
        });
        ui.separator();
        ui.strong("A/B difference — same declared condition only");
        match (&self.slots[0].record, &self.slots[1].record) {
            (Some(a), Some(b)) => match compare(a, b) {
                Ok(d) => {
                    ui.label(format!("{} → {}", a.name(), b.name()));
                    ui.label(d.receipt());
                    let toggle =
                        ui.checkbox(&mut self.hyab_open, menrva_core::tr("Optional HyAB large-difference metric"));
                    #[cfg(test)]
                    {
                        self.hits.hyab = Some(toggle.rect);
                    }
                    #[cfg(not(test))]
                    let _ = toggle;
                    let hyab = if self.hyab_open {
                        match compare_hyab(a, b) {
                            Ok(metric) => {
                                let text = metric.receipt();
                                ui.label(&text);
                                Some(text)
                            }
                            Err(e) => {
                                ui.label(e.message());
                                None
                            }
                        }
                    } else {
                        None
                    };
                    let supplement = self.uncertainty.show(ui, a, b);
                    let copy = ui.button("Copy same-condition A/B report");
                    #[cfg(test)]
                    {
                        self.hits.pair_copy = Some(copy.rect);
                    }
                    if copy.clicked() {
                        let mut receipt = format!("A: {}\n\nB: {}\n\n{}", a.receipt(), b.receipt(), d.receipt());
                        if let Some(hyab) = hyab {
                            receipt.push_str("\n\n");
                            receipt.push_str(&hyab);
                        }
                        if let Some(supplement) = supplement {
                            receipt.push_str("\n\n");
                            receipt.push_str(&supplement);
                        }
                        ui.ctx().copy_text(receipt);
                    }
                    self.y_uncertainty.show(ui, a, b);
                    self.repeatability.show(ui, a, b);
                }
                Err(e) => {
                    self.uncertainty.clear_pair();
                    self.y_uncertainty.clear_pair();
                    self.repeatability.clear_pair();
                    ui.label(e.message());
                }
            },
            _ => {
                self.uncertainty.clear_pair();
                self.y_uncertainty.clear_pair();
                self.repeatability.clear_pair();
                ui.label("Record both samples to compare. No stale draft values are used.");
            }
        }
        ui.separator();
        ui.strong("Unadapted C / 1931 atlas comparison");
        ui.label("The atlas reference is an estimated numerical target (or ideal neutral), not a measured modern card. Selected and nearest results include outside-sRGB references. Signed differences are target minus sample.");
        if let Some(m) = &self.slots[i].record {
            if let Some(c) = chips().get(candidate) {
                ui.label(format!("Selected atlas target: {}", notation(c)));
            }
            let can = m.condition().is_atlas_basis();
            let calc = ui.add_enabled(can, egui::Button::new("Compare atlas numerically"));
            #[cfg(test)]
            {
                self.hits.atlas = Some(calc.rect);
            }
            if calc.clicked() {
                let result = compare_reference(m, candidate)
                    .and_then(|selected| nearest_reference(m).map(|nearest| (selected, nearest)));
                self.report = Some(AtlasReport { slot: i, index: candidate, result });
            }
            if !can {
                ui.label(Error::AtlasCondition.message());
            }
            if let Some(r) = self.report {
                match r.result {
                    Ok((selected, nearest)) => {
                        for (title, hit) in
                            [("Selected exact source", selected), ("Nearest discrete source (all)", nearest)]
                        {
                            ui.label(title);
                            if let Some(chip) = chips().get(hit.reference.index) {
                                ui.horizontal(|ui| {
                                    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                                    ui.painter().rect_filled(rect, 3, srgb(of_hex(chip.rgb)));
                                    ui.label(format!(
                                        "{}; {}",
                                        notation(chip),
                                        if chip.in_gamut {
                                            "atlas display preview only"
                                        } else {
                                            "outside sRGB, clipped atlas preview"
                                        }
                                    ));
                                });
                            }
                            ui.label(atlas_text(hit));
                        }
                        if ui.button("Copy numerical atlas report").clicked() {
                            ui.ctx().copy_text(format!("Sample: {}\n\nSelected numerical target: {}\n\nNearest discrete numerical target: {}\nNo color applied or palette changed.",m.receipt(),atlas_text(selected),atlas_text(nearest)));
                        }
                    }
                    Err(e) => {
                        ui.label(e.message());
                    }
                }
            }
        } else {
            ui.label("Record the active sample before asking for a numerical atlas comparison.");
        }
    }
}
fn atlas_text(hit: AtlasMatch) -> String {
    let r = hit.reference;
    let name = chips().get(r.index).map(notation).unwrap_or_else(|| "unavailable".into());
    format!("{name} — historical C / 2°\n{}\n{}", r.coordinate_receipt(), hit.difference.receipt())
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect};
    use menrva_core::munsell::lookup_notation;
    fn pointer(p: Pos2, pressed: bool) -> Vec<Event> {
        vec![
            Event::PointerMoved(p),
            Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
        ]
    }
    #[test]
    fn measurement_decimal_underflow_is_not_explicit_zero_or_subnormal() {
        for token in ["1e-400", "-1e-400", "+.01E-399", "2e-324", "-2e-324", " 0.001e-400 "] {
            assert_eq!(token.trim().parse::<f64>().unwrap(), 0.);
            for error in [Error::Input, Error::White] {
                assert_eq!(number(token, error), Err(DraftError::Underflow), "{token}");
            }
        }
        for token in ["0", "+0.000", "-0", "-.000E-400", "0e999999", "-0.000E-999999", " 00.00e-9 "] {
            let parsed = token.trim().parse::<f64>().unwrap();
            assert_eq!(parsed, 0.);
            assert_eq!(number(token, Error::Input).unwrap().to_bits(), parsed.to_bits(), "{token}");
        }
        // Even very large exponent digits do not describe a nonzero
        // significand. Keep the standard parser's admission and sign.
        for token in ["0e99999999999999999999999999999999", "-0e-99999999999999999999999999999999"] {
            if let Ok(parsed) = token.parse::<f64>() {
                if parsed.is_finite() {
                    assert_eq!(parsed, 0.);
                    assert_eq!(number(token, Error::Input).unwrap().to_bits(), parsed.to_bits());
                }
            }
        }
        for (token, bits) in [("3e-324", 1), ("5e-324", 1), ("-5e-324", (1_u64 << 63) | 1), ("1e-323", 2)] {
            assert_eq!(number(token, Error::Input).unwrap().to_bits(), bits);
        }
        assert_eq!(number("5.2e1", Error::Input), Ok(52.));
        assert_eq!(number("1.000e-12", Error::Input), Ok(1e-12));
        for token in ["", "NaN", "inf", "1e999999", "1e", "0.0e+", "0x1", "1\n", "1_000"] {
            assert_eq!(number(token, Error::Input), Err(Error::Input.into()), "{token}");
        }
        assert_eq!(number(&"0".repeat(65), Error::White), Err(Error::White.into()));
    }

    #[test]
    fn native_measurement_ciellab_dark_conversion_and_precise_refusal() {
        use egui::{FullOutput, Key, OutputCommand, Shape};
        fn text_at(shape: &Shape, text: &str) -> Option<Pos2> {
            match shape {
                Shape::Text(t) if t.galley.text() == text => Some(t.pos + t.galley.size() / 2.),
                Shape::Vec(children) => children.iter().find_map(|s| text_at(s, text)),
                _ => None,
            }
        }
        let ctx = Context::default();
        let candidate = lookup_notation("5R 4/6").unwrap();
        let mut state = MeasurementState::default();
        state.slots[0].draft = Draft { values: ["0", "0", "0"].map(str::to_owned), ..Draft::example(0) };
        state.slots[1].draft = Draft::example(1);
        let other = state.slots[1].draft.record().unwrap();
        state.slots[1].record = Some(other.clone());
        let mut time = 0.;
        let mut frame = |s: &mut MeasurementState, events| {
            time += 1. / 60.;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 3200.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, candidate),
            );
            out.textures_delta.clear();
            out
        };
        let click = |s: &mut MeasurementState,
                     at: Pos2,
                     frame: &mut dyn FnMut(&mut MeasurementState, Vec<Event>) -> FullOutput| {
            frame(s, pointer(at, true));
            let out = frame(s, pointer(at, false));
            frame(s, vec![]);
            out
        };
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        let enter = |s: &mut MeasurementState,
                     at: Pos2,
                     token: &str,
                     frame: &mut dyn FnMut(&mut MeasurementState, Vec<Event>) -> FullOutput| {
            click(s, at, frame);
            frame(
                s,
                vec![
                    Event::Key {
                        key: Key::A,
                        physical_key: Some(Key::A),
                        pressed: true,
                        repeat: false,
                        modifiers: ctrl,
                    },
                    Event::Key {
                        key: Key::A,
                        physical_key: Some(Key::A),
                        pressed: false,
                        repeat: false,
                        modifiers: ctrl,
                    },
                    Event::Paste(token.to_owned()),
                ],
            );
            frame(s, vec![]);
        };
        let find = |out: &FullOutput, label| {
            out.shapes.iter().find_map(|p| text_at(&p.shape, label).filter(|at| p.clip_rect.contains(*at)))
        };
        let copy = |s: &mut MeasurementState,
                    frame: &mut dyn FnMut(&mut MeasurementState, Vec<Event>) -> FullOutput| {
            let out = frame(s, vec![]);
            let at = find(&out, "Copy recorded coordinates").unwrap();
            click(s, at, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|cmd| if let OutputCommand::CopyText(text) = cmd { Some(text) } else { None })
                .expect("actual Copy recorded coordinates action")
        };

        frame(&mut state, vec![]);
        frame(&mut state, vec![]);
        let at = state.hits.record.unwrap().center();
        click(&mut state, at, &mut frame);
        assert_eq!(state.slots[0].record.as_ref().unwrap().lab(), [0.; 3]);
        assert!(copy(&mut state, &mut frame).contains("xy: undefined (black)"));
        for (i, token) in ["1e-30", "1e-30", "-2e-30"].into_iter().enumerate() {
            let at = state.hits.values[i].unwrap().center();
            enter(&mut state, at, token, &mut frame);
        }
        let at = state.hits.record.unwrap().center();
        click(&mut state, at, &mut frame);
        let dark = state.slots[0].record.as_ref().unwrap();
        assert_eq!(dark.input(), Input::Lab([1e-30, 1e-30, -2e-30]));
        assert!(dark.xyz().iter().all(|v| *v > 0.));
        assert!(dark.lab()[0] > 0. && dark.lab()[1] > 0. && dark.lab()[2] < 0.);
        let receipt = dark.receipt();
        assert!(receipt.contains("1.107056460e-31") && !receipt.contains("xy: undefined (black)"));
        assert_eq!(copy(&mut state, &mut frame), receipt);

        // The decimal itself is representable and R94 admits it. The
        // inverse CIE toe's positive XYZ cannot be represented, so the
        // actual Record action now distinctly refuses instead of black.
        for (i, token) in ["5e-324", "0", "0"].into_iter().enumerate() {
            let at = state.hits.values[i].unwrap().center();
            enter(&mut state, at, token, &mut frame);
        }
        assert!(state.slots[0].numeric_refusals.iter().all(Option::is_none));
        let at = state.hits.record.unwrap().center();
        click(&mut state, at, &mut frame);
        assert_eq!(state.slots[0].error, Some(Error::Unrepresentable.into()));
        assert!(state.slots[0].record.is_none() && state.report.is_none());
        let out = frame(&mut state, vec![]);
        assert!(find(&out, Error::Unrepresentable.message()).is_some());
        assert!(find(&out, "Copy recorded coordinates").is_none());

        // Truly black L* does not admit a nonzero declared chroma, even
        // when it was formerly hidden inside absolute clipping tolerance.
        let at = state.hits.values[0].unwrap().center();
        enter(&mut state, at, "0", &mut frame);
        let at = state.hits.values[1].unwrap().center();
        enter(&mut state, at, "-1e-100", &mut frame);
        let at = state.hits.record.unwrap().center();
        click(&mut state, at, &mut frame);
        assert_eq!(state.slots[0].error, Some(Error::Input.into()));
        assert!(state.slots[0].record.is_none());
        let at = state.hits.values[1].unwrap().center();
        enter(&mut state, at, "0", &mut frame);
        let at = state.hits.record.unwrap().center();
        click(&mut state, at, &mut frame);
        assert_eq!(state.slots[0].record.as_ref().unwrap().xyz(), [0.; 3]);
        assert!(copy(&mut state, &mut frame).contains("xy: undefined (black)"));

        // Actual XYZ format selection clears the earlier draft. Original
        // tiny XYZ and same-white Lab remain numerically nonzero in Copy.
        let at = state.hits.xyz_format.unwrap().center();
        click(&mut state, at, &mut frame);
        assert_eq!(state.slots[0].draft.format, Format::Xyz);
        assert!(state.slots[0].draft.values.iter().all(String::is_empty));
        for (i, token) in ["1e-30", "2e-30", "3e-30"].into_iter().enumerate() {
            let at = state.hits.values[i].unwrap().center();
            enter(&mut state, at, token, &mut frame);
        }
        let at = state.hits.record.unwrap().center();
        click(&mut state, at, &mut frame);
        let dark = state.slots[0].record.as_ref().unwrap();
        assert_eq!(dark.input(), Input::Xyz([1e-30, 2e-30, 3e-30]));
        assert_eq!(dark.xyz(), [1e-30, 2e-30, 3e-30]);
        assert!(dark.lab()[0] > 0. && dark.lab()[1] < 0. && dark.lab()[2] < 0.);
        let receipt = dark.receipt();
        assert!(receipt.contains("CIELAB (same white): 1.806592593e-29"));
        assert!(receipt.contains("Relative XYZ (Yw=100): 1.000000000e-30 2.000000000e-30 3.000000000e-30"));
        assert_eq!(copy(&mut state, &mut frame), receipt);
        assert_eq!(state.slots[1].record.as_ref(), Some(&other));
        eprintln!("NATIVE MEASUREMENT DARK CIELAB RECORD AND COPY EXECUTED");
    }

    #[test]
    fn native_measurement_nonzero_decimal_underflow_refusal_and_explicit_zero() {
        use egui::{FullOutput, Key, OutputCommand, Shape};
        fn text_at(shape: &Shape, text: &str) -> Option<Pos2> {
            match shape {
                Shape::Text(t) if t.galley.text() == text => Some(t.pos + t.galley.size() / 2.),
                Shape::Vec(children) => children.iter().find_map(|s| text_at(s, text)),
                _ => None,
            }
        }
        let ctx = Context::default();
        let candidate = lookup_notation("5R 4/6").unwrap();
        let mut state = MeasurementState::default();
        state.slots[0].draft =
            Draft { format: Format::Xyz, values: ["1", "40", "20"].map(str::to_owned), ..Draft::example(0) };
        state.slots[1].draft = Draft::example(1);
        let b = state.slots[1].draft.record().unwrap();
        state.slots[1].record = Some(b.clone());
        let mut time = 0.;
        let mut frame = |s: &mut MeasurementState, events| {
            time += 1. / 60.;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 2250.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, candidate),
            );
            out.textures_delta.clear();
            out
        };
        let click = |s: &mut MeasurementState,
                     p: Pos2,
                     frame: &mut dyn FnMut(&mut MeasurementState, Vec<Event>) -> FullOutput| {
            frame(s, pointer(p, true));
            let out = frame(s, pointer(p, false));
            frame(s, vec![]);
            out
        };
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        let enter = |s: &mut MeasurementState,
                     at: Pos2,
                     token: &str,
                     frame: &mut dyn FnMut(&mut MeasurementState, Vec<Event>) -> FullOutput| {
            click(s, at, frame);
            frame(
                s,
                vec![
                    Event::Key {
                        key: Key::A,
                        physical_key: Some(Key::A),
                        pressed: true,
                        repeat: false,
                        modifiers: ctrl,
                    },
                    Event::Key {
                        key: Key::A,
                        physical_key: Some(Key::A),
                        pressed: false,
                        repeat: false,
                        modifiers: ctrl,
                    },
                    Event::Paste(token.to_owned()),
                ],
            );
            frame(s, vec![]);
        };
        let find = |out: &FullOutput, text| {
            out.shapes.iter().find_map(|p| text_at(&p.shape, text).filter(|at| p.clip_rect.contains(*at)))
        };
        frame(&mut state, vec![]);
        frame(&mut state, vec![]);
        let at = state.hits.record.unwrap().center();
        click(&mut state, at, &mut frame);
        assert_eq!(state.slots[0].record.as_ref().unwrap().input(), Input::Xyz([1., 40., 20.]));
        let at = state.hits.atlas.unwrap().center();
        click(&mut state, at, &mut frame);
        assert!(state.report.is_some());

        // Previously the raw nonzero X tokens admitted as zero; this is
        // a real Record through the bounded ordinary object-colour model.
        for token in ["1e-400", "-1e-400", "2e-324"] {
            let at = state.hits.first_value.unwrap().center();
            enter(&mut state, at, token, &mut frame);
            assert_eq!(state.slots[0].draft.values[0], token);
            assert!(state.slots[0].numeric_refusals[0].is_none());
            assert!(state.slots[0].record.is_none() && state.report.is_none());
            let at = state.hits.record.unwrap().center();
            click(&mut state, at, &mut frame);
            assert_eq!(state.slots[0].error, Some(DraftError::Underflow));
            assert!(state.slots[0].record.is_none() && state.report.is_none());
            let out = frame(&mut state, vec![]);
            assert!(find(&out, DraftError::Underflow.message()).is_some());
            assert!(find(&out, "Copy recorded coordinates").is_none());
            assert_eq!(state.slots[1].record.as_ref(), Some(&b));
        }

        // Genuine zero, including its sign and exponent, is still valid.
        // A representable subnormal also keeps its exact source bits;
        // derived XYZ/Lab arithmetic still has the model's usual precision.
        for (token, bits) in [("-0.000E-999999", 1_u64 << 63), ("0e999999", 0), ("5e-324", 1)] {
            let at = state.hits.first_value.unwrap().center();
            enter(&mut state, at, token, &mut frame);
            let at = state.hits.record.unwrap().center();
            click(&mut state, at, &mut frame);
            assert!(state.slots[0].error.is_none());
            let record = state.slots[0].record.as_ref().unwrap();
            let Input::Xyz(xyz) = record.input() else { panic!("XYZ owner changed") };
            assert_eq!(xyz[0].to_bits(), bits);
            assert_eq!(&xyz[1..], &[40., 20.]);
            let receipt = record.receipt();
            if bits == 1 {
                assert!(receipt.contains(&format!("Relative XYZ (Yw=100): {:.9e}", xyz[0])));
            }
            let out = frame(&mut state, vec![]);
            let at = find(&out, "Copy recorded coordinates").unwrap();
            let out = click(&mut state, at, &mut frame);
            assert!(
                out.platform_output.commands.iter().any(|cmd| matches!(cmd, OutputCommand::CopyText(t) if t==&receipt))
            );
            assert_eq!(state.slots[1].record.as_ref(), Some(&b));
        }
        // A declared white receives the same parser, then its stricter
        // unchanged domain bounds. Zero is explicit but not a valid white.
        let at = state.hits.declared.unwrap().center();
        click(&mut state, at, &mut frame);
        for (j, token) in ["96.42", "82.52"].into_iter().enumerate() {
            let at = state.hits.white[j].unwrap().center();
            enter(&mut state, at, token, &mut frame);
        }
        let at = state.hits.record.unwrap().center();
        click(&mut state, at, &mut frame);
        assert_eq!(state.slots[0].record.as_ref().unwrap().condition().white(), [96.42, 100., 82.52]);
        let at = state.hits.white[0].unwrap().center();
        enter(&mut state, at, "1e-400", &mut frame);
        let at = state.hits.record.unwrap().center();
        click(&mut state, at, &mut frame);
        assert_eq!(state.slots[0].error, Some(DraftError::Underflow));
        assert!(state.slots[0].record.is_none());
        let at = state.hits.white[0].unwrap().center();
        enter(&mut state, at, "0e-400", &mut frame);
        let at = state.hits.record.unwrap().center();
        click(&mut state, at, &mut frame);
        assert_eq!(state.slots[0].error, Some(Error::White.into()));
        assert!(state.slots[0].record.is_none());
        assert_eq!(state.slots[1].record.as_ref(), Some(&b));
        eprintln!("NATIVE MEASUREMENT DECIMAL UNDERFLOW REFUSAL EXECUTED");
    }

    #[test]
    fn native_measurement_optional_hyab_large_metric_copy_and_invalid_pair_removal() {
        use egui::OutputCommand;
        let ctx = Context::default();
        let candidate = lookup_notation("5R 4/6").unwrap();
        let mut s = MeasurementState::default();
        s.slots[0].draft = Draft { values: ["50", "0", "0"].map(str::to_owned), ..Draft::example(0) };
        s.slots[1].draft = Draft { values: ["62", "8", "6"].map(str::to_owned), ..Draft::example(1) };
        let frame = |s: &mut MeasurementState, events| {
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 2500.))),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, candidate),
            );
            out.textures_delta.clear();
            out
        };
        let click = |s: &mut MeasurementState, at| {
            let _ = frame(s, pointer(at, true));
            let out = frame(s, pointer(at, false));
            let _ = frame(s, vec![]);
            out
        };
        let copy = |s: &mut MeasurementState| {
            let at = s.hits.pair_copy.unwrap().center();
            click(s, at)
                .platform_output
                .commands
                .into_iter()
                .find_map(|c| match c {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .expect("actual A/B report copy")
        };
        fn visible(shape: &egui::Shape, text: &str) -> bool {
            match shape {
                egui::Shape::Text(t) => t.galley.text().contains(text),
                egui::Shape::Vec(children) => children.iter().any(|s| visible(s, text)),
                _ => false,
            }
        }
        let _ = frame(&mut s, vec![]);
        let at = s.hits.record.unwrap().center();
        let _ = click(&mut s, at);
        let at = s.hits.b.unwrap().center();
        let _ = click(&mut s, at);
        let at = s.hits.record.unwrap().center();
        let _ = click(&mut s, at);
        let a = s.slots[0].record.clone().unwrap();
        let b = s.slots[1].record.clone().unwrap();
        let standard = compare(&a, &b).unwrap();
        let expected_standard = format!("A: {}\n\nB: {}\n\n{}", a.receipt(), b.receipt(), standard.receipt());
        assert!(!s.hyab_open);
        assert_eq!(copy(&mut s), expected_standard);
        let at = s.hits.atlas.unwrap().center();
        let _ = click(&mut s, at);
        let atlas = s.report.unwrap();
        let at = s.hits.hyab.unwrap().center();
        let _ = click(&mut s, at);
        assert!(s.hyab_open);
        let metric = compare_hyab(&a, &b).unwrap();
        let out = frame(&mut s, vec![]);
        assert!(out.shapes.iter().any(|s| visible(&s.shape, "HyAB 22.000000")));
        assert_eq!(copy(&mut s), format!("{expected_standard}\n\n{}", metric.receipt()));
        assert_eq!(s.report, Some(atlas));
        let (selected, nearest) = atlas.result.unwrap();
        assert!(!atlas_text(selected).contains("HyAB") && !atlas_text(nearest).contains("HyAB"));

        // A different actual Record changes the optional metric without
        // affecting its own opt-in choice or reusing the old result.
        s.slots[1].draft.values = ["50", "18", "0"].map(str::to_owned);
        s.slots[1].record = None;
        s.report = None;
        let _ = frame(&mut s, vec![]);
        let at = s.hits.record.unwrap().center();
        let _ = click(&mut s, at);
        let c = s.slots[1].record.clone().unwrap();
        let other = compare_hyab(&a, &c).unwrap();
        assert!(standard.de76 < compare(&a, &c).unwrap().de76 && metric.distance() > other.distance());
        let out = frame(&mut s, vec![]);
        assert!(out.shapes.iter().any(|s| visible(&s.shape, "HyAB 18.000000")));
        assert!(copy(&mut s).contains(&other.receipt()));
        assert!(!copy(&mut s).contains(&metric.receipt()));
        let at = s.hits.hyab.unwrap().center();
        let _ = click(&mut s, at);
        assert!(!s.hyab_open);
        assert!(!copy(&mut s).contains("HyAB"));
        let at = s.hits.hyab.unwrap().center();
        let _ = click(&mut s, at);
        assert!(s.hyab_open);
        // Real re-recorded declared D50 versus original C/2 must refuse;
        // never show or copy a stale previously compatible HyAB.
        let at = s.hits.declared.unwrap().center();
        let _ = click(&mut s, at);
        s.slots[1].draft.white = ["96.42", "82.52"].map(str::to_owned);
        let _ = frame(&mut s, vec![]);
        let at = s.hits.record.unwrap().center();
        let _ = click(&mut s, at);
        let b = s.slots[1].record.as_ref().unwrap();
        assert_eq!(compare_hyab(&a, b), Err(Error::IncompatibleCondition));
        let out = frame(&mut s, vec![]);
        assert!(s.hits.hyab.is_none() && s.hits.pair_copy.is_none());
        assert!(!out.shapes.iter().any(|s| visible(&s.shape, "HyAB 18.000000")));
        assert_eq!(s.slots[0].record.as_ref(), Some(&a));
        eprintln!("NATIVE MEASUREMENT OPTIONAL HYAB COPY AND MATCHED CONDITION REFUSAL EXECUTED");
    }

    #[test]
    fn native_measurement_copy_same_condition_receipt_preserves_raw_and_rounded_sign() {
        use egui::OutputCommand;
        let ctx = Context::default();
        let candidate = lookup_notation("5R 4/6").unwrap();
        let mut s = MeasurementState::default();
        s.slots[0].draft = Draft { values: ["50", "20", "0"].map(str::to_owned), ..Draft::example(0) };
        s.slots[1].draft = Draft { values: ["50", "20", "-0.0000001"].map(str::to_owned), ..Draft::example(1) };
        let frame = |s: &mut MeasurementState, events| {
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 2100.))),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, candidate),
            );
            out.textures_delta.clear();
            out
        };
        let click = |s: &mut MeasurementState, p| {
            frame(s, pointer(p, true));
            let out = frame(s, pointer(p, false));
            frame(s, vec![]);
            out
        };
        fn find(s: &egui::Shape, label: &str) -> Option<Pos2> {
            match s {
                egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() / 2.),
                egui::Shape::Vec(ss) => ss.iter().find_map(|s| find(s, label)),
                _ => None,
            }
        }
        frame(&mut s, vec![]);
        frame(&mut s, vec![]);
        let at = s.hits.record.unwrap().center();
        click(&mut s, at);
        assert!(s.slots[0].record.is_some());
        let at = s.hits.b.unwrap().center();
        click(&mut s, at);
        let at = s.hits.record.unwrap().center();
        click(&mut s, at);
        let a = s.slots[0].record.as_ref().unwrap();
        let b = s.slots[1].record.as_ref().unwrap();
        let d = compare(a, b).unwrap();
        assert!(d.db < 0. && d.hue.unwrap() < 0.);
        assert_eq!(b.input(), Input::Lab([50., 20., -1e-7]));
        let single = b.receipt();
        assert!(
            single.contains("-0.000000100"),
            "individual 9-decimal coordinate retains a visible negative magnitude"
        );
        let expected = format!("A: {}\n\nB: {}\n\n{}", a.receipt(), single, d.receipt());
        assert!(expected.contains(&format!("Δb* {:+.6e}", d.db)));
        assert!(expected.contains(&format!("Δh_ab angle {:+.3e}°", d.hue.unwrap())));
        assert!(d.de00 > 0. && d.de00 < 0.0000005 && expected.contains(&format!("ΔE00 {:.6e}", d.de00)));
        assert!(d.de76 > 0. && d.de76 < 0.0000005 && expected.contains(&format!("ΔE76 {:.6e}", d.de76)));
        let out = frame(&mut s, vec![]);
        let at = out
            .shapes
            .iter()
            .find_map(|s| find(&s.shape, "Copy recorded coordinates").filter(|p| s.clip_rect.contains(*p)))
            .expect("actual Copy coordinates");
        let out = click(&mut s, at);
        assert!(out.platform_output.commands.iter().any(|cmd| matches!(cmd,OutputCommand::CopyText(t) if t==&single)));
        let out = frame(&mut s, vec![]);
        let at = out
            .shapes
            .iter()
            .find_map(|s| find(&s.shape, "Copy same-condition A/B report").filter(|p| s.clip_rect.contains(*p)))
            .expect("actual Copy comparison");
        let out = click(&mut s, at);
        assert!(
            out.platform_output.commands.iter().any(|cmd| matches!(cmd,OutputCommand::CopyText(t) if t==&expected))
        );
        assert_eq!(compare(s.slots[0].record.as_ref().unwrap(), s.slots[1].record.as_ref().unwrap()).unwrap(), d);
        // Actual declared small XYZ coordinates, not a fabricated formatter
        // receipt: re-record and use the real numerical clipboard action.
        s.slots[1].draft =
            Draft { format: Format::Xyz, values: ["1e-12", "2e-12", "3e-12"].map(str::to_owned), ..Draft::example(1) };
        s.slots[1].record = None;
        frame(&mut s, vec![]);
        let at = s.hits.record.unwrap().center();
        click(&mut s, at);
        let tiny = s.slots[1].record.as_ref().unwrap();
        assert_eq!(tiny.input(), Input::Xyz([1e-12, 2e-12, 3e-12]));
        let tiny_receipt = tiny.receipt();
        assert!(tiny_receipt.contains("Relative XYZ (Yw=100): 1.000000000e-12 2.000000000e-12 3.000000000e-12"));
        let out = frame(&mut s, vec![]);
        let at = out
            .shapes
            .iter()
            .find_map(|s| find(&s.shape, "Copy recorded coordinates").filter(|p| s.clip_rect.contains(*p)))
            .unwrap();
        let out = click(&mut s, at);
        assert!(
            out.platform_output.commands.iter().any(|cmd| matches!(cmd,OutputCommand::CopyText(t) if t==&tiny_receipt))
        );

        // Nearly identical original-C source with a tiny but nonzero
        // residual. Actual Compare atlas and Copy numerical report share
        // exactly the same formatted source coordinates and differences.
        let source = menrva_core::munsell::measurement::reference(candidate).unwrap();
        let mut xyz = source.xyz;
        xyz[0] += 1e-8;
        s.slots[1].draft.values = xyz.map(|v| v.to_string());
        s.slots[1].record = None;
        frame(&mut s, vec![]);
        let at = s.hits.record.unwrap().center();
        click(&mut s, at);
        let at = s.hits.atlas.unwrap().center();
        click(&mut s, at);
        let (selected, nearest) = s.report.unwrap().result.unwrap();
        assert_eq!(selected.reference, source);
        assert_eq!(nearest.reference, source);
        assert!(selected.difference.de00 > 0. && selected.difference.de00 < 0.0000005);
        let sample = s.slots[1].record.as_ref().unwrap();
        let expected_atlas = format!(
            "Sample: {}\n\nSelected numerical target: {}\n\nNearest discrete numerical target: {}\nNo color applied or palette changed.",
            sample.receipt(),
            atlas_text(selected),
            atlas_text(nearest)
        );
        assert!(expected_atlas.contains(&source.coordinate_receipt()));
        assert!(expected_atlas.contains(&format!("ΔE00 {:.6e}", selected.difference.de00)));
        let out = frame(&mut s, vec![]);
        let at = out
            .shapes
            .iter()
            .find_map(|s| find(&s.shape, "Copy numerical atlas report").filter(|p| s.clip_rect.contains(*p)))
            .unwrap();
        let out = click(&mut s, at);
        assert!(
            out.platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd,OutputCommand::CopyText(t) if t==&expected_atlas))
        );
        assert_eq!(s.slots[1].record.as_ref().unwrap().input(), Input::Xyz(xyz));
        assert_eq!(s.report.unwrap().result.unwrap(), (selected, nearest));
        eprintln!("NATIVE MEASUREMENT COPY SUBPRECISION NONZERO EXECUTED");
        eprintln!("NATIVE MEASUREMENT COPY EXACT CANONICAL ROUNDED ZERO RECEIPT EXECUTED");
    }

    #[test]
    fn native_measurement_complete_numeric_paste_preserves_prior_admission_and_selection() {
        use egui::{FullOutput, Key, Shape};
        fn has_text(shape: &Shape, words: &str) -> bool {
            match shape {
                Shape::Text(t) => t.galley.text() == words,
                Shape::Vec(children) => children.iter().any(|s| has_text(s, words)),
                _ => false,
            }
        }
        let ctx = Context::default();
        let candidate = lookup_notation("5R 4/6").unwrap();
        let mut s = MeasurementState::default();
        let mut time = 0.;
        let mut frame = |s: &mut MeasurementState, events| {
            time += 1. / 60.;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 2250.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, candidate),
            );
            out.textures_delta.clear();
            out
        };
        let click = |s: &mut MeasurementState,
                     p: Pos2,
                     frame: &mut dyn FnMut(&mut MeasurementState, Vec<Event>) -> FullOutput| {
            frame(s, pointer(p, true));
            frame(s, pointer(p, false));
            frame(s, vec![])
        };
        let key =
            |key, pressed, modifiers| Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers };
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        let select_all =
            |s: &mut MeasurementState, frame: &mut dyn FnMut(&mut MeasurementState, Vec<Event>) -> FullOutput| {
                frame(s, vec![key(Key::A, true, ctrl), key(Key::A, false, ctrl)]);
            };
        let paste = |s: &mut MeasurementState,
                     text: &str,
                     frame: &mut dyn FnMut(&mut MeasurementState, Vec<Event>) -> FullOutput| {
            frame(s, vec![Event::Paste(text.to_owned())])
        };
        frame(&mut s, vec![]);
        frame(&mut s, vec![]);
        let at = s.hits.demo.unwrap().center();
        click(&mut s, at, &mut frame);
        let at = s.hits.atlas.unwrap().center();
        click(&mut s, at, &mut frame);
        let before = s.slots[0].record.clone().unwrap();
        let b = s.slots[1].record.clone().unwrap();
        let difference = compare(&before, &b).unwrap();
        let report = s.report.unwrap();
        let original = s.slots[0].draft.values[0].clone();
        assert_eq!(original, "51");
        // The former char_limit(32) would have admitted a very different
        // valid prefix; the full token is 66 bytes and its exponent matters.
        let too_long = format!("51.{}e-9", "0".repeat(60));
        assert_eq!(too_long.len(), 66);
        assert_eq!(too_long[..32].parse::<f64>().unwrap(), 51.);
        assert!((too_long.parse::<f64>().unwrap() - 5.1e-8).abs() < 1e-20);
        let at = s.hits.first_value.unwrap().center();
        click(&mut s, at, &mut frame);
        select_all(&mut s, &mut frame);
        let id = s.hits.first_value_id.unwrap();
        let selected = TextEdit::load_state(&ctx, id).unwrap().cursor.char_range().unwrap();
        assert!(!selected.is_empty());
        let out = paste(&mut s, &too_long, &mut frame);
        let refusal = NumericRefusal::Length(66);
        assert_eq!(s.slots[0].numeric_refusals[0], Some(refusal));
        assert!(out.shapes.iter().any(|x| has_text(&x.shape, &refusal.message())));
        assert_eq!(TextEdit::load_state(&ctx, id).unwrap().cursor.char_range(), Some(selected));
        assert_eq!(s.slots[0].draft.values[0], original);
        assert_eq!(s.slots[0].record.as_ref(), Some(&before));
        assert_eq!(s.slots[1].record.as_ref(), Some(&b));
        assert_eq!(compare(s.slots[0].record.as_ref().unwrap(), &b).unwrap(), difference);
        assert_eq!(s.report, Some(report));
        let at = s.hits.record.unwrap().center();
        click(&mut s, at, &mut frame);
        assert_eq!(s.report, Some(report), "disabled Record must not publish a rejected value");
        assert_eq!(s.slots[0].record.as_ref(), Some(&before));

        // The limit is bytes, not scalar characters. Also reject an entire
        // raw line-break paste before native normalization can hide it.
        let at = s.hits.first_value.unwrap().center();
        click(&mut s, at, &mut frame);
        select_all(&mut s, &mut frame);
        paste(&mut s, &"é".repeat(33), &mut frame);
        assert_eq!(s.slots[0].numeric_refusals[0], Some(NumericRefusal::Length(66)));
        paste(&mut s, "52\n", &mut frame);
        assert_eq!(s.slots[0].numeric_refusals[0], Some(NumericRefusal::Control));
        assert_eq!(s.slots[0].draft.values[0], original);
        assert_eq!(s.report, Some(report));

        // Exact 64-byte scientific notation is admissible, not a 32-byte
        // prefix; a successful edit invalidates the prior record as before.
        let valid = format!("5.2{}e1", "0".repeat(59));
        assert_eq!(valid.len(), NUMERIC_BYTES);
        assert_eq!(number(&valid, Error::Input), Ok(52.));
        paste(&mut s, &valid, &mut frame);
        assert_eq!(s.slots[0].draft.values[0], valid);
        assert_eq!(s.slots[0].numeric_refusals[0], None);
        assert!(s.slots[0].record.is_none() && s.report.is_none());
        let at = s.hits.record.unwrap().center();
        click(&mut s, at, &mut frame);
        assert_eq!(s.slots[0].record.as_ref().unwrap().input(), Input::Lab([52., 18., -24.]));
        let at = s.hits.atlas.unwrap().center();
        click(&mut s, at, &mut frame);
        let accepted = s.slots[0].record.clone().unwrap();
        let report = s.report.unwrap();

        // A short paste can still overflow a long token at an interior
        // caret. Do not delete/trim part of the existing token or commit it.
        let at = s.hits.first_value.unwrap().center();
        click(&mut s, at, &mut frame);
        for k in [Key::Home, Key::ArrowRight, Key::ArrowRight] {
            frame(&mut s, vec![key(k, true, Modifiers::NONE), key(k, false, Modifiers::NONE)]);
        }
        let caret = TextEdit::load_state(&ctx, id).unwrap().cursor.char_range().unwrap();
        assert!(caret.is_empty() && caret.primary.index.0 > 0 && caret.primary.index.0 < valid.len());
        paste(&mut s, "1", &mut frame);
        assert_eq!(TextEdit::load_state(&ctx, id).unwrap().cursor.char_range(), Some(caret));
        assert_eq!(s.slots[0].draft.values[0], valid);
        assert_eq!(s.slots[0].numeric_refusals[0], Some(NumericRefusal::Length(65)));
        assert_eq!(s.slots[0].record.as_ref(), Some(&accepted));
        assert_eq!(s.report, Some(report));
        // An explicit full replacement with identical accepted text can
        // clear the warning without inventing a new measurement or report.
        select_all(&mut s, &mut frame);
        paste(&mut s, &valid, &mut frame);
        assert_eq!(s.slots[0].numeric_refusals[0], None);
        assert_eq!(s.slots[0].record.as_ref(), Some(&accepted));
        assert_eq!(s.report, Some(report));
        // A selected interior character, unlike an insertion, frees one
        // byte: replacing it at the exact limit must admit the full token.
        for (k, mods) in [
            (Key::Home, Modifiers::NONE),
            (Key::ArrowRight, Modifiers::NONE),
            (Key::ArrowRight, Modifiers::NONE),
            (Key::ArrowRight, Modifiers::SHIFT),
        ] {
            frame(&mut s, vec![key(k, true, mods), key(k, false, mods)]);
        }
        paste(&mut s, "3", &mut frame);
        let changed = valid.replacen("5.2", "5.3", 1);
        assert_eq!(s.slots[0].draft.values[0], changed);
        assert!(s.slots[0].numeric_refusals[0].is_none() && s.slots[0].record.is_none());
        let at = s.hits.record.unwrap().center();
        click(&mut s, at, &mut frame);
        assert_eq!(s.slots[0].record.as_ref().unwrap().input(), Input::Lab([53., 18., -24.]));

        // The same exact native field admission applies independently to
        // each reported white number, not just to L*, a*, b*/X/Y/Z.
        let at = s.hits.declared.unwrap().center();
        click(&mut s, at, &mut frame);
        for (j, text) in ["9.647e1", "8.251e1"].into_iter().enumerate() {
            let at = s.hits.white[j].unwrap().center();
            click(&mut s, at, &mut frame);
            select_all(&mut s, &mut frame);
            paste(&mut s, text, &mut frame);
        }
        let at = s.hits.record.unwrap().center();
        click(&mut s, at, &mut frame);
        let white_sample = s.slots[0].record.clone().unwrap();
        assert_eq!(white_sample.condition().white(), [96.47, 100., 82.51]);
        for j in 0..2 {
            let at = s.hits.white[j].unwrap().center();
            click(&mut s, at, &mut frame);
            select_all(&mut s, &mut frame);
            paste(&mut s, &too_long, &mut frame);
            assert_eq!(s.slots[0].numeric_refusals[3 + j], Some(refusal));
            assert_eq!(s.slots[0].draft.white, ["9.647e1", "8.251e1"].map(str::to_owned));
            assert_eq!(s.slots[0].record.as_ref(), Some(&white_sample));
            assert_eq!(s.slots[1].record.as_ref(), Some(&b));
        }
        let at = s.hits.record.unwrap().center();
        click(&mut s, at, &mut frame);
        assert_eq!(s.slots[0].record.as_ref(), Some(&white_sample));
        assert_eq!(s.slots[0].numeric_refusals[3..], [Some(refusal); 2]);
    }
    #[test]
    fn munsell_native_spectral_pair_child_opens_and_returns_without_inventing_samples() {
        let ctx = Context::default();
        let candidate = lookup_notation("5R 4/6").unwrap();
        let mut s = MeasurementState::default();
        let frame = |s: &mut MeasurementState, events: Vec<Event>| {
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(430.0, 850.0))),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, candidate),
            );
            output.textures_delta.clear();
            output.shapes
        };
        fn heading(shape: &egui::Shape, words: &str) -> bool {
            match shape {
                egui::Shape::Text(t) => t.galley.text() == words,
                egui::Shape::Vec(children) => children.iter().any(|s| heading(s, words)),
                _ => false,
            }
        }
        frame(&mut s, vec![]);
        frame(&mut s, vec![]);
        let entry = s.hits.spectral_entry.unwrap().center();
        frame(&mut s, pointer(entry, true));
        frame(&mut s, pointer(entry, false));
        let shown = frame(&mut s, vec![]);
        assert!(s.spectral_open);
        assert!(shown.iter().any(|p| heading(&p.shape, "Spectral Pair Lab")));
        assert!(s.slots.iter().all(|slot| slot.record.is_none()));
        let back = s.hits.spectral_back.unwrap().center();
        frame(&mut s, pointer(back, true));
        frame(&mut s, pointer(back, false));
        let shown = frame(&mut s, vec![]);
        assert!(!s.spectral_open);
        assert!(shown.iter().any(|p| heading(&p.shape, "Measurement Lab")));
        assert!(s.slots.iter().all(|slot| slot.record.is_none()));
    }

    #[test]
    fn munsell_native_measurement_lab_actual_record_demo_buttons_stale_and_no_condition_guess() {
        let ctx = Context::default();
        let candidate = lookup_notation("7.5PB 1/38").unwrap();
        let mut s = MeasurementState::default();
        let frame = |s: &mut MeasurementState, events: Vec<Event>| {
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(540.0, 1870.0))),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, candidate),
            );
            output.textures_delta.clear();
        };
        let click = |s: &mut MeasurementState, p: Pos2| {
            frame(s, pointer(p, true));
            frame(s, pointer(p, false));
            frame(s, vec![]);
        };
        frame(&mut s, vec![]);
        frame(&mut s, vec![]);
        assert!(s.slots.iter().all(|v| v.record.is_none()));
        let p = s.hits.demo.unwrap().center();
        click(&mut s, p);
        let a = s.slots[0].record.as_ref().unwrap();
        let b = s.slots[1].record.as_ref().unwrap();
        assert_eq!(a.origin(), Origin::Synthetic);
        assert!(compare(a, b).is_ok());
        let p = s.hits.atlas.unwrap().center();
        click(&mut s, p);
        let (selected, nearest) = s.report.unwrap().result.unwrap();
        assert_eq!(selected.reference.index, candidate);
        assert_eq!(nearest.reference.index, 2121);
        assert!(!chips()[candidate].in_gamut);
        assert!(atlas_text(selected).contains("historical C / 2°"));
        // Actual white basis button invalidates A rather than reusing values.
        let p = s.hits.declared.unwrap().center();
        click(&mut s, p);
        assert!(s.slots[0].record.is_none() && s.slots[1].record.is_some() && s.report.is_none());
        let p = s.hits.record.unwrap().center();
        click(&mut s, p);
        assert_eq!(s.slots[0].error, Some(Error::White.into()));
        // Synthetic B remains independently preserved and reachable.
        let p = s.hits.b.unwrap().center();
        click(&mut s, p);
        assert_eq!(s.active, 1);
        assert_eq!(s.slots[1].record.as_ref().unwrap().origin(), Origin::Synthetic);
        // Fixture of a user-declared entry (not a claim of actual measurement);
        // actual Record button uses the same strict parser and typed core.
        s.slots[1].draft = Draft { name: "Test declaration".into(), origin: Origin::Declared, ..Draft::example(1) };
        s.slots[1].record = None;
        frame(&mut s, vec![]);
        let p = s.hits.record.unwrap().center();
        click(&mut s, p);
        let r = s.slots[1].record.as_ref().unwrap();
        assert_eq!(r.origin(), Origin::Declared);
        assert!(r.receipt().contains("not independently verified"));
        // Actual TextEdit receives hostile input; immediately invalidates
        // the admitted record; actual Record click refuses NaN.
        let p = s.hits.first_value.unwrap().center();
        click(&mut s, p);
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        frame(
            &mut s,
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
                Event::Text("NaN".into()),
            ],
        );
        assert_eq!(s.slots[1].draft.values[0], "NaN");
        assert!(s.slots[1].record.is_none() && s.report.is_none());
        let p = s.hits.record.unwrap().center();
        click(&mut s, p);
        assert_eq!(s.slots[1].error, Some(Error::Input.into()));
    }
}
