//! Native, local, read-only measurement study. User-declared numerical
//! values are not captured from the canvas or a camera. No color commit,
//! palette, profile, adaptation, pigment or sensor owner is modified.
mod spectra;

use crate::colours::{of_hex, srgb};
use egui::{ComboBox, Sense, TextEdit, Ui, vec2};
use menrva_core::munsell::{
    chips,
    measurement::{
        AtlasMatch, Backing, Basis, Condition, Error, Geometry, Illuminant, Input, Measurement, Method, Observer,
        Origin, Uv, compare, compare_reference, nearest_reference,
    },
    notation,
};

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
fn number(s: &str, error: Error) -> Result<f64, Error> {
    if s.len() > 64 || s.chars().any(char::is_control) {
        return Err(error);
    }
    let v = s.trim().parse::<f64>().map_err(|_| error)?;
    if v.is_finite() { Ok(v) } else { Err(error) }
}
impl Draft {
    fn condition(&self) -> Result<Condition, Error> {
        match self.basis {
            None => Err(Error::White),
            Some(Basis::AtlasC2) => Ok(Condition::atlas_c2()),
            Some(Basis::DeclaredWhite) => Condition::declared(
                self.illuminant,
                self.observer,
                number(&self.white[0], Error::White)?,
                number(&self.white[1], Error::White)?,
                if self.illuminant == Illuminant::Other { &self.other } else { "" },
            ),
        }
    }
    fn record(&self) -> Result<Measurement, Error> {
        let [a, b, c] = [
            number(&self.values[0], Error::Input)?,
            number(&self.values[1], Error::Input)?,
            number(&self.values[2], Error::Input)?,
        ];
        let input = match self.format {
            Format::Xyz => Input::Xyz([a, b, c]),
            Format::Lab => Input::Lab([a, b, c]),
        };
        Measurement::new(
            &self.name,
            self.condition()?,
            Method::new(self.geometry, self.backing, self.uv, &self.setup)?,
            input,
            self.origin,
            self.confirmed,
        )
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
    error: Option<Error>,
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
    spectral_open: bool,
    spectra: spectra::SpectralState,
    #[cfg(test)]
    hits: Hits,
}
#[cfg(test)]
#[derive(Default)]
struct Hits {
    demo: Option<egui::Rect>,
    atlas: Option<egui::Rect>,
    first_value: Option<egui::Rect>,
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
                self.slots[i] = Slot { draft, record, error };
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
                ui.selectable_value(&mut d.format,Format::Xyz,"XYZ");
                ui.selectable_value(&mut d.format,Format::Lab,"Lab");
            });
            // Changing numeric interpretation clears the field values; a
            // copied XYZ triple is never reinterpreted automatically as Lab.
            if d.format!=fmt{d.values=std::array::from_fn(|_|String::new());}
            let names=match d.format{Format::Xyz=>["X (relative)","Y (relative)","Z (relative)"],Format::Lab=>["L*","a*","b*"]};
            for j in 0..3{
                let r=field(ui,names[j],&mut d.values[j],32);
                #[cfg(test)]if j==0{self.hits.first_value=Some(r.rect);}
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
                    field(ui,"Reported reference white Xn",&mut d.white[0],32);
                    ui.label("Yn = 100 (relative diffuser normalization)");
                    field(ui,"Reported reference white Zn",&mut d.white[1],32);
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
            let record=ui.button("Record numeric values");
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
                    if ui.button("Copy same-condition A/B report").clicked() {
                        ui.ctx().copy_text(format!("A: {}\n\nB: {}\n\n{}", a.receipt(), b.receipt(), d.receipt()));
                    }
                }
                Err(e) => {
                    ui.label(e.message());
                }
            },
            _ => {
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
    let raw = r.raw_y_mgo.map_or("n/a (ideal neutral)".into(), |v| format!("{v:.7}"));
    format!(
        "{name} — historical C / 2°\nRaw MgO Y% {raw}; normalized relative XYZ {:.9} {:.9} {:.9}\nUnadapted Lab {:.9} {:.9} {:.9}\n{}",
        r.xyz[0],
        r.xyz[1],
        r.xyz[2],
        r.lab[0],
        r.lab[1],
        r.lab[2],
        hit.difference.receipt()
    )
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
        assert!(expected.contains("Δb* +0.000000") && expected.contains("Δh_ab angle +0.000°"));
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
        eprintln!("NATIVE MEASUREMENT COPY EXACT CANONICAL ROUNDED ZERO RECEIPT EXECUTED");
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
        assert_eq!(s.slots[0].error, Some(Error::White));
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
        assert_eq!(s.slots[1].error, Some(Error::Input));
    }
}
