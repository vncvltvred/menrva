//! Local Spectral Pair study inside Measurements; no document/brush,
//! palette, external fetch, or inferred spectrum. Each successful explicit
//! import replaces only that admitted typed slot. Failure leaves the old
//! source and report attached to their exact prior receipts.

#[cfg(test)]
use egui::RawInput;
use egui::{Color32, ComboBox, Pos2, Rect, Sense, Stroke, TextEdit, Ui, pos2, vec2};
use menrva_core::munsell::{
    measurement::{Backing, Geometry, Method, Origin, Uv},
    spectral::{
        Error, Illuminant, N, Observer, Official, PairResult, Reflectance, SpectralAppearanceError,
        SpectralAppearancePair, compare_appearance, compare_pair, read_file,
    },
};
use menrva_core::tr;
use menrva_core::viewing_conditions::{Surround, ViewingConditions};
use std::path::{Path, PathBuf};
mod mismatch;
mod resolution;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Slot {
    #[default]
    A,
    B,
    ReferenceLight,
    AlternateLight,
    ReferenceObserver,
    AlternateObserver,
}
impl Slot {
    const ALL: [Self; 6] = [
        Self::A,
        Self::B,
        Self::ReferenceLight,
        Self::AlternateLight,
        Self::ReferenceObserver,
        Self::AlternateObserver,
    ];
    // The drafts and notices use six slots. Each admitted source type has
    // its own two slots, in the same reference/alternate (or A/B) order.
    fn field<T>(self, [a, b, light, alt_light, observer, alt_observer]: [T; 6]) -> T {
        match self {
            Self::A => a,
            Self::B => b,
            Self::ReferenceLight => light,
            Self::AlternateLight => alt_light,
            Self::ReferenceObserver => observer,
            Self::AlternateObserver => alt_observer,
        }
    }
    fn in_pair<T>(self, [first, second]: [T; 2]) -> T {
        match self {
            Self::A | Self::ReferenceLight | Self::ReferenceObserver => first,
            Self::B | Self::AlternateLight | Self::AlternateObserver => second,
        }
    }
    fn index(self) -> usize {
        self.field([0, 1, 2, 3, 4, 5])
    }
    fn label(self) -> &'static str {
        match self {
            Self::A => "A reflectance",
            Self::B => "B reflectance",
            Self::ReferenceLight => "Reference SPD",
            Self::AlternateLight => "Alternate SPD",
            Self::ReferenceObserver => "Reference observer",
            Self::AlternateObserver => "Alternate observer",
        }
    }
    fn reflectance(self) -> bool {
        matches!(self, Self::A | Self::B)
    }
    fn help(self) -> &'static str {
        match self {
            Self::A | Self::B => "Header: wavelength_nm,reflectance_fraction OR wavelength_nm,reflectance_percent",
            Self::ReferenceLight | Self::AlternateLight => {
                "Header: wavelength_nm,relative_spd (nonnegative relative power)"
            }
            Self::ReferenceObserver | Self::AlternateObserver => {
                "Header: wavelength_nm,x_bar,y_bar,z_bar (nonnegative matching functions; not a CIE observer by name alone)"
            }
        }
    }
}
// Scope confirmation is a declaration about a specific source snapshot,
// not a reusable checkbox privilege. Only the two passive-reflectance
// slots keep a bounded snapshot (at most the core's 128 KiB per slot).
struct ConfirmedSource {
    path: PathBuf,
    bytes: Box<[u8]>,
    method: Method,
    origin: Origin,
}
struct Draft {
    path: String,
    selected_path: Option<PathBuf>,
    name: String,
    auto_name: Option<String>,
    geometry: Geometry,
    backing: Backing,
    uv: Uv,
    setup: String,
    setup_refusal: Option<super::SetupRefusal>,
    confirmation: Option<ConfirmedSource>,
    origin: Origin,
}
impl Default for Draft {
    fn default() -> Self {
        Self {
            path: String::new(),
            selected_path: None,
            name: String::new(),
            auto_name: None,
            geometry: Geometry::Unknown,
            backing: Backing::Unknown,
            uv: Uv::Unknown,
            setup: String::new(),
            setup_refusal: None,
            confirmation: None,
            origin: Origin::Declared,
        }
    }
}
impl Draft {
    fn path(&self) -> PathBuf {
        self.selected_path.clone().unwrap_or_else(|| PathBuf::from(&self.path))
    }
    fn refresh_automatic_name(&mut self, path: &Path) {
        // Only a label we supplied (or an empty label) follows the file.
        // Explicitly authored labels are not replaced, even if a new
        // file has the same basename or the old label resembles one.
        if self.name.trim().is_empty() || self.auto_name.as_deref() == Some(self.name.as_str()) {
            self.name =
                path.file_name().map(|name| name.to_string_lossy().chars().take(64).collect()).unwrap_or_default();
            self.auto_name = (!self.name.is_empty()).then(|| self.name.clone());
        } else {
            self.auto_name = None;
        }
    }
    fn accept_choice(&mut self, choice: Option<(PathBuf, String)>) -> bool {
        let Some((path, _name)) = choice else {
            return false; // Cancel leaves every draft/source owner intact.
        };
        if self.path() != path {
            self.confirmation = None;
        }
        self.path = path.to_string_lossy().into_owned();
        self.refresh_automatic_name(&path);
        self.selected_path = Some(path);
        true
    }
    fn manual_path_changed(&mut self) {
        // The native PathBuf from a picker may not round-trip through
        // a lossy display path; an actual manual edit starts a new owner.
        self.selected_path = None;
        self.confirmation = None;
        let path = self.path();
        self.refresh_automatic_name(&path);
    }
    fn edit_setup(&mut self, ui: &mut Ui) -> egui::Response {
        let response = super::setup_field(
            ui,
            tr("Same specific instrument/setup, reference, aperture and finish ID"),
            &mut self.setup,
            &mut self.setup_refusal,
        );
        if response.changed() || self.setup_refusal.is_some() {
            self.confirmation = None;
        }
        response
    }
    fn method(&self) -> Result<Method, String> {
        use super::CompleteEditPolicy;
        if let Some(reason) = self.setup_refusal {
            return Err(super::SetupPolicy.message(reason));
        }
        Method::new(self.geometry, self.backing, self.uv, &self.setup).map_err(|e| e.message().to_owned())
    }
    fn confirm_source(&mut self) -> Result<(), String> {
        self.confirmation = None;
        let path = self.path();
        let method = self.method()?;
        let bytes = read_file(&path).map_err(|e| e.message().to_owned())?;
        self.confirmation =
            Some(ConfirmedSource { path, bytes: bytes.into_boxed_slice(), method, origin: self.origin });
        Ok(())
    }
    fn confirmed_reflectance(&mut self) -> Result<(Vec<u8>, Method), String> {
        let stale = || {
            tr("Reflectance path, declared protocol or file bytes changed. Confirm the current source before importing; the prior admitted source is unchanged.").to_owned()
        };
        if self.confirmation.is_none() {
            return Err(tr("Confirm the current reflectance source and declared protocol before importing.").to_owned());
        }
        let path = self.path();
        let method = match self.method() {
            Ok(method) => method,
            Err(e) => {
                self.confirmation = None;
                return Err(e);
            }
        };
        if !self
            .confirmation
            .as_ref()
            .is_some_and(|scope| scope.path == path && scope.method == method && scope.origin == self.origin)
        {
            self.confirmation = None;
            return Err(stale());
        }
        let bytes = match read_file(&path) {
            Ok(bytes) => bytes,
            Err(e) => {
                self.confirmation = None;
                return Err(e.message().to_owned());
            }
        };
        if !self.confirmation.as_ref().is_some_and(|scope| scope.bytes.as_ref() == bytes.as_slice()) {
            self.confirmation = None;
            return Err(stale());
        }
        // Return precisely these verified bytes to the typed CSV parser;
        // no second reopen between verification and admission.
        Ok((bytes, method))
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Results {
    reference: Result<PairResult, Error>,
    light: Option<Result<PairResult, Error>>,
    observer: Option<Result<PairResult, Error>>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct AppearanceResults {
    conditions: ViewingConditions,
    reference: Result<SpectralAppearancePair, SpectralAppearanceError>,
    light: Option<Result<SpectralAppearancePair, SpectralAppearanceError>>,
    observer: Option<Result<SpectralAppearancePair, SpectralAppearanceError>>,
}
#[derive(Default)]
pub(super) struct SpectralState {
    active: Slot,
    drafts: [Draft; 6],
    samples: [Option<Reflectance>; 2],
    lights: [Option<Illuminant>; 2],
    observers: [Option<Observer>; 2],
    notice: [Option<String>; 6],
    report: Option<Results>,
    appearance_conditions: ViewingConditions,
    appearance_report: Option<AppearanceResults>,
    resolution: resolution::ResolutionPanel,
    mismatch: mismatch::MismatchPanel,
    #[cfg(test)]
    hits: Hits,
}
#[cfg(test)]
#[derive(Default)]
struct Hits {
    slots: [Option<Rect>; 6],
    path: Option<Rect>,
    name: Option<Rect>,
    confirm: Option<Rect>,
    origin: [Option<Rect>; 2],
    import: Option<Rect>,
    copy: Option<Rect>,
    calculate: Option<Rect>,
    clear: Option<Rect>,
    appearance_calculate: Option<Rect>,
    appearance_copy: Option<Rect>,
    appearance_surround: [Option<Rect>; 3],
    appearance_values: [Option<Rect>; 2],
    appearance_discount: Option<Rect>,
    resolution_header: Option<Rect>,
    mismatch_header: Option<Rect>,
}

fn field(ui: &mut Ui, label: &str, text: &mut String, bound: usize) -> egui::Response {
    ui.label(label);
    ui.add(TextEdit::singleline(text).char_limit(bound).desired_width((ui.available_width() - 4.0).max(65.0)))
}
fn select<T: Copy + PartialEq>(ui: &mut Ui, id: &str, value: &mut T, all: &[T], label: impl Fn(T) -> &'static str) {
    ComboBox::from_id_salt(id).width((ui.available_width() - 4.0).max(65.0)).selected_text(label(*value)).show_ui(
        ui,
        |ui| {
            for &t in all {
                ui.selectable_value(value, t, label(t));
            }
        },
    );
}

impl SpectralState {
    fn import(&mut self, slot: Slot) -> Result<(), String> {
        let d = slot.field(self.drafts.each_mut());
        let err = |e: Error| e.message().to_owned();
        // Construct the entire newly admitted typed value before assigning.
        match slot {
            Slot::A | Slot::B => {
                let (bytes, method) = d.confirmed_reflectance()?;
                let value = Reflectance::from_csv(&d.name, &bytes, method, d.origin, true).map_err(err)?;
                *slot.in_pair(self.samples.each_mut()) = Some(value);
            }
            Slot::ReferenceLight | Slot::AlternateLight => {
                let bytes = read_file(&d.path()).map_err(err)?;
                let value = Illuminant::from_csv(&d.name, &bytes).map_err(err)?;
                *slot.in_pair(self.lights.each_mut()) = Some(value);
            }
            Slot::ReferenceObserver | Slot::AlternateObserver => {
                let bytes = read_file(&d.path()).map_err(err)?;
                let value = Observer::from_csv(&d.name, &bytes).map_err(err)?;
                *slot.in_pair(self.observers.each_mut()) = Some(value);
            }
        }
        self.report = None;
        self.appearance_report = None;
        self.resolution.source_changed(slot);
        self.mismatch.source_changed(slot);
        Ok(())
    }
    fn clear(&mut self, slot: Slot) {
        match slot {
            Slot::A | Slot::B => *slot.in_pair(self.samples.each_mut()) = None,
            Slot::ReferenceLight | Slot::AlternateLight => *slot.in_pair(self.lights.each_mut()) = None,
            Slot::ReferenceObserver | Slot::AlternateObserver => *slot.in_pair(self.observers.each_mut()) = None,
        }
        *slot.field(self.notice.each_mut()) = None;
        *slot.field(self.drafts.each_mut()) = Draft::default();
        self.report = None;
        self.appearance_report = None;
        self.resolution.source_changed(slot);
        self.mismatch.source_changed(slot);
    }
    fn source(&self, slot: Slot) -> Option<String> {
        match slot {
            Slot::A | Slot::B => Some(slot.in_pair(self.samples.each_ref()).as_ref()?.description()),
            Slot::ReferenceLight | Slot::AlternateLight => {
                let light = slot.in_pair(self.lights.each_ref()).as_ref()?;
                Some(format!(
                    "{}\nSPD diagram maximum (relative, 380–780 nm): {}", // i18n: literal — canonical calculation receipt.
                    light.receipt().description(),
                    illuminant_plot_max(light)
                ))
            }
            Slot::ReferenceObserver | Slot::AlternateObserver => {
                Some(slot.in_pair(self.observers.each_ref()).as_ref()?.receipt().description())
            }
        }
    }
    fn present(&self, slot: Slot) -> bool {
        match slot {
            Slot::A | Slot::B => slot.in_pair(self.samples.each_ref()).is_some(),
            Slot::ReferenceLight | Slot::AlternateLight => slot.in_pair(self.lights.each_ref()).is_some(),
            Slot::ReferenceObserver | Slot::AlternateObserver => slot.in_pair(self.observers.each_ref()).is_some(),
        }
    }
    fn calculate(&self) -> Option<Results> {
        let (a, b, l, o) = (
            self.samples[0].as_ref()?,
            self.samples[1].as_ref()?,
            self.lights[0].as_ref()?,
            self.observers[0].as_ref()?,
        );
        Some(Results {
            reference: compare_pair(a, b, l, o),
            light: self.lights[1].as_ref().map(|alt| compare_pair(a, b, alt, o)),
            observer: self.observers[1].as_ref().map(|alt| compare_pair(a, b, l, alt)),
        })
    }
    fn calculate_appearance(&self) -> Option<AppearanceResults> {
        let (a, b, l, o) = (
            self.samples[0].as_ref()?,
            self.samples[1].as_ref()?,
            self.lights[0].as_ref()?,
            self.observers[0].as_ref()?,
        );
        let conditions = self.appearance_conditions;
        Some(AppearanceResults {
            conditions,
            reference: compare_appearance(a, b, l, o, conditions),
            light: self.lights[1].as_ref().map(|alt| compare_appearance(a, b, alt, o, conditions)),
            observer: self.observers[1].as_ref().map(|alt| compare_appearance(a, b, l, alt, conditions)),
        })
    }
    fn appearance_receipt(&self, report: AppearanceResults) -> String {
        let p = report.conditions;
        let mut s = format!(
            "Spectral CAM16 — verified CIE 1931 2° only; actual sampled XYZ/white; hypothetical related-color model\nLA {} cd/m²; Yb {}; {:?} surround; full illuminant discount {}\nDeclared LA and Yb retain the exact stored numerical hypotheses, not measured precision.\n", // i18n: literal — canonical scientific receipt.
            p.adapting_luminance, p.background_luminance, p.surround, p.discount_illuminant
        );
        for slot in Slot::ALL {
            if let Some(r) = self.source(slot) {
                s.push_str(&format!("\n{}\n{}\n", slot.label(), r));
            }
        }
        let text = |r: Result<SpectralAppearancePair, SpectralAppearanceError>| match r {
            Ok(v) => v.receipt(),
            Err(e) => e.message().to_owned(),
        };
        s.push_str(&format!("\nReference: {}\n", text(report.reference)));
        if let Some(r) = report.light {
            s.push_str(&format!("\nAlternate SPD only: {}\n", text(r)));
        }
        if let Some(r) = report.observer {
            s.push_str(&format!("\nAlternate observer only: {}\n", text(r)));
        }
        s
    }
    fn appearance_controls(&mut self, ui: &mut Ui, ready: bool) {
        ui.separator();
        ui.strong("Spectral CAM16 appearance");
        ui.label("Use the actual sampled XYZ and normalized illuminant white, only with the exact verified CIE 1931 2° observer. CIE 1964 10° and generic functions keep their separate numerical results, not CAM16. No RGB relighting, screen calibration or individual vision prediction.");
        ui.label("Viewing conditions are declared hypotheses. A relative SPD supplies no adapting luminance in cd/m².");
        let prior = self.appearance_conditions;
        ui.horizontal_wrapped(|ui| {
            ui.label("LA (cd/m²)");
            let _la = ui.add(
                egui::DragValue::new(&mut self.appearance_conditions.adapting_luminance).range(1.0..=1000.0).speed(0.5),
            );
            ui.label("Yb (white Y=100)");
            let _yb = ui.add(
                egui::DragValue::new(&mut self.appearance_conditions.background_luminance)
                    .range(1.0..=100.0)
                    .speed(0.25),
            );
            #[cfg(test)]
            {
                self.hits.appearance_values = [Some(_la.rect), Some(_yb.rect)];
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (i, (surround, name)) in
                [(Surround::Average, "Average"), (Surround::Dim, "Dim"), (Surround::Dark, "Dark")]
                    .into_iter()
                    .enumerate()
            {
                let r = ui.selectable_value(&mut self.appearance_conditions.surround, surround, name);
                #[cfg(test)]
                {
                    self.hits.appearance_surround[i] = Some(r.rect);
                }
                #[cfg(not(test))]
                let _ = (i, r);
            }
        });
        let _discount =
            ui.checkbox(&mut self.appearance_conditions.discount_illuminant, "Full illuminant discount (D=1)");
        #[cfg(test)]
        {
            self.hits.appearance_discount = Some(_discount.rect);
        }
        if self.appearance_conditions != prior {
            self.appearance_report = None;
        }
        let calculate = ui.add_enabled(ready, egui::Button::new("Calculate spectral appearance"));
        #[cfg(test)]
        {
            self.hits.appearance_calculate = Some(calculate.rect);
        }
        if calculate.clicked() {
            self.appearance_report = self.calculate_appearance();
        }
        if let Some(report) = self.appearance_report {
            let result = |ui: &mut Ui, title: &str, r: Result<SpectralAppearancePair, SpectralAppearanceError>| {
                ui.strong(title);
                match r {
                    Ok(v) => {
                        ui.label(v.description());
                    }
                    Err(e) => {
                        ui.label(e.message());
                    }
                }
            };
            result(ui, "Reference spectral appearance", report.reference);
            if let Some(r) = report.light {
                result(ui, "Alternate SPD, same reference observer", r);
            }
            if let Some(r) = report.observer {
                result(ui, "Alternate observer, same reference SPD", r);
            }
            ui.label("Each valid pair shares its own actual white and viewing hypothesis. No cross-white Lab distance or universal match threshold is inferred.");
            let copy = ui.button("Copy spectral appearance receipt");
            #[cfg(test)]
            {
                self.hits.appearance_copy = Some(copy.rect);
            }
            if copy.clicked() {
                ui.ctx().copy_text(self.appearance_receipt(report));
            }
        }
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        #[cfg(test)]
        {
            self.hits = Hits::default();
        }
        ui.strong("Spectral Pair Lab");
        ui.label("User-supplied local numerical spectra only. Compare a passive surface pair beneath the same reference illuminant/functions, then change one spectral condition at a time. No built-in physical samples, no RGB-to-spectrum or pigment mixing, no current atlas relighting.");
        ui.label("Strict common 380–780 nm grid, every 5 nm (81 rows, one header). No gaps or resampling during import. Official CIE original table imports require exact separately published SHA256 and full source grid; generic matching functions remain user-declared even when named CIE.");
        ui.collapsing("Optional original CIE sources (local import only)",|ui|{
            ui.label("Official datasets are separately licensed CC BY-SA 4.0. These DOI links open source pages only on your explicit click; the app does not fetch tables or embed their data. Import the original file if its exact version matches the documented metadata digest.");
            for o in Official::ALL{ui.hyperlink_to(o.label(),format!("https://doi.org/{}",o.doi()));}
        });
        ui.horizontal_wrapped(|ui| {
            for slot in Slot::ALL {
                let text = format!("{} {}", if self.present(slot) { "✓" } else { "○" }, slot.label());
                let _r = ui.selectable_value(&mut self.active, slot, text);
                #[cfg(test)]
                {
                    *slot.field(self.hits.slots.each_mut()) = Some(_r.rect);
                }
            }
        });
        let slot = self.active;
        let i = slot.index();
        ui.push_id(("spectral import",i),|ui|{
            ui.strong(slot.label());ui.label(slot.help());
            let d = slot.field(self.drafts.each_mut());
            let status = slot.field(self.notice.each_mut());
            if ui.button(tr("Choose local CSV")).clicked() &&
                d.accept_choice(crate::files::pick_path(tr("Import local spectral CSV"))){
                *status=None;
            }
            let path=field(ui,tr("File path (local only)"),&mut d.path,4096);
            #[cfg(test)]{self.hits.path=Some(path.rect);}
            if path.changed(){
                d.manual_path_changed();*status=None;
            }
            let name=field(ui,tr("Source label"),&mut d.name,64);
            #[cfg(test)]{self.hits.name=Some(name.rect);}
            if name.changed(){
                d.auto_name=None;*status=None;
            }
            if slot.reflectance(){
                let old=(d.origin,d.geometry,d.backing,d.uv);
                ui.label(tr("Declare reflectance source"));
                ui.horizontal_wrapped(|ui|{
                    let _declared=ui.selectable_value(&mut d.origin,Origin::Declared,tr("Declared measured values"));
                    let _synthetic=ui.selectable_value(&mut d.origin,Origin::Synthetic,tr("Authored synthetic exercise"));
                    #[cfg(test)]{self.hits.origin=[Some(_declared.rect),Some(_synthetic.rect)];}
                });
                ui.label(tr("Reported geometry"));select(ui,"geometry",&mut d.geometry,&Geometry::ALL,Geometry::label);
                ui.label(tr("Backing"));select(ui,"backing",&mut d.backing,&Backing::ALL,Backing::label);
                ui.label(tr("UV"));select(ui,"uv",&mut d.uv,&Uv::ALL,Uv::label);
                let setup=d.edit_setup(ui);
                if old!=(d.origin,d.geometry,d.backing,d.uv) || setup.changed(){
                    d.confirmation=None;*status=None;
                }
                let mut confirmed=d.confirmation.is_some();
                let check=ui.add_enabled(d.setup_refusal.is_none(), egui::Checkbox::new(
                    &mut confirmed,tr("Confirm bounded opaque passive nonfluorescent, non-emissive reflectance")
                ));
                #[cfg(test)]{self.hits.confirm=Some(check.rect);}
                if check.changed(){
                    if confirmed {
                        *status=Some(match d.confirm_source(){
                            Ok(())=>tr("Scope confirmed for the exact selected file bytes and declared protocol. Import still validates the CSV.").into(),
                            Err(e)=>e,
                        });
                    }else{
                        d.confirmation=None;*status=None;
                    }
                    ui.ctx().request_repaint();
                }
                ui.label(tr("Changing the source path or declared protocol clears scope confirmation. Import rechecks the exact confirmed file bytes; changed bytes require new confirmation."));
            }
            ui.label("Editing the draft does not replace an admitted table. Import explicitly; a failed replacement preserves the old receipt.");
            let import=ui.add_enabled(d.setup_refusal.is_none(),egui::Button::new("Import / replace admitted CSV"));
            #[cfg(test)]{self.hits.import=Some(import.rect);}
            if import.clicked(){
                let notice=match self.import(slot){
                    Ok(())=>"Admitted replacement. Calculate the new pair explicitly.".into(),
                    Err(e)=>e,
                };
                *slot.field(self.notice.each_mut()) = Some(notice);
            }
            let clear=ui.button("Clear this source");
            #[cfg(test)]{self.hits.clear=Some(clear.rect);}
            if clear.clicked(){self.clear(slot);}
            if let Some(n) = slot.field(self.notice.each_ref()) { ui.label(n); }
        });
        ui.separator();
        ui.strong("Current admitted source (not the draft)");
        if let Some(r) = self.source(slot) {
            ui.label(r);
        } else {
            ui.label("No admitted source in this slot.");
        }
        self.plots(ui);
        let _resolution = ui.collapsing("Spectral grid sensitivity", |ui| {
            self.resolution.show(
                ui,
                &self.samples,
                self.lights.first().and_then(Option::as_ref),
                self.observers.first().and_then(Option::as_ref),
            );
        });
        #[cfg(test)]
        {
            self.hits.resolution_header = Some(_resolution.header_response.rect);
        }
        let [a, b] = &self.samples;
        let [reference, alternate] = &self.lights;
        let _mismatch = ui.collapsing("Paired illuminant mismatch attribution", |ui| {
            self.mismatch.show(
                ui,
                a.as_ref(),
                b.as_ref(),
                reference.as_ref(),
                alternate.as_ref(),
                self.observers.first().and_then(Option::as_ref),
            );
        });
        #[cfg(test)]
        {
            self.hits.mismatch_header = Some(_mismatch.header_response.rect);
        }
        ui.separator();
        ui.strong("Compare admitted spectral pair");
        ui.label("Reference calculation requires A, B, reference SPD and reference observer. Optional alternate SPD and observer are computed separately, changing only one factor. Normalizing the perfect diffuser to second channel 100 is sampled numerical colorimetry, not instrument calibration; generic functions cannot yield standardized CIE Lab/ΔE.");
        let ready = self.present(Slot::A)
            && self.present(Slot::B)
            && self.present(Slot::ReferenceLight)
            && self.present(Slot::ReferenceObserver);
        let r = ui.add_enabled(ready, egui::Button::new("Calculate admitted pair"));
        #[cfg(test)]
        {
            self.hits.calculate = Some(r.rect);
        }
        if r.clicked() {
            self.report = self.calculate();
        }
        if let Some(report) = self.report {
            ui.label("Only the unchanged admitted sources below enter this report.");
            let result = |ui: &mut Ui, title: &str, p: Result<PairResult, Error>| {
                ui.strong(title);
                match p {
                    Ok(v) => {
                        ui.label(v.description());
                    }
                    Err(e) => {
                        ui.label(e.message());
                    }
                }
            };
            result(ui, "Reference SPD and observer", report.reference);
            match report.light {
                Some(v) => result(ui, "Alternate SPD, same reference observer", v),
                None => {
                    ui.label("No alternate SPD admitted.");
                }
            }
            match report.observer {
                Some(v) => result(ui, "Alternate observer, same reference SPD", v),
                None => {
                    ui.label("No alternate observer admitted.");
                }
            }
            ui.label("Different functions or illuminants can yield different relative-white responses. Residual match and alternate mismatch are numeric, not a certification of exact metamerism, commercial tolerance, actual vision, or official metamerism index.");
            let copy = ui.button(tr("Copy spectral calculation receipt"));
            #[cfg(test)]
            {
                self.hits.copy = Some(copy.rect);
            }
            if copy.clicked() {
                let mut s = String::from(
                    "Spectral pair — equal 5 nm sampled sum, no extrapolation, no calibration or color commit\n",
                );
                for slot in Slot::ALL {
                    if let Some(r) = self.source(slot) {
                        s.push_str(&format!("\n{}\n{}\n", slot.label(), r));
                    }
                }
                let text = |r: Result<PairResult, Error>| match r {
                    Ok(v) => v.description(),
                    Err(e) => e.message().to_owned(),
                };
                s.push_str(&format!("\nReference: {}\n", text(report.reference)));
                if let Some(r) = report.light {
                    s.push_str(&format!("\nAlternate SPD only: {}\n", text(r)));
                }
                if let Some(r) = report.observer {
                    s.push_str(&format!("\nAlternate observer only: {}\n", text(r)));
                }
                ui.ctx().copy_text(s);
            }
        }
        self.appearance_controls(ui, ready);
    }
    fn illuminant_plots(&self, ui: &mut Ui) {
        if !self.lights.iter().any(Option::is_some) {
            return;
        }
        ui.label(tr("SPD shape diagrams only: 380–780 nm, each displayed with its own maximum as 1. Relative power, not absolute luminance."));
        // Use the same wavelength range and graph size in adjacent
        // rows. Perfectly coincident normalized spectra can no longer
        // hide each other or be identified by the label alone.
        for (i, light) in self.lights.iter().enumerate() {
            let Some(light) = light else { continue };
            let receipt = light.receipt();
            let role = if i == 0 { tr("Reference SPD") } else { tr("Alternate SPD") };
            let max = illuminant_plot_max(light);
            ui.strong(format!("{role} · {}", receipt.name()));
            ui.label(format!("SHA256 {}", receipt.sha256())); // i18n: literal — exact source digest.
            ui.label(format!("{} {max}", tr("Displayed 1 = relative SPD")));
            let rect = plot_rect(ui);
            plot(ui, rect, light.values(), max, colors(i));
        }
    }
    fn plots(&self, ui: &mut Ui) {
        if self.samples.iter().any(Option::is_some) {
            ui.label("Reflectance fractions: A amber, B cyan; horizontal 380 → 780 nm, vertical 0 → 1.");
            let rect = plot_rect(ui);
            for (i, s) in self.samples.iter().enumerate() {
                if let Some(s) = s {
                    plot(ui, rect, s.values(), 1.0, colors(i));
                }
            }
        }
        self.illuminant_plots(ui);
        for (i, o) in self.observers.iter().enumerate() {
            let Some(o) = o else { continue };
            ui.label(if i == 0 {
                "Reference matching functions: x red, y green, z blue; common display scale."
            } else {
                "Alternate matching functions: x red, y green, z blue; common display scale."
            });
            let rect = plot_rect(ui);
            let max = o.values().iter().flatten().copied().fold(0.0_f64, f64::max);
            // Project each admitted channel directly, without a scratch spectrum.
            let rows = o.values();
            plot_values(ui, rect, rows.iter().map(|row| row[0]), max, Color32::from_rgb(252, 115, 104));
            plot_values(ui, rect, rows.iter().map(|row| row[1]), max, Color32::from_rgb(121, 231, 141));
            plot_values(ui, rect, rows.iter().map(|row| row[2]), max, Color32::from_rgb(116, 161, 255));
        }
    }
}
fn illuminant_plot_max(light: &Illuminant) -> f64 {
    light.values().iter().copied().fold(0.0_f64, f64::max)
}
fn colors(i: usize) -> Color32 {
    if i == 0 { Color32::from_rgb(255, 200, 92) } else { Color32::from_rgb(93, 220, 243) }
}
fn plot_rect(ui: &mut Ui) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().max(80.0), 54.0), Sense::hover());
    ui.painter().rect_filled(r, 3, Color32::from_rgb(32, 37, 42));
    r.shrink(5.0)
}
fn plot(ui: &mut Ui, r: Rect, values: &[f64; N], max: f64, c: Color32) {
    plot_values(ui, r, values.iter().copied(), max, c);
}

#[cfg(test)]
thread_local! {
    static SPECTRAL_PLOT_POINTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn plot_values(ui: &mut Ui, r: Rect, values: impl ExactSizeIterator<Item = f64>, max: f64, c: Color32) {
    if !max.is_finite() || max <= 0.0 {
        return;
    }
    debug_assert_eq!(values.len(), N);
    let points: Vec<Pos2> = values
        .enumerate()
        .map(|(i, v)| {
            #[cfg(test)]
            SPECTRAL_PLOT_POINTS.with(|n| n.set(n.get() + 1));
            pos2(
                r.left() + r.width() * i as f32 / (N - 1) as f32,
                r.bottom() - r.height() * (v / max).clamp(0.0, 1.0) as f32,
            )
        })
        .collect();
    ui.painter().add(egui::Shape::line(points, Stroke::new(1.5, c)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton};
    use menrva_core::munsell::spectral::wavelengths;
    #[test]
    fn spectral_setup_refuses_truncated_protocol_and_recovers_on_complete_edit() {
        let ctx = Context::default();
        let mut draft = Draft { setup: "prior".into(), ..Default::default() };
        draft.confirmation = Some(ConfirmedSource {
            path: PathBuf::new(),
            bytes: Box::default(),
            method: draft.method().unwrap(),
            origin: draft.origin,
        });
        let frame = |draft: &mut Draft, events| {
            let mut output = ctx.clone().run_ui(RawInput { events, ..Default::default() }, |ui| {
                draft.edit_setup(ui).request_focus();
            });
            output.textures_delta.clear();
        };
        let replace = |draft: &mut Draft, token| {
            let key = |pressed| Event::Key {
                key: egui::Key::A,
                physical_key: Some(egui::Key::A),
                pressed,
                repeat: false,
                modifiers: Modifiers { command: true, ctrl: true, ..Modifiers::NONE },
            };
            frame(draft, vec![key(true), key(false), Event::Paste(token)]);
        };
        frame(&mut draft, vec![]);
        let limit = "é".repeat(96);
        for token in [format!("{limit}X"), "scope\nB".to_owned()] {
            replace(&mut draft, token);
            assert_eq!(draft.setup, "prior");
            assert!(draft.confirmation.is_none());
            assert!(draft.method().is_err());
        }
        replace(&mut draft, limit.clone());
        assert_eq!(draft.method().unwrap().setup(), limit);
        assert!(draft.confirmation.is_none());
    }

    fn pointer(p: Pos2, pressed: bool) -> Vec<Event> {
        vec![
            Event::PointerMoved(p),
            Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
        ]
    }
    fn csv_scalar(h: &str, v: [f64; N]) -> String {
        let mut t = format!("{h}\n");
        for (nm, x) in wavelengths().into_iter().zip(v) {
            t.push_str(&format!("{nm},{x}\n"));
        }
        t
    }
    fn csv_obs(v: [[f64; 3]; N]) -> String {
        let mut t = "wavelength_nm,x_bar,y_bar,z_bar\n".to_string();
        for (nm, [x, y, z]) in wavelengths().into_iter().zip(v) {
            t.push_str(&format!("{nm},{x},{y},{z}\n"))
        }
        t
    }
    #[test]
    fn native_spectral_observer_borrowed_channels_match_former_paths_and_exact_sources() {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let scratch = Scratch(std::env::temp_dir().join(format!("menrva-observer-plot-{}-{tick}", std::process::id())));
        std::fs::create_dir(&scratch.0).unwrap();
        // Original synthetic numerical functions, not measured or CIE tables.
        let a = std::array::from_fn(|i| [i as f64 / 64., (N - 1 - i) as f64 / 32., ((i * 7) % N) as f64 / 128.]);
        let b = std::array::from_fn(|i| [((i * 11) % N) as f64 / 32., i as f64 / 128., (N - 1 - i) as f64 / 64.]);
        let a_path = scratch.0.join("reference.csv");
        let b_path = scratch.0.join("alternate.csv");
        let bytes_a = csv_obs(a);
        let bytes_b = csv_obs(b);
        std::fs::write(&a_path, &bytes_a).unwrap();
        std::fs::write(&b_path, &bytes_b).unwrap();
        let mut state = SpectralState::default();
        for (slot, path) in [(Slot::ReferenceObserver, &a_path), (Slot::AlternateObserver, &b_path)] {
            state.drafts[slot.index()].path = path.to_string_lossy().into_owned();
            state.drafts[slot.index()].name = "Same synthetic source name".into();
            state.import(slot).unwrap();
        }
        assert_eq!(state.observers[0].as_ref().unwrap().values(), &a);
        assert_eq!(state.observers[1].as_ref().unwrap().values(), &b);
        let held = state.observers.clone();
        let held_ptr = state.observers[0].as_ref().unwrap().values().as_ptr();
        fn old_plot(ui: &mut Ui, r: Rect, values: &[f64; N], max: f64, c: Color32) {
            if !max.is_finite() || max <= 0. {
                return;
            }
            let points: Vec<Pos2> = values
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    pos2(
                        r.left() + r.width() * i as f32 / (N - 1) as f32,
                        r.bottom() - r.height() * (v / max).clamp(0., 1.) as f32,
                    )
                })
                .collect();
            ui.painter().add(egui::Shape::line(points, Stroke::new(1.5, c)));
        }
        let copied = std::cell::Cell::new(0usize);
        let old_observers = |s: &SpectralState, ui: &mut Ui| {
            for (i, o) in s.observers.iter().enumerate() {
                let Some(o) = o else { continue };
                ui.label(if i == 0 {
                    "Reference matching functions: x red, y green, z blue; common display scale."
                } else {
                    "Alternate matching functions: x red, y green, z blue; common display scale."
                });
                let r = plot_rect(ui);
                let max = o.values().iter().flatten().copied().fold(0.0_f64, f64::max);
                for (j, c) in [
                    Color32::from_rgb(252, 115, 104),
                    Color32::from_rgb(121, 231, 141),
                    Color32::from_rgb(116, 161, 255),
                ]
                .into_iter()
                .enumerate()
                {
                    // Literal previous intermediate channel array, count its actual copied values.
                    let vals = std::array::from_fn(|i| {
                        copied.set(copied.get() + 1);
                        o.values()[i][j]
                    });
                    old_plot(ui, r, &vals, max, c);
                }
            }
        };
        let former = Context::default();
        let current = Context::default();
        crate::look::install_fonts_now(&former);
        crate::look::install_fonts_now(&current);
        let mut time = 0.;
        fn paths<'a>(shape: &'a egui::Shape, into: &mut Vec<&'a egui::epaint::PathShape>) {
            match shape {
                egui::Shape::Path(p) if p.points.len() == N => into.push(p),
                egui::Shape::Vec(children) => children.iter().for_each(|s| paths(s, into)),
                _ => {}
            }
        }
        let mut pair = |s: &SpectralState, width: f32| {
            time += 1. / 60.;
            copied.set(0);
            SPECTRAL_PLOT_POINTS.with(|n| n.set(0));
            let raw = || RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 1000.))),
                time: Some(time),
                ..Default::default()
            };
            let mut aa = former.clone().run_ui(raw(), |ui| old_observers(s, ui));
            let mut bb = current.clone().run_ui(raw(), |ui| s.plots(ui));
            // This mesh comparison has no renderer to consume font texture updates.
            aa.textures_delta.clear();
            bb.textures_delta.clear();
            assert_eq!(aa.shapes, bb.shapes, "native chart backgrounds, labels and path shapes");
            let mut old_paths = Vec::new();
            let mut new_paths = Vec::new();
            for shape in &aa.shapes {
                paths(&shape.shape, &mut old_paths);
            }
            for shape in &bb.shapes {
                paths(&shape.shape, &mut new_paths);
            }
            let expected = s.observers.iter().filter(|o| o.is_some()).count() * 3;
            assert_eq!(old_paths.len(), expected);
            assert_eq!(new_paths.len(), expected);
            assert!(copied.get() >= expected * N);
            assert_eq!(
                SPECTRAL_PLOT_POINTS.with(|n| n.get()),
                copied.get(),
                "one actual coordinate conversion per borrowed sample, no channel scratch"
            );
            for (a, b) in old_paths.iter().zip(new_paths) {
                assert_eq!(a.stroke, b.stroke);
                for (a, b) in a.points.iter().zip(&b.points) {
                    assert_eq!((a.x.to_bits(), a.y.to_bits()), (b.x.to_bits(), b.y.to_bits()));
                }
            }
            let a_jobs = former.tessellate(aa.shapes, aa.pixels_per_point);
            let b_jobs = current.tessellate(bb.shapes, bb.pixels_per_point);
            assert!(!a_jobs.is_empty());
            assert_eq!(a_jobs.len(), b_jobs.len());
            for (a, b) in a_jobs.iter().zip(&b_jobs) {
                assert_eq!(a.clip_rect, b.clip_rect);
                let (egui::epaint::Primitive::Mesh(a), egui::epaint::Primitive::Mesh(b)) = (&a.primitive, &b.primitive)
                else {
                    panic!("actual spectral curve and text meshes");
                };
                assert_eq!(a.texture_id, b.texture_id);
                assert_eq!(a.indices, b.indices);
                assert_eq!(a.vertices, b.vertices);
            }
        };
        for width in [540., 320.5, 760.] {
            pair(&state, width);
            pair(&state, width);
        }
        assert_eq!(state.observers, held);
        assert_eq!(state.observers[0].as_ref().unwrap().values().as_ptr(), held_ptr);
        assert_eq!(std::fs::read_to_string(&a_path).unwrap(), bytes_a);
        assert_eq!(std::fs::read_to_string(&b_path).unwrap(), bytes_b);
        // Exact currently admitted replacement is drawn immediately even with the same name.
        let replacement = std::array::from_fn(|i| {
            [1. + (N - 1 - i) as f64 / 64., i as f64 / 32., 0.25 + ((i * 3) % N) as f64 / 128.]
        });
        std::fs::write(&b_path, csv_obs(replacement)).unwrap();
        state.import(Slot::AlternateObserver).unwrap();
        assert_eq!(state.observers[0], held[0]);
        assert_eq!(state.observers[1].as_ref().unwrap().values(), &replacement);
        assert_ne!(
            state.observers[1].as_ref().unwrap().receipt().sha256(),
            held[1].as_ref().unwrap().receipt().sha256()
        );
        pair(&state, 540.);
        state.clear(Slot::AlternateObserver);
        pair(&state, 540.);
        assert_eq!(state.observers[0], held[0]);
        assert!(state.observers[1].is_none());
    }

    fn resolution_frame(ctx: &Context, s: &mut SpectralState, events: Vec<Event>) -> Vec<egui::OutputCommand> {
        let mut o = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(540.0, 3600.0))),
                events,
                ..Default::default()
            },
            |ui| s.show(ui),
        );
        let drew = !o.shapes.is_empty();
        o.textures_delta.clear();
        assert!(drew);
        o.platform_output.commands
    }
    fn resolution_click(ctx: &Context, s: &mut SpectralState, p: Pos2) -> Vec<egui::OutputCommand> {
        resolution_frame(ctx, s, pointer(p, true));
        let o = resolution_frame(ctx, s, pointer(p, false));
        resolution_frame(ctx, s, vec![]);
        o
    }

    fn entry_viewing_inputs(ctx: &Context, s: &mut SpectralState, la: &str, yb: &str) {
        use egui::Key;
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        for (j, value) in [la, yb].into_iter().enumerate() {
            resolution_frame(ctx, s, vec![]);
            let at = s.hits.appearance_values[j].unwrap().center();
            resolution_click(ctx, s, at);
            // Actual f64 DragValue text-edit route, not the rounded
            // button label or a simulated setter. Commit with Enter.
            resolution_frame(
                ctx,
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
                    Event::Paste(value.to_owned()),
                ],
            );
            resolution_frame(
                ctx,
                s,
                vec![
                    Event::Key {
                        key: Key::Enter,
                        physical_key: Some(Key::Enter),
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                    Event::Key {
                        key: Key::Enter,
                        physical_key: Some(Key::Enter),
                        pressed: false,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
            resolution_frame(ctx, s, vec![]);
        }
        let p = s.appearance_conditions;
        assert_eq!(p.adapting_luminance.to_bits(), la.parse::<f64>().unwrap().to_bits());
        assert_eq!(p.background_luminance.to_bits(), yb.parse::<f64>().unwrap().to_bits());
    }
    fn assert_declared_viewing_line(line: &str, prefix: &str, p: ViewingConditions) {
        let tail = line.strip_prefix(prefix).unwrap();
        let (la, tail) = tail.split_once(" cd/m²; Yb ").unwrap();
        let (yb, tail) = tail.split_once("; ").unwrap();
        assert_eq!(la.parse::<f64>().unwrap().to_bits(), p.adapting_luminance.to_bits());
        assert_eq!(yb.parse::<f64>().unwrap().to_bits(), p.background_luminance.to_bits());
        assert_eq!(tail, format!("{:?} surround; full illuminant discount {}", p.surround, p.discount_illuminant));
    }
    fn native_copy_appearance(ctx: &Context, s: &mut SpectralState) -> String {
        let at = s.hits.appearance_copy.expect("actual spectral appearance Copy").center();
        resolution_click(ctx, s, at)
            .into_iter()
            .find_map(|command| match command {
                egui::OutputCommand::CopyText(text) => Some(text),
                _ => None,
            })
            .expect("actual spectral appearance clipboard command")
    }

    #[test]
    fn munsell_native_spectral_declared_viewing_input_copy_exact_even_on_observer_refusal() {
        let mut s = SpectralState::default();
        let method =
            Method::new(Geometry::FortyFive0, Backing::Opaque, Uv::Controlled, "Original numerical fixture").unwrap();
        // Real typed local-grid admission, intentionally NOT CIE. The
        // entire numerical receipt formerly collapsed the two different
        // valid hypotheses even though the appearance calculation refused.
        for (i, values) in [[0.3; N], [0.5; N]].into_iter().enumerate() {
            s.samples[i] = Some(
                Reflectance::from_csv(
                    ["Synthetic A", "Synthetic B"][i],
                    csv_scalar("wavelength_nm,reflectance_fraction", values).as_bytes(),
                    method.clone(),
                    Origin::Synthetic,
                    true,
                )
                .unwrap(),
            );
        }
        s.lights[0] = Some(
            Illuminant::from_csv("Synthetic light", csv_scalar("wavelength_nm,relative_spd", [1.; N]).as_bytes())
                .unwrap(),
        );
        s.observers[0] =
            Some(Observer::from_csv("Unverified functions", csv_obs([[1., 0.8, 0.6]; N]).as_bytes()).unwrap());
        assert!(s.observers[0].as_ref().unwrap().verified_cie().is_none());
        let ctx = Context::default();
        resolution_frame(&ctx, &mut s, vec![]);
        resolution_frame(&ctx, &mut s, vec![]);
        let at = s.hits.calculate.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let numeric = s.report.unwrap();
        assert!(numeric.reference.unwrap().cie.is_none());
        let at = s.hits.appearance_surround[1].unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let at = s.hits.appearance_discount.unwrap().center();
        resolution_click(&ctx, &mut s, at);

        let mut copies = Vec::new();
        for (la, yb) in [("64.0001", "20.0001"), ("64.0002", "20.0002")] {
            entry_viewing_inputs(&ctx, &mut s, la, yb);
            assert!(s.appearance_report.is_none());
            assert!(s.hits.appearance_copy.is_none());
            assert_eq!(s.report, Some(numeric));
            assert_eq!(s.appearance_conditions.surround, Surround::Dim);
            assert!(s.appearance_conditions.discount_illuminant);
            let at = s.hits.appearance_calculate.unwrap().center();
            resolution_click(&ctx, &mut s, at);
            let report = s.appearance_report.unwrap();
            assert_eq!(report.conditions, s.appearance_conditions);
            assert_eq!(report.reference, Err(SpectralAppearanceError::Observer));
            let copy = native_copy_appearance(&ctx, &mut s);
            assert_eq!(copy, s.appearance_receipt(report));
            assert_declared_viewing_line(copy.lines().nth(1).unwrap(), "LA ", report.conditions);
            assert!(copy.contains(SpectralAppearanceError::Observer.message()));
            assert!(copy.contains("not measured precision"));
            copies.push(copy);
        }
        assert_ne!(copies[0], copies[1]);
        // Replace only the viewing-input header with the legacy .3
        // representation: the complete old clipboard texts would match.
        let legacy = |text: &str, la: &str, yb: &str| {
            text.replacen(&format!("LA {la} cd/m²; Yb {yb};"), "LA 64.000 cd/m²; Yb 20.000;", 1)
        };
        assert_eq!(legacy(&copies[0], "64.0001", "20.0001"), legacy(&copies[1], "64.0002", "20.0002"));
        eprintln!("NATIVE SPECTRAL VIEWING INPUTS DISTINCT ACTUAL COPY ON UNVERIFIED OBSERVER EXECUTED");
    }

    #[test]
    fn munsell_native_spectral_replacement_exact_scope_label_and_receipt_custody() {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = Scratch(std::env::temp_dir().join(format!("menrva-spectral-scope-{}-{tick}", std::process::id())));
        std::fs::create_dir_all(dir.0.join("first")).unwrap();
        std::fs::create_dir_all(dir.0.join("second")).unwrap();
        let first = dir.0.join("first/sample.csv");
        let second = dir.0.join("second/sample.csv");
        let third = dir.0.join("other.csv");
        let csv = |value| csv_scalar("wavelength_nm,reflectance_fraction", [value; N]);
        let old_bytes = csv(0.25);
        let changed_bytes = csv(0.35);
        let replacement = csv(0.75);
        std::fs::write(&first, &old_bytes).unwrap();
        // Different directory and same basename; equal bytes to the
        // changed first source for the independent path-only control.
        std::fs::write(&second, &changed_bytes).unwrap();
        std::fs::write(&third, csv(0.6)).unwrap();
        let bpath = dir.0.join("b.csv");
        let light = dir.0.join("illuminant.csv");
        let observer = dir.0.join("observer.csv");
        std::fs::write(&bpath, csv(0.5)).unwrap();
        std::fs::write(&light, csv_scalar("wavelength_nm,relative_spd", [1.; N])).unwrap();
        std::fs::write(&observer, csv_obs([[1.; 3]; N])).unwrap();

        let ctx = Context::default();
        let mut s = SpectralState::default();
        let pick = |path: &Path| Some((path.to_path_buf(), path.file_name().unwrap().to_string_lossy().into_owned()));
        let method_draft = || Draft {
            geometry: Geometry::FortyFive0,
            backing: Backing::Opaque,
            uv: Uv::Controlled,
            setup: "Shared numerical scope fixture".into(),
            origin: Origin::Synthetic,
            ..Default::default()
        };
        let entry = |s: &mut SpectralState, at: Pos2, text: &str| {
            resolution_click(&ctx, s, at);
            let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
            resolution_frame(
                &ctx,
                s,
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
                    Event::Paste(text.to_owned()),
                ],
            );
            resolution_frame(&ctx, s, vec![]);
        };
        let copy = |s: &mut SpectralState| {
            let at = s.hits.copy.unwrap().center();
            resolution_click(&ctx, s, at)
                .into_iter()
                .find_map(|cmd| if let egui::OutputCommand::CopyText(text) = cmd { Some(text) } else { None })
                .expect("actual spectral report copy")
        };
        for _ in 0..3 {
            resolution_frame(&ctx, &mut s, vec![]);
        }
        s.drafts[0] = method_draft();
        // Exercise the actual production dialog-answer adapter without
        // opening a system picker in the native synthetic input fixture.
        assert!(s.drafts[0].accept_choice(pick(&first)));
        assert_eq!(s.drafts[0].name, "sample.csv");
        assert_eq!(s.drafts[0].auto_name.as_deref(), Some("sample.csv"));
        resolution_frame(&ctx, &mut s, vec![]);
        let at = s.hits.import.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert!(s.samples[0].is_none());
        assert!(s.notice[0].as_ref().unwrap().contains("Confirm the current reflectance"));
        let at = s.hits.confirm.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert_eq!(s.drafts[0].confirmation.as_ref().unwrap().path, first);
        assert_eq!(s.drafts[0].confirmation.as_ref().unwrap().bytes.as_ref(), old_bytes.as_bytes());
        let at = s.hits.import.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let old = s.samples[0].clone().unwrap();
        assert_eq!(old.receipt().name(), "sample.csv");
        assert_eq!(old.receipt().sha256(), "dd2340c08cfefceda93c32efc50c0a75758ffbef3fbaccd06f25c65668e89a09");
        assert_eq!(old.values(), &[0.25; N]);
        for (slot, path) in [(Slot::B, &bpath), (Slot::ReferenceLight, &light), (Slot::ReferenceObserver, &observer)] {
            let i = slot.index();
            let at = s.hits.slots[i].unwrap().center();
            resolution_click(&ctx, &mut s, at);
            s.drafts[i] = method_draft();
            assert!(s.drafts[i].accept_choice(pick(path)));
            resolution_frame(&ctx, &mut s, vec![]);
            if slot.reflectance() {
                let at = s.hits.confirm.unwrap().center();
                resolution_click(&ctx, &mut s, at);
            }
            let at = s.hits.import.unwrap().center();
            resolution_click(&ctx, &mut s, at);
            assert!(s.present(slot));
        }
        let at = s.hits.calculate.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let old_report = s.report.unwrap();
        assert!(old_report.reference.unwrap().a.iter().all(|v| (v - 25.).abs() < 1e-9));
        let at = s.hits.appearance_calculate.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let old_appearance = s.appearance_report.unwrap();
        let old_copy = copy(&mut s);
        assert!(old_copy.contains(old.receipt().sha256()));
        let check_old = |s: &mut SpectralState| {
            assert_eq!(s.samples[0].as_ref(), Some(&old));
            assert_eq!(s.report, Some(old_report));
            assert_eq!(s.appearance_report, Some(old_appearance));
            assert_eq!(copy(s), old_copy);
        };
        let at = s.hits.slots[0].unwrap().center();
        resolution_click(&ctx, &mut s, at);
        // Same exact source path, byte count unchanged, distinct valid
        // reflectance bytes after confirmation. Refuse before admission.
        assert_eq!(old_bytes.len(), changed_bytes.len());
        std::fs::write(&first, &changed_bytes).unwrap();
        let at = s.hits.import.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert!(s.drafts[0].confirmation.is_none());
        assert!(s.notice[0].as_ref().unwrap().contains("file bytes changed"));
        check_old(&mut s);
        // Confirm this new draft, but do not import; cancelling a picker
        // does not change the selected path, scoped bytes or old receipt.
        let at = s.hits.confirm.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert_eq!(s.drafts[0].confirmation.as_ref().unwrap().bytes.as_ref(), changed_bytes.as_bytes());
        let prior_label = s.drafts[0].name.clone();
        assert!(!s.drafts[0].accept_choice(None));
        assert_eq!(s.drafts[0].path(), first);
        assert_eq!(s.drafts[0].name, prior_label);
        assert_eq!(s.drafts[0].confirmation.as_ref().unwrap().path, first);
        check_old(&mut s);
        // Even equal bytes and basename are not the same selected path.
        assert!(s.drafts[0].accept_choice(pick(&second)));
        assert_eq!(s.drafts[0].name, "sample.csv");
        assert_eq!(s.drafts[0].path(), second);
        assert!(s.drafts[0].confirmation.is_none());
        resolution_frame(&ctx, &mut s, vec![]);
        let at = s.hits.import.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert!(s.drafts[0].confirmation.is_none());
        check_old(&mut s);

        // Real manual path edit changes the automatic label. A deliberate
        // Source label edit becomes custom and follows a later chooser
        // result rather than being silently overwritten.
        let at = s.hits.path.unwrap().center();
        entry(&mut s, at, &third.to_string_lossy());
        assert!(s.drafts[0].selected_path.is_none());
        assert_eq!(s.drafts[0].path(), third);
        assert_eq!(s.drafts[0].name, "other.csv");
        assert_eq!(s.drafts[0].auto_name.as_deref(), Some("other.csv"));
        let at = s.hits.name.unwrap().center();
        entry(&mut s, at, "Specimen A studio batch");
        assert_eq!(s.drafts[0].name, "Specimen A studio batch");
        assert!(s.drafts[0].auto_name.is_none());
        assert!(s.drafts[0].accept_choice(pick(&second)));
        assert_eq!(s.drafts[0].name, "Specimen A studio batch");
        resolution_frame(&ctx, &mut s, vec![]);
        let at = s.hits.confirm.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert!(s.drafts[0].confirmation.is_some());
        // Actual origin buttons change the declaration owner, even if
        // the path/bytes remain unchanged.
        let at = s.hits.origin[0].unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert_eq!(s.drafts[0].origin, Origin::Declared);
        assert!(s.drafts[0].confirmation.is_none());
        let at = s.hits.origin[1].unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert_eq!(s.drafts[0].origin, Origin::Synthetic);
        let at = s.hits.import.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        check_old(&mut s);
        let at = s.hits.confirm.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        std::fs::write(&second, &replacement).unwrap();
        let at = s.hits.import.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert!(s.drafts[0].confirmation.is_none());
        check_old(&mut s);

        // Explicit current byte/protocol confirmation now permits the
        // exact new typed source, retaining the user-authored label.
        let at = s.hits.confirm.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert!(!s.drafts[0].accept_choice(None));
        assert_eq!(s.drafts[0].name, "Specimen A studio batch");
        assert_eq!(s.drafts[0].confirmation.as_ref().unwrap().bytes.as_ref(), replacement.as_bytes());
        let at = s.hits.import.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let admitted = s.samples[0].clone().unwrap();
        assert_eq!(admitted.values(), &[0.75; N]);
        assert_eq!(admitted.receipt().name(), "Specimen A studio batch");
        assert_eq!(admitted.receipt().sha256(), "a25eaa7296408c86f04c950f33364aeef9720201e676fdff8cafa22e5741f8c8");
        assert!(s.report.is_none() && s.appearance_report.is_none());
        let at = s.hits.calculate.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let new_report = s.report.unwrap();
        assert_ne!(new_report, old_report);
        assert!(new_report.reference.unwrap().a.iter().all(|v| (v - 75.).abs() < 1e-9));
        let new_copy = copy(&mut s);
        assert!(new_copy.contains(admitted.receipt().sha256()) && new_copy.contains("Specimen A studio batch"));
        // Read failure and a later malformed-but-explicitly-confirmed
        // candidate still retain the admitted record/hash and report.
        std::fs::remove_file(&second).unwrap();
        let at = s.hits.import.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert!(s.drafts[0].confirmation.is_none());
        assert_eq!(s.samples[0].as_ref(), Some(&admitted));
        assert_eq!(s.report, Some(new_report));
        assert_eq!(copy(&mut s), new_copy);
        std::fs::write(&second, "wavelength_nm,reflectance_fraction\n380,NaN\n").unwrap();
        let at = s.hits.confirm.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert!(s.drafts[0].confirmation.is_some());
        let at = s.hits.import.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert_eq!(s.drafts[0].name, "Specimen A studio batch");
        assert_eq!(s.samples[0].as_ref(), Some(&admitted));
        assert_eq!(s.report, Some(new_report));
        assert_eq!(copy(&mut s), new_copy);
        eprintln!("NATIVE SPECTRAL EXACT SOURCE CONFIRMATION AND RECEIPT EXECUTED");
    }

    #[test]
    fn munsell_native_spectral_tiny_rms_calculate_copy_and_unrepresentable_refusal() {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir =
            Scratch(std::env::temp_dir().join(format!("menrva-spectral-small-rms-{}-{tick}", std::process::id())));
        std::fs::create_dir(&dir.0).unwrap();
        let mut b = [0.; N];
        b[79] = 3e-200;
        b[80] = 4e-200;
        let mut weights = [[0.; 3]; N];
        weights[0] = [1., 0., 0.];
        weights[1] = [0., 1., 0.];
        weights[2] = [0., 0., 1.];
        let inputs = [
            (Slot::A, csv_scalar("wavelength_nm,reflectance_fraction", [0.; N])),
            (Slot::B, csv_scalar("wavelength_nm,reflectance_fraction", b)),
            (Slot::ReferenceLight, csv_scalar("wavelength_nm,relative_spd", [1.; N])),
            (Slot::ReferenceObserver, csv_obs(weights)),
        ];
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut s = SpectralState::default();
        resolution_frame(&ctx, &mut s, vec![]);
        resolution_frame(&ctx, &mut s, vec![]);
        let import = |s: &mut SpectralState, slot: Slot, path: &Path| {
            let i = slot.index();
            let at = s.hits.slots[i].unwrap().center();
            resolution_click(&ctx, s, at);
            assert_eq!(s.active, slot);
            s.drafts[i] = Draft {
                path: path.to_string_lossy().into_owned(),
                name: format!("Original numerical small RMS fixture {i}"),
                geometry: Geometry::FortyFive0,
                backing: Backing::Opaque,
                uv: Uv::Controlled,
                setup: "Independent numerical fixture".into(),
                origin: Origin::Synthetic,
                ..Default::default()
            };
            resolution_frame(&ctx, s, vec![]);
            if slot.reflectance() {
                let at = s.hits.confirm.unwrap().center();
                resolution_click(&ctx, s, at);
                assert!(s.drafts[i].confirmation.is_some());
            }
            let at = s.hits.import.unwrap().center();
            resolution_click(&ctx, s, at);
            assert!(s.present(slot), "{:?}", s.notice[i]);
        };
        for (slot, bytes) in inputs {
            let path = dir.0.join(format!("source{}.csv", slot.index()));
            std::fs::write(&path, bytes).unwrap();
            import(&mut s, slot, &path);
        }
        assert_eq!(s.samples[1].as_ref().unwrap().values(), &b);
        let before = s.samples.clone();
        let at = s.hits.calculate.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let report = s.report.unwrap().reference.unwrap();
        let wanted = 5e-200 / 9.;
        assert!((report.rms_reflectance_delta / wanted - 1.).abs() < 2e-15);
        assert_eq!(report.response_l2, 0.);
        assert_eq!(report.max_reflectance_delta, 4e-200);
        assert!(report.cie.is_none());
        let at = s.hits.copy.unwrap().center();
        let out = resolution_click(&ctx, &mut s, at);
        let copied =
            out.iter().find_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t) } else { None }).unwrap();
        assert!(copied.contains("Reflectance max absolute difference 4.000000000e-200, RMS 5.555555556e-201"));
        assert!(copied.contains("Response L2 0.000000000"));
        assert!(copied.contains("No standardized CIE Lab"));
        assert_eq!(s.samples, before);
        // Another actual independently imported CSV carries a positive
        // sparse subnormal fraction, whose RMS itself rounds to zero.
        let mut single = [0.; N];
        single[79] = f64::from_bits(1);
        let path = dir.0.join("unrepresentable.csv");
        std::fs::write(&path, csv_scalar("wavelength_nm,reflectance_fraction", single)).unwrap();
        import(&mut s, Slot::B, &path);
        assert!(s.report.is_none());
        assert_eq!(s.samples[1].as_ref().unwrap().values()[79].to_bits(), 1);
        let at = s.hits.calculate.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert_eq!(s.report.unwrap().reference, Err(Error::RmsPrecision));
        let at = s.hits.copy.unwrap().center();
        let out = resolution_click(&ctx, &mut s, at);
        let copied =
            out.iter().find_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t) } else { None }).unwrap();
        assert!(copied.contains(Error::RmsPrecision.message()));
        assert!(!copied.contains("RMS 0.000000000"));
        assert_eq!(s.samples[0], before[0]);
        eprintln!("NATIVE SPECTRAL SMALL RMS ACTUAL CSV ADMISSION CALCULATION AND COPY EXECUTED");
    }

    #[test]
    fn munsell_native_spectral_grid_one_sample_import_phase_copy_and_source_custody() {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = Scratch(std::env::temp_dir().join(format!("menrva-spectral-grid-{}-{tick}", std::process::id())));
        std::fs::create_dir(&dir.0).unwrap();
        let mut a = [0.25; N];
        a[21] = 1.;
        let mut f = [[0.; 3]; N];
        f[21] = [1.; 3];
        let inputs = [
            (Slot::A, csv_scalar("wavelength_nm,reflectance_fraction", a)),
            (Slot::ReferenceLight, csv_scalar("wavelength_nm,relative_spd", [1.; N])),
            (Slot::ReferenceObserver, csv_obs(f)),
        ];
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut s = SpectralState::default();
        for _ in 0..3 {
            resolution_frame(&ctx, &mut s, vec![]);
        }
        for (slot, contents) in inputs {
            let i = slot.index();
            let path = dir.0.join(format!("source{i}.csv"));
            std::fs::write(&path, &contents).unwrap();
            let at = s.hits.slots[i].unwrap().center();
            resolution_click(&ctx, &mut s, at);
            assert_eq!(s.active, slot);
            s.drafts[i] = Draft {
                path: path.to_string_lossy().into_owned(),
                name: format!("Original numerical fixture {i}"),
                geometry: Geometry::FortyFive0,
                backing: Backing::Opaque,
                uv: Uv::Controlled,
                setup: "Shared synthetic test rig".into(),
                origin: Origin::Synthetic,
                ..Default::default()
            };
            resolution_frame(&ctx, &mut s, vec![]);
            if slot.reflectance() {
                let at = s.hits.confirm.unwrap().center();
                resolution_click(&ctx, &mut s, at);
                assert!(s.drafts[i].confirmation.is_some());
            }
            let at = s.hits.import.unwrap().center();
            resolution_click(&ctx, &mut s, at);
            assert!(s.present(slot));
        }
        assert!(!s.present(Slot::B) && s.calculate().is_none());
        let at = s.hits.resolution_header.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        for _ in 0..12 {
            resolution_frame(&ctx, &mut s, vec![]);
        }
        let at = s.resolution.evaluate_rect.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let p = s.resolution.fixture_study().unwrap();
        assert_eq!(p.reconstruction.retained_count(), 21);
        assert_eq!(p.comparison.b, [25.; 3]);
        assert!(p.comparison.cie.is_none());
        let expected = s.resolution.fixture_text().unwrap();
        let at = s.resolution.copy_rect.unwrap().center();
        assert!(
            resolution_click(&ctx, &mut s, at)
                .iter()
                .any(|c| matches!(c,egui::OutputCommand::CopyText(t) if t==&expected))
        );
        let at = s.resolution.next_rect.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert!(s.resolution.fixture_study().is_none());
        let at = s.resolution.evaluate_rect.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let shifted = s.resolution.fixture_study().unwrap().clone();
        assert_eq!(shifted.grid.phase_nm(), 5);
        assert_eq!(shifted.comparison.response_l2, 0.);
        assert!(shifted.comparison.rms_reflectance_delta > 0.);
        let source = s.samples[0].clone();
        // Unrelated B admission preserves this one-source study and enables
        // the separate ordinary pair. Direct grid evaluation does not touch it.
        let bpath = dir.0.join("source-b.csv");
        std::fs::write(&bpath, csv_scalar("wavelength_nm,reflectance_fraction", [0.25; N])).unwrap();
        let at = s.hits.slots[1].unwrap().center();
        resolution_click(&ctx, &mut s, at);
        s.drafts[1] = Draft {
            path: bpath.to_string_lossy().into_owned(),
            name: "Independent B fixture".into(),
            geometry: Geometry::FortyFive0,
            backing: Backing::Opaque,
            uv: Uv::Controlled,
            setup: "Shared synthetic test rig".into(),
            origin: Origin::Synthetic,
            ..Default::default()
        };
        resolution_frame(&ctx, &mut s, vec![]);
        let at = s.hits.confirm.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let at = s.hits.import.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert!(s.present(Slot::B));
        assert_eq!(s.resolution.fixture_study(), Some(&shifted));
        let at = s.hits.calculate.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let pair = s.report.unwrap();
        let at = s.resolution.evaluate_rect.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert_eq!(s.report, Some(pair));
        assert_eq!(s.samples[0], source);
        // Refused selected-source replacement retains both exact reports.
        let at = s.hits.slots[0].unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let bad = dir.0.join("bad.csv");
        std::fs::write(&bad, "wavelength_nm,reflectance_fraction\n380,NaN\n").unwrap();
        s.drafts[0].path = bad.to_string_lossy().into_owned();
        resolution_frame(&ctx, &mut s, vec![]);
        let at = s.hits.import.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert_eq!(s.samples[0], source);
        assert_eq!(s.report, Some(pair));
        assert_eq!(s.resolution.fixture_study(), Some(&shifted));
        // Successful selected-source re-admission expires that report,
        // even if byte contents are identical.
        s.drafts[0].path = dir.0.join("source0.csv").to_string_lossy().into_owned();
        resolution_frame(&ctx, &mut s, vec![]);
        let at = s.hits.confirm.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let at = s.hits.import.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert!(s.present(Slot::A) && s.resolution.fixture_study().is_none() && s.report.is_none());
        let at = s.resolution.evaluate_rect.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert!(s.resolution.fixture_study().is_some());
        let at = s.hits.slots[2].unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let at = s.hits.clear.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert!(!s.present(Slot::ReferenceLight) && s.resolution.fixture_study().is_none());
        let at = s.resolution.evaluate_rect.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert!(s.resolution.fixture_study().is_none(), "missing real reference cannot be synthesized");
    }

    #[test]
    #[ignore = "Requires exact local original CIE D65 and 1931 CSV files; see spectral-pair documentation"]
    fn munsell_native_spectral_grid_verified_cie_source_xyz_lab_and_copy() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut s = SpectralState::default();
        let local = |var: &str| {
            let path =
                PathBuf::from(std::env::var_os(var).unwrap_or_else(|| panic!("Set {var} to exact original CIE CSV")));
            read_file(&path).unwrap()
        };
        let mut a = [0.25; N];
        a[37] = 1.;
        let method = Method::new(
            Geometry::FortyFive0,
            Backing::Opaque,
            Uv::Controlled,
            "Original synthetic spectral-grid fixture",
        )
        .unwrap();
        s.samples[0] = Some(
            Reflectance::from_csv(
                "Authored numerical spike",
                csv_scalar("wavelength_nm,reflectance_fraction", a).as_bytes(),
                method,
                Origin::Synthetic,
                true,
            )
            .unwrap(),
        );
        s.lights[0] = Some(Illuminant::from_csv("Original D65", &local("MENRVA_TEST_D65_CSV")).unwrap());
        s.observers[0] = Some(Observer::from_csv("Original CIE 1931", &local("MENRVA_TEST_CIE1931_CSV")).unwrap());
        assert_eq!(s.lights[0].as_ref().unwrap().receipt().official(), Some(Official::D65));
        assert_eq!(s.observers[0].as_ref().unwrap().verified_cie(), Some(Official::Cie1931));
        let original = (s.samples.clone(), s.lights.clone(), s.observers.clone());
        for _ in 0..3 {
            resolution_frame(&ctx, &mut s, vec![]);
        }
        let at = s.hits.resolution_header.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        for _ in 0..12 {
            resolution_frame(&ctx, &mut s, vec![]);
        }
        let at = s.resolution.evaluate_rect.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let result = s.resolution.fixture_study().unwrap();
        assert!((result.comparison.cie.unwrap().de00 - 7.143939903550651).abs() < 1e-8);
        assert!((result.comparison.b[1] - 25.).abs() < 1e-10);
        assert_eq!(result.worst_cie().unwrap().grid.phase_nm(), 5);
        let at = s.resolution.next_rect.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let at = s.resolution.evaluate_rect.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let result = s.resolution.fixture_study().unwrap();
        assert!((result.comparison.cie.unwrap().de00 - 12.39727131341312).abs() < 1e-8);
        assert!((result.comparison.b[1] - 38.52642855455531).abs() < 1e-8);
        let expected = s.resolution.fixture_text().unwrap();
        let at = s.resolution.copy_rect.unwrap().center();
        assert!(
            resolution_click(&ctx, &mut s, at)
                .iter()
                .any(|c| matches!(c,egui::OutputCommand::CopyText(t) if t==&expected))
        );
        assert_eq!((s.samples.clone(), s.lights.clone(), s.observers.clone()), original);
        assert!(s.report.is_none() && s.appearance_report.is_none() && s.calculate().is_none());
    }

    #[test]
    fn munsell_native_spectral_signed_direct_small_pair_and_attribution_receipt() {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = Scratch(std::env::temp_dir().join(format!("menrva-signed-small-{}-{tick}", std::process::id())));
        std::fs::create_dir(&dir.0).unwrap();
        let b = std::array::from_fn(|i| if i >= 41 { 0.5 + 2_f64.powi(-50) } else { 0.5 });
        let alt = std::array::from_fn(|i| if i >= 41 { 2. } else { 1. });
        let inputs = [
            (Slot::A, csv_scalar("wavelength_nm,reflectance_fraction", [0.5; N])),
            (Slot::B, csv_scalar("wavelength_nm,reflectance_fraction", b)),
            (Slot::ReferenceLight, csv_scalar("wavelength_nm,relative_spd", [1.; N])),
            (Slot::AlternateLight, csv_scalar("wavelength_nm,relative_spd", alt)),
            (Slot::ReferenceObserver, csv_obs([[1.; 3]; N])),
        ];
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut s = SpectralState::default();
        for _ in 0..3 {
            resolution_frame(&ctx, &mut s, vec![]);
        }
        for (slot, bytes) in inputs {
            let i = slot.index();
            let path = dir.0.join(format!("source{i}.csv"));
            std::fs::write(&path, bytes).unwrap();
            let at = s.hits.slots[i].unwrap().center();
            resolution_click(&ctx, &mut s, at);
            s.drafts[i] = Draft {
                path: path.to_string_lossy().into_owned(),
                name: format!("Original signed numerical source {i}"),
                geometry: Geometry::FortyFive0,
                backing: Backing::Opaque,
                uv: Uv::Controlled,
                setup: "Shared authored numerical setup".into(),
                origin: Origin::Synthetic,
                ..Default::default()
            };
            resolution_frame(&ctx, &mut s, vec![]);
            if slot.reflectance() {
                let at = s.hits.confirm.unwrap().center();
                resolution_click(&ctx, &mut s, at);
                assert!(s.drafts[i].confirmation.is_some());
            }
            let at = s.hits.import.unwrap().center();
            resolution_click(&ctx, &mut s, at);
            assert!(s.present(slot), "{:?}", s.notice[i]);
        }
        let original = (s.samples.clone(), s.lights.clone(), s.observers.clone());
        let at = s.hits.calculate.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let pair = s.report.unwrap();
        let reference = pair.reference.unwrap();
        assert_eq!(reference.a, reference.b);
        assert_eq!(reference.a, [50.; 3]);
        let wanted = 4.386066270124075e-14_f64;
        assert!(reference.delta.into_iter().all(|v| (v - wanted).abs() <= 8e-30));
        assert!(reference.response_l2 > 0. && reference.cie.is_none());
        let at = s.hits.copy.unwrap().center();
        let pair_copy = resolution_click(&ctx, &mut s, at)
            .into_iter()
            .find_map(|c| match c {
                egui::OutputCommand::CopyText(t) => Some(t),
                _ => None,
            })
            .unwrap();
        assert!(pair_copy.contains("B−A: 4.386066270e-14, 4.386066270e-14, 4.386066270e-14"));
        assert!(pair_copy.contains("Response L2 7.596889625e-14"));
        let at = s.hits.mismatch_header.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        for _ in 0..12 {
            resolution_frame(&ctx, &mut s, vec![]);
        }
        let at = s.mismatch.evaluate_rect.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let attribution = s.mismatch.fixture_result().unwrap().clone();
        assert_eq!(attribution.reference, reference);
        assert_eq!(attribution.alternate, pair.light.unwrap().unwrap());
        assert_eq!(attribution.reference_balance.map(|b| b.net), reference.delta);
        assert_eq!(attribution.delta_change, attribution.reweight_balance.map(|b| b.net));
        // Same real model output is shown in the attribution row without
        // rounding away the direct small positive sampled difference.
        fn visible(s: &egui::Shape, needle: &str, clip: Rect) -> bool {
            match s {
                egui::Shape::Text(t) => {
                    t.galley.text().contains(needle) && clip.intersects(Rect::from_min_size(t.pos, t.galley.size()))
                }
                egui::Shape::Vec(v) => v.iter().any(|s| visible(s, needle, clip)),
                _ => false,
            }
        }
        let mut out = ctx.run_ui(
            RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(540., 3600.))), ..Default::default() },
            |ui| s.show(ui),
        );
        assert!(out.shapes.iter().any(|r| visible(&r.shape, "net +4.3860663e-14", r.clip_rect)));
        out.textures_delta.clear();
        let at = s.mismatch.copy_rect.unwrap().center();
        let attribution_copy = resolution_click(&ctx, &mut s, at)
            .into_iter()
            .find_map(|c| match c {
                egui::OutputCommand::CopyText(t) => Some(t),
                _ => None,
            })
            .unwrap();
        assert_eq!(attribution_copy, s.mismatch.fixture_text().unwrap());
        let mut count = 0;
        for line in attribution_copy.lines().filter(|line| line.starts_with("reference\t")) {
            let f = line.split('\t').collect::<Vec<_>>();
            let i = f[1].parse::<usize>().unwrap() - 1;
            assert_eq!(f[4].parse::<f64>().unwrap().to_bits(), reference.delta[i].to_bits());
            count += 1;
        }
        assert_eq!(count, 3);
        assert_eq!((s.samples.clone(), s.lights.clone(), s.observers.clone()), original);
        assert_eq!(s.report, Some(pair));
        eprintln!("NATIVE SPECTRAL DIRECT SMALL SIGNED PAIR AND ATTRIBUTION VISIBLE EXACT RECEIPT EXECUTED");
    }

    #[test]
    fn munsell_native_spectral_direct_normalization_residual_diffuser_visible_and_exact_copy() {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = Scratch(std::env::temp_dir().join(format!("menrva-normalizer-delta-{}-{tick}", std::process::id())));
        std::fs::create_dir(&dir.0).unwrap();
        let epsilon = 2_f64.powi(-55);
        let r = std::array::from_fn(|i| if i == 3 { 1. } else { 0. });
        let mut alt = r;
        alt[1] = epsilon;
        let mut f = [[0.; 3]; N];
        f[0] = [1., 0., 0.];
        f[1] = [0., 1., 0.];
        f[2] = [0., 0., 1.];
        f[3] = [1.; 3];
        let files = [
            (Slot::A, csv_scalar("wavelength_nm,reflectance_fraction", [0.; N])),
            (Slot::B, csv_scalar("wavelength_nm,reflectance_fraction", [1.; N])),
            (Slot::ReferenceLight, csv_scalar("wavelength_nm,relative_spd", r)),
            (Slot::AlternateLight, csv_scalar("wavelength_nm,relative_spd", alt)),
            (Slot::ReferenceObserver, csv_obs(f)),
        ];
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut s = SpectralState::default();
        for _ in 0..3 {
            resolution_frame(&ctx, &mut s, vec![]);
        }
        for (slot, bytes) in files {
            let i = slot.index();
            let path = dir.0.join(format!("fixture{i}.csv"));
            std::fs::write(&path, bytes).unwrap();
            let at = s.hits.slots[i].unwrap().center();
            resolution_click(&ctx, &mut s, at);
            s.drafts[i] = Draft {
                path: path.to_string_lossy().into_owned(),
                name: format!("Original normalization fixture {i}"),
                geometry: Geometry::FortyFive0,
                backing: Backing::Opaque,
                uv: Uv::Controlled,
                setup: "Shared authored diffuser setup".into(),
                origin: Origin::Synthetic,
                ..Default::default()
            };
            resolution_frame(&ctx, &mut s, vec![]);
            if slot.reflectance() {
                let at = s.hits.confirm.unwrap().center();
                resolution_click(&ctx, &mut s, at);
                assert!(s.drafts[i].confirmation.is_some());
            }
            let at = s.hits.import.unwrap().center();
            resolution_click(&ctx, &mut s, at);
            assert!(s.present(slot));
        }
        let original = (s.samples.clone(), s.lights.clone(), s.observers.clone());
        let at = s.hits.calculate.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let pair = s.report.unwrap();
        assert_eq!(pair.reference.unwrap().delta, [100.; 3]);
        assert_eq!(pair.light.unwrap().unwrap().delta, [100.; 3]);
        let at = s.hits.mismatch_header.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        for _ in 0..12 {
            resolution_frame(&ctx, &mut s, vec![]);
        }
        let at = s.mismatch.evaluate_rect.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let p = s.mismatch.fixture_result().unwrap();
        // Exact rational diffuser denominator 1 + epsilon: the rounded
        // normalized pair responses alone would conceal this change.
        let k = -100. * epsilon / (1. + epsilon);
        let expected = [k, 0., k];
        assert_eq!(p.delta_change, expected);
        assert_eq!(p.reweight_balance.map(|b| b.net), expected);
        assert_eq!(p.bands[3].reference_weight, p.bands[3].alternate_weight);
        assert_eq!(p.bands[3].reweight, [k; 3]);
        fn visible(s: &egui::Shape, needle: &str, clip: Rect) -> bool {
            match s {
                egui::Shape::Text(t) => {
                    t.galley.text().contains(needle) && clip.intersects(Rect::from_min_size(t.pos, t.galley.size()))
                }
                egui::Shape::Vec(v) => v.iter().any(|s| visible(s, needle, clip)),
                _ => false,
            }
        }
        let mut output = ctx.run_ui(
            RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(540., 3600.))), ..Default::default() },
            |ui| s.show(ui),
        );
        let shown = format!("Signed alternate minus reference pair response: {expected:?}");
        assert!(output.shapes.iter().any(|r| visible(&r.shape, &shown, r.clip_rect)));
        output.textures_delta.clear();
        let at = s.mismatch.copy_rect.unwrap().center();
        let receipt = resolution_click(&ctx, &mut s, at)
            .into_iter()
            .find_map(|c| match c {
                egui::OutputCommand::CopyText(t) => Some(t),
                _ => None,
            })
            .expect("actual normalization residual clipboard");
        assert_eq!(receipt, s.mismatch.fixture_text().unwrap());
        assert!(receipt.contains("normalized middle-channel total is independently integrated by paired differences"));
        let reweight = receipt
            .lines()
            .filter(|r| r.starts_with("reweight\t"))
            .map(|row| row.split('\t').nth(4).unwrap().parse::<f64>().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(reweight, expected);
        let copied_band = |nm: &str| {
            let row = receipt.lines().find(|r| r.split('\t').next() == Some(nm)).unwrap();
            let columns = row.split('\t').collect::<Vec<_>>();
            [14, 15, 16].map(|i| columns[i].parse::<f64>().unwrap())
        };
        assert_eq!(copied_band("385"), [0., -k, 0.]);
        assert_eq!(copied_band("395"), [k; 3]);
        assert_eq!((s.samples.clone(), s.lights.clone(), s.observers.clone()), original);
        assert_eq!(s.report, Some(pair));
        eprintln!("NATIVE SPECTRAL DIRECT NORMALIZATION RESIDUAL DIFFUSER VISIBLE AND EXACT CLIPBOARD EXECUTED");
    }

    #[test]
    fn munsell_native_spectral_mismatch_attribution_actual_sources_copy_and_independent_controls() {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = Scratch(std::env::temp_dir().join(format!("menrva-mismatch-{}-{tick}", std::process::id())));
        std::fs::create_dir(&dir.0).unwrap();
        let mut b = [0.5; N];
        b[..4].copy_from_slice(&[0.75, 0.75, 0.75, 0.25]);
        let mut alt = [1.; N];
        alt[3] = 2.;
        let mut f = [[0.; 3]; N];
        f[0] = [1., 0., 0.];
        f[1] = [0., 1., 0.];
        f[2] = [0., 0., 1.];
        f[3] = [1.; 3];
        let files = [
            (Slot::A, csv_scalar("wavelength_nm,reflectance_fraction", [0.5; N])),
            (Slot::B, csv_scalar("wavelength_nm,reflectance_fraction", b)),
            (Slot::ReferenceLight, csv_scalar("wavelength_nm,relative_spd", [1.; N])),
            (Slot::AlternateLight, csv_scalar("wavelength_nm,relative_spd", alt)),
            (Slot::ReferenceObserver, csv_obs(f)),
        ];
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut s = SpectralState::default();
        for _ in 0..3 {
            resolution_frame(&ctx, &mut s, vec![]);
        }
        for (slot, contents) in files {
            let i = slot.index();
            let path = dir.0.join(format!("fixture{i}.csv"));
            std::fs::write(&path, &contents).unwrap();
            let at = s.hits.slots[i].unwrap().center();
            resolution_click(&ctx, &mut s, at);
            s.drafts[i] = Draft {
                path: path.to_string_lossy().into_owned(),
                name: format!("Original numerical source {i}"),
                geometry: Geometry::FortyFive0,
                backing: Backing::Opaque,
                uv: Uv::Controlled,
                setup: "Shared numerical setup".into(),
                origin: Origin::Synthetic,
                ..Default::default()
            };
            resolution_frame(&ctx, &mut s, vec![]);
            if slot.reflectance() {
                let at = s.hits.confirm.unwrap().center();
                resolution_click(&ctx, &mut s, at);
                assert!(s.drafts[i].confirmation.is_some());
            }
            let at = s.hits.import.unwrap().center();
            resolution_click(&ctx, &mut s, at);
            assert!(s.present(slot));
        }
        let original = (s.samples.clone(), s.lights.clone(), s.observers.clone());
        let at = s.hits.calculate.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let pair = s.report.unwrap();
        let at = s.hits.resolution_header.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        for _ in 0..12 {
            resolution_frame(&ctx, &mut s, vec![]);
        }
        let at = s.resolution.evaluate_rect.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let holdout = s.resolution.fixture_study().unwrap().clone();
        // Close the independent panel to keep the actual narrow test dock scannable.
        let at = s.hits.resolution_header.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        for _ in 0..12 {
            resolution_frame(&ctx, &mut s, vec![]);
        }
        let at = s.hits.mismatch_header.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        for _ in 0..12 {
            resolution_frame(&ctx, &mut s, vec![]);
        }
        let at = s.mismatch.evaluate_rect.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let result = s.mismatch.fixture_result().unwrap().clone();
        assert_eq!(result.reference, pair.reference.unwrap());
        assert_eq!(result.alternate, pair.light.unwrap().unwrap());
        assert_eq!(result.reference.delta, [0.; 3]);
        assert!(result.reference.cie.is_none());
        assert!((result.reweight_balance[1].net + 25. / 3.).abs() < 1e-10);
        assert_eq!(result.reference_balance[1].cancellation, Some(1.));
        let expected = s.mismatch.fixture_text().unwrap();
        let at = s.mismatch.copy_rect.unwrap().center();
        assert!(
            resolution_click(&ctx, &mut s, at)
                .iter()
                .any(|c| matches!(c,egui::OutputCommand::CopyText(t) if t==&expected))
        );
        assert_eq!((s.samples.clone(), s.lights.clone(), s.observers.clone()), original);
        assert_eq!(s.report, Some(pair));
        assert_eq!(s.resolution.fixture_study(), Some(&holdout));
        // Alternate observer is unrelated to this same-observer attribution.
        let at = s.hits.slots[5].unwrap().center();
        resolution_click(&ctx, &mut s, at);
        s.drafts[5] = Draft {
            path: dir.0.join("fixture4.csv").to_string_lossy().into_owned(),
            name: "Separate alternate observer fixture".into(),
            ..Default::default()
        };
        resolution_frame(&ctx, &mut s, vec![]);
        let at = s.hits.import.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert!(s.present(Slot::AlternateObserver));
        assert_eq!(s.mismatch.fixture_result(), Some(&result));
        // Failed alternate SPD import retains the actual frozen sources.
        let at = s.hits.slots[3].unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let bad = dir.0.join("bad.csv");
        std::fs::write(&bad, "wavelength_nm,relative_spd\n380,NaN\n").unwrap();
        s.drafts[3].path = bad.to_string_lossy().into_owned();
        resolution_frame(&ctx, &mut s, vec![]);
        let at = s.hits.import.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert_eq!(s.mismatch.fixture_result(), Some(&result));
        s.drafts[3].path = dir.0.join("fixture3.csv").to_string_lossy().into_owned();
        resolution_frame(&ctx, &mut s, vec![]);
        let at = s.hits.import.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        assert!(s.mismatch.fixture_result().is_none() && s.report.is_none());
        assert_eq!(s.resolution.fixture_study(), Some(&holdout), "alternate SPD is not a holdout input");
    }

    #[test]
    #[ignore = "Requires exact original local CIE D65 and 1931 files"]
    fn munsell_native_spectral_mismatch_attribution_verified_d65_separate_test_spd() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut s = SpectralState::default();
        let local = |var: &str| {
            let path =
                PathBuf::from(std::env::var_os(var).unwrap_or_else(|| panic!("Set {var} to exact original CIE CSV")));
            read_file(&path).unwrap()
        };
        let method = Method::new(
            Geometry::FortyFive0,
            Backing::Opaque,
            Uv::Controlled,
            "Original synthetic D65 nullspace fixture",
        )
        .unwrap();
        let sample = |name: &str, v: [f64; N]| {
            Reflectance::from_csv(
                name,
                csv_scalar("wavelength_nm,reflectance_fraction", v).as_bytes(),
                method.clone(),
                Origin::Synthetic,
                true,
            )
            .unwrap()
        };
        let mut b = [0.5; N];
        b[16] = 0.4979630783729242;
        b[30] = 0.5939390425121143;
        b[40] = 0.3293209158650963;
        b[50] = 0.75;
        s.samples = [Some(sample("Authored A", [0.5; N])), Some(sample("Authored B", b))];
        let mut alt = [1.; N];
        alt[50] = 3.;
        s.lights = [
            Some(Illuminant::from_csv("Original D65", &local("MENRVA_TEST_D65_CSV")).unwrap()),
            Some(
                Illuminant::from_csv(
                    "Explicit synthetic test SPD",
                    csv_scalar("wavelength_nm,relative_spd", alt).as_bytes(),
                )
                .unwrap(),
            ),
        ];
        s.observers[0] = Some(Observer::from_csv("Original CIE 1931", &local("MENRVA_TEST_CIE1931_CSV")).unwrap());
        assert_eq!(s.lights[0].as_ref().unwrap().receipt().official(), Some(Official::D65));
        assert_eq!(s.lights[1].as_ref().unwrap().receipt().official(), None);
        assert_eq!(s.observers[0].as_ref().unwrap().verified_cie(), Some(Official::Cie1931));
        let original = (s.samples.clone(), s.lights.clone(), s.observers.clone());
        for _ in 0..3 {
            resolution_frame(&ctx, &mut s, vec![]);
        }
        let at = s.hits.mismatch_header.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        for _ in 0..12 {
            resolution_frame(&ctx, &mut s, vec![]);
        }
        let at = s.mismatch.evaluate_rect.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let p = s.mismatch.fixture_result().unwrap();
        assert!(p.reference.cie.unwrap().de00 < 1e-8);
        assert!((p.alternate.cie.unwrap().de00 - 3.3340899560210686).abs() < 1e-8);
        assert!((p.bands[50].reweight[0] - 1.5669622511233512).abs() < 1e-8);
        assert_eq!((s.samples.clone(), s.lights.clone(), s.observers.clone()), original);
        assert!(s.report.is_none() && s.appearance_report.is_none() && s.resolution.fixture_study().is_none());
    }

    #[test]
    fn munsell_native_spectral_pair_actual_files_failed_replace_and_independent_conditions() {
        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("procraft-spectral-native-{}-{tick}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let mut b = [0.5; N];
        b[..4].copy_from_slice(&[0.75, 0.75, 0.75, 0.25]);
        let mut l2 = [1.0; N];
        l2[3] = 2.0;
        let mut f = [[0.0; 3]; N];
        f[0] = [1.0, 0.0, 0.0];
        f[1] = [0.0, 1.0, 0.0];
        f[2] = [0.0, 0.0, 1.0];
        f[3] = [1.0; 3];
        let mut f2 = f;
        f2[3][0] = 2.0;
        let files = [
            csv_scalar("wavelength_nm,reflectance_fraction", [0.5; N]),
            csv_scalar("wavelength_nm,reflectance_fraction", b),
            csv_scalar("wavelength_nm,relative_spd", [1.0; N]),
            csv_scalar("wavelength_nm,relative_spd", l2),
            csv_obs(f),
            csv_obs(f2),
        ];
        let ctx = Context::default();
        let mut s = SpectralState::default();
        let frame = |s: &mut SpectralState, events: Vec<Event>| {
            let mut o = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(540.0, 3600.0))),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui),
            );
            o.textures_delta.clear();
        };
        let click = |s: &mut SpectralState, p: Pos2| {
            frame(s, pointer(p, true));
            frame(s, pointer(p, false));
            frame(s, vec![]);
        };
        frame(&mut s, vec![]);
        frame(&mut s, vec![]);
        assert!(s.calculate().is_none() && s.samples.iter().all(Option::is_none));
        for (i, slot) in Slot::ALL.into_iter().enumerate() {
            let path = dir.join(format!("source{i}.csv"));
            std::fs::write(&path, &files[i]).unwrap();
            let p = s.hits.slots[i].unwrap().center();
            click(&mut s, p);
            assert_eq!(s.active, slot);
            // Fixture is original synthetic numerical data, not purported physical or CIE data.
            s.drafts[i] = Draft {
                path: path.to_string_lossy().into_owned(),
                name: format!("Synthetic source {i}"),
                geometry: Geometry::FortyFive0,
                backing: Backing::Opaque,
                uv: Uv::Controlled,
                setup: "Numerical test protocol".into(),
                origin: Origin::Synthetic,
                ..Default::default()
            };
            frame(&mut s, vec![]);
            if slot.reflectance() {
                let p = s.hits.confirm.unwrap().center();
                click(&mut s, p);
                assert!(s.drafts[i].confirmation.is_some());
            }
            let p = s.hits.import.unwrap().center();
            click(&mut s, p);
            assert!(s.present(slot), "{}: {:?}", slot.label(), s.notice[i]);
            assert!(s.source(slot).unwrap().contains("SHA256"));
        }
        let p = s.hits.calculate.unwrap().center();
        click(&mut s, p);
        let before = s.report.unwrap();
        let r = before.reference.unwrap();
        assert_eq!(r.response_l2, 0.0);
        assert!(r.cie.is_none());
        let r2 = before.light.unwrap().unwrap();
        assert!((r2.b[0] - 125.0 / 3.0).abs() < 1e-12);
        let r3 = before.observer.unwrap().unwrap();
        assert_eq!(r3.delta, [-12.5, 0.0, 0.0]);
        let p = s.hits.appearance_calculate.unwrap().center();
        click(&mut s, p);
        let appearance_before = s.appearance_report.unwrap();
        assert_eq!(appearance_before.reference, Err(SpectralAppearanceError::Observer));
        assert_eq!(appearance_before.light, Some(Err(SpectralAppearanceError::Observer)));
        assert_eq!(appearance_before.observer, Some(Err(SpectralAppearanceError::Observer)));
        assert_eq!(s.report, Some(before));
        assert!(s.appearance_receipt(appearance_before).contains("exact hash-verified original CIE 1931"));
        let p = s.hits.slots[3].unwrap().center();
        click(&mut s, p);
        let held = s.lights[1].clone();
        let invalid = dir.join("invalid.csv");
        std::fs::write(&invalid, "wavelength_nm,relative_spd\n380,NaN\n").unwrap();
        s.drafts[3].path = invalid.to_string_lossy().into_owned();
        frame(&mut s, vec![]);
        let p = s.hits.import.unwrap().center();
        click(&mut s, p);
        assert_eq!(s.lights[1], held);
        assert_eq!(s.report, Some(before));
        assert_eq!(s.appearance_report, Some(appearance_before));
        let p = s.hits.appearance_surround[1].unwrap().center();
        click(&mut s, p);
        assert_eq!(s.appearance_conditions.surround, Surround::Dim);
        assert!(s.appearance_report.is_none());
        assert_eq!(s.report, Some(before));
        let p = s.hits.appearance_calculate.unwrap().center();
        click(&mut s, p);
        assert!(s.appearance_report.is_some());
        // The actual valid replacement invalidates the previous report,
        // and only the alternate SPD changes.
        let valid = dir.join("valid-replace.csv");
        // Same name as reference, different bytes and relative amplitude,
        // identical normalized curve. Both real source traces must remain.
        std::fs::write(&valid, csv_scalar("wavelength_nm,relative_spd", [2.; N])).unwrap();
        s.drafts[3].path = valid.to_string_lossy().into_owned();
        s.drafts[3].name = "Synthetic source 2".into();
        frame(&mut s, vec![]);
        let p = s.hits.import.unwrap().center();
        click(&mut s, p);
        assert!(
            s.report.is_none()
                && s.appearance_report.is_none()
                && s.samples.iter().all(Option::is_some)
                && s.observers.iter().all(Option::is_some)
        );
        let [ref_hash, alt_hash] = [
            "af7c8825931ce1a9aeac1df90bfd12b23c45cfe15297b2f63e43a2671a47b691",
            "4a870395fcc1a453788e048fcbfcd6d62de44153fdb7ef133a707a0247f7ffbe",
        ];
        for (i, digest) in [ref_hash, alt_hash].into_iter().enumerate() {
            let light = s.lights[i].as_ref().unwrap();
            assert_eq!(light.receipt().name(), "Synthetic source 2");
            assert_eq!(light.receipt().sha256(), digest);
            assert_eq!(light.values(), &[1. + i as f64; N]);
        }
        // Inspect actual painted egui traces and labels. Equal displayed
        // y coordinates in each graph's own rect no longer overlap.
        let check_plots = |s: &mut SpectralState, has_alternate: bool| {
            use egui::epaint::{PathStroke, Shape};
            fn collect(shape: &Shape, traces: &mut [Option<Vec<Pos2>>; 2], words: &mut Vec<String>) {
                match shape {
                    Shape::Text(t) => words.push(t.galley.text().to_owned()),
                    Shape::Path(p) if p.points.len() == N => {
                        for (i, slot) in traces.iter_mut().enumerate() {
                            if p.stroke == PathStroke::from(Stroke::new(1.5, colors(i))) {
                                assert!(slot.replace(p.points.clone()).is_none());
                            }
                        }
                    }
                    Shape::Vec(children) => children.iter().for_each(|s| collect(s, traces, words)),
                    _ => {}
                }
            }
            // Draw the same actual SPD subpanel used by the main view,
            // avoiding unrelated A/B traces with the same colors.
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(540., 1200.))),
                    ..Default::default()
                },
                |ui| s.illuminant_plots(ui),
            );
            output.textures_delta.clear();
            let mut traces = [None, None];
            let mut words = vec![];
            for shape in &output.shapes {
                collect(&shape.shape, &mut traces, &mut words);
            }
            let reference = traces[0].as_ref().expect("reference SPD actual trace");
            assert!(reference.iter().all(|p| p.y == reference[0].y));
            let has = |word: &str| words.iter().any(|s| s == word);
            assert!(has(&format!("{} · Synthetic source 2", tr("Reference SPD"))));
            assert!(has(&format!("SHA256 {ref_hash}")));
            assert!(has(&format!("{} 1", tr("Displayed 1 = relative SPD"))));
            if has_alternate {
                let alternate = traces[1].as_ref().expect("alternate SPD actual trace");
                assert!(alternate.iter().all(|p| p.y == alternate[0].y));
                assert!(reference.iter().zip(alternate).all(|(a, b)| a.x == b.x && b.y > a.y + 44.));
                assert!(has(&format!("{} · Synthetic source 2", tr("Alternate SPD"))));
                assert!(has(&format!("SHA256 {alt_hash}")));
                assert!(has(&format!("{} 2", tr("Displayed 1 = relative SPD"))));
            } else {
                assert!(traces[1].is_none());
                assert!(!has(&format!("{} · Synthetic source 2", tr("Alternate SPD"))));
                assert!(!has(&format!("SHA256 {alt_hash}")));
            }
        };
        check_plots(&mut s, true);
        let copy = |s: &mut SpectralState, appearance: bool| {
            frame(s, vec![]);
            let at = (if appearance { s.hits.appearance_copy } else { s.hits.copy }).unwrap().center();
            resolution_click(&ctx, s, at)
                .into_iter()
                .find_map(|c| match c {
                    egui::OutputCommand::CopyText(s) => Some(s),
                    _ => None,
                })
                .expect("actual spectral copy button")
        };
        let calculate = |s: &mut SpectralState| {
            frame(s, vec![]);
            let at = s.hits.calculate.unwrap().center();
            click(s, at);
            let at = s.hits.appearance_calculate.unwrap().center();
            click(s, at);
            let report = s.report.unwrap();
            assert_eq!(report.reference.unwrap(), report.light.unwrap().unwrap());
            assert_eq!(s.appearance_report.unwrap().reference, Err(SpectralAppearanceError::Observer));
        };
        let verify_receipt = |s: &mut SpectralState, appearance| {
            let text = copy(s, appearance);
            let ref_start = text.find("\nReference SPD\nSynthetic source 2 — Relative illuminant SPD\n").unwrap();
            let alt_start = text.find("\nAlternate SPD\nSynthetic source 2 — Relative illuminant SPD\n").unwrap();
            let obs_start = text.find("\nReference observer\n").unwrap();
            let reference = &text[ref_start..alt_start];
            let alternate = &text[alt_start..obs_start];
            assert!(reference.contains(ref_hash) && !reference.contains(alt_hash));
            assert!(alternate.contains(alt_hash) && !alternate.contains(ref_hash));
            assert!(reference.contains("SPD diagram maximum (relative, 380–780 nm): 1\n"));
            assert!(alternate.contains("SPD diagram maximum (relative, 380–780 nm): 2\n"));
            text
        };
        calculate(&mut s);
        let _pair_copy = verify_receipt(&mut s, false);
        let _appearance_copy = verify_receipt(&mut s, true);
        let admitted_lights = s.lights.clone();
        // Replacing an observer invalidates both calculations but cannot
        // retarget a role label, curve, relative maximum or light digest.
        let p = s.hits.slots[5].unwrap().center();
        click(&mut s, p);
        s.drafts[5].path = dir.join("source4.csv").to_string_lossy().into_owned();
        frame(&mut s, vec![]);
        let p = s.hits.import.unwrap().center();
        click(&mut s, p);
        assert_eq!(s.lights, admitted_lights);
        assert!(s.report.is_none() && s.appearance_report.is_none());
        check_plots(&mut s, true);
        calculate(&mut s);
        let pair_copy = verify_receipt(&mut s, false);
        let appearance_copy = verify_receipt(&mut s, true);
        let p = s.hits.slots[3].unwrap().center();
        click(&mut s, p);
        s.drafts[3].path = invalid.to_string_lossy().into_owned();
        s.drafts[3].name = "Unadmitted draft label".into();
        frame(&mut s, vec![]);
        let p = s.hits.import.unwrap().center();
        click(&mut s, p);
        assert_eq!(s.lights, admitted_lights);
        check_plots(&mut s, true);
        assert_eq!(verify_receipt(&mut s, false), pair_copy);
        assert_eq!(verify_receipt(&mut s, true), appearance_copy);
        frame(&mut s, vec![]);
        let p = s.hits.clear.unwrap().center();
        click(&mut s, p);
        assert!(s.lights[1].is_none() && s.report.is_none() && s.appearance_report.is_none());
        assert_eq!(s.lights[0], admitted_lights[0]);
        check_plots(&mut s, false);
        frame(&mut s, vec![]);
        assert!(s.hits.copy.is_none() && s.hits.appearance_copy.is_none());
        eprintln!("NATIVE SPECTRAL COINCIDENT PLOT SOURCE IDENTITY AND COPY EXECUTED");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore = "Requires exact local CIE 1931 and D65 files; see spectral-pair documentation"]
    fn munsell_native_spectral_appearance_verified_white_and_independent_viewing_conditions() {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = Scratch(std::env::temp_dir().join(format!("menrva-appearance-native-{}-{tick}", std::process::id())));
        std::fs::create_dir(&dir.0).unwrap();
        let file = |name: &str, contents: String| {
            let path = dir.0.join(name);
            std::fs::write(&path, contents).unwrap();
            path
        };
        let a = file(
            "a.csv",
            csv_scalar(
                "wavelength_nm,reflectance_fraction",
                std::array::from_fn(|i| 0.15 + 0.6 * (i as f64) / (N - 1) as f64),
            ),
        );
        let b = file(
            "b.csv",
            csv_scalar(
                "wavelength_nm,reflectance_fraction",
                std::array::from_fn(|i| 0.7 - 0.5 * (i as f64) / (N - 1) as f64),
            ),
        );
        let alt = file(
            "alt.csv",
            csv_scalar("wavelength_nm,relative_spd", std::array::from_fn(|i| 1.0 + 3.0 * (i as f64) / (N - 1) as f64)),
        );
        let observer = PathBuf::from(std::env::var_os("MENRVA_TEST_CIE1931_CSV").expect("exact original CIE 1931 CSV"));
        let light = PathBuf::from(std::env::var_os("MENRVA_TEST_D65_CSV").expect("exact original D65 CSV"));
        let mut s = SpectralState::default();
        for (slot, path) in [
            (Slot::A, a),
            (Slot::B, b),
            (Slot::ReferenceLight, light),
            (Slot::AlternateLight, alt),
            (Slot::ReferenceObserver, observer),
        ] {
            s.drafts[slot.index()] = Draft {
                path: path.to_string_lossy().into_owned(),
                selected_path: Some(path),
                name: slot.label().into(),
                geometry: Geometry::FortyFive0,
                backing: Backing::Opaque,
                uv: Uv::Controlled,
                setup: "Original synthetic numerical protocol".into(),
                origin: Origin::Synthetic,
                ..Default::default()
            };
            if slot.reflectance() {
                s.drafts[slot.index()].confirm_source().unwrap();
            }
            s.import(slot).unwrap();
        }
        assert_eq!(s.observers[0].as_ref().unwrap().verified_cie(), Some(Official::Cie1931));
        assert_eq!(s.lights[0].as_ref().unwrap().receipt().official(), Some(Official::D65));
        let ctx = Context::default();
        let frame = |s: &mut SpectralState, events: Vec<Event>| {
            let mut o = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(550.0, 3800.0))),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui),
            );
            o.textures_delta.clear();
        };
        let click = |s: &mut SpectralState, p: Pos2| {
            frame(s, pointer(p, true));
            frame(s, pointer(p, false));
            frame(s, vec![]);
        };
        frame(&mut s, vec![]);
        frame(&mut s, vec![]);
        let p = s.hits.calculate.unwrap().center();
        click(&mut s, p);
        let numeric = s.report.unwrap();
        let p = s.hits.appearance_calculate.unwrap().center();
        click(&mut s, p);
        let report = s.appearance_report.unwrap();
        let first = report.reference.unwrap();
        let second = report.light.unwrap().unwrap();
        assert_eq!(first.white, numeric.reference.unwrap().white);
        assert_eq!(second.white, numeric.light.unwrap().unwrap().white);
        assert_ne!(first.white, second.white);
        assert!((first.a.j - 62.232482644342).abs() < 1e-8);
        assert!((second.a.j - 63.382570499328).abs() < 1e-8);
        let receipt = s.appearance_receipt(report);
        assert!(receipt.contains(Official::Cie1931.sha256()) && receipt.contains(Official::D65.sha256()));
        let p = s.hits.appearance_surround[1].unwrap().center();
        click(&mut s, p);
        assert!(s.appearance_report.is_none());
        assert_eq!(s.report, Some(numeric));
        let p = s.hits.appearance_calculate.unwrap().center();
        click(&mut s, p);
        let dim = s.appearance_report.unwrap();
        assert_eq!(dim.conditions.surround, Surround::Dim);
        assert_ne!(dim.reference.unwrap().a.j, first.a.j);
        assert_eq!(s.report, Some(numeric));

        // Use the actual native editing controls and clipboard on the
        // hash-verified CIE reference and alternate route. Both embedded
        // model receipts must preserve the exact declared hypotheses.
        resolution_frame(&ctx, &mut s, vec![]);
        let at = s.hits.appearance_discount.unwrap().center();
        resolution_click(&ctx, &mut s, at);
        let mut copies = vec![];
        for (la, yb) in [("64.0001", "20.0001"), ("64.0002", "20.0002")] {
            entry_viewing_inputs(&ctx, &mut s, la, yb);
            assert!(s.appearance_report.is_none() && s.hits.appearance_copy.is_none());
            assert_eq!(s.report, Some(numeric));
            let at = s.hits.appearance_calculate.unwrap().center();
            resolution_click(&ctx, &mut s, at);
            let report = s.appearance_report.unwrap();
            assert_eq!(report.conditions, s.appearance_conditions);
            assert_eq!(report.conditions.surround, Surround::Dim);
            assert!(report.conditions.discount_illuminant);
            let copy = native_copy_appearance(&ctx, &mut s);
            assert_declared_viewing_line(copy.lines().nth(1).unwrap(), "LA ", report.conditions);
            let nested: Vec<_> = copy.lines().filter(|line| line.starts_with("Hypothetical LA ")).collect();
            assert_eq!(nested.len(), 2);
            for line in nested {
                assert_declared_viewing_line(line, "Hypothetical LA ", report.conditions);
            }
            for pair in [report.reference.unwrap(), report.light.unwrap().unwrap()] {
                assert_eq!(pair.conditions, report.conditions);
                assert!(copy.contains(&pair.receipt()));
                assert_eq!(
                    pair.description().lines().nth(1).unwrap(),
                    "Hypothetical LA 64.000 cd/m²; Yb 20.000; Dim surround; full illuminant discount true"
                );
                let human = pair.description();
                let exact = pair.receipt();
                assert_eq!(
                    human.lines().skip(2).take(5).collect::<Vec<_>>(),
                    exact.lines().skip(2).take(5).collect::<Vec<_>>()
                );
            }
            assert_eq!(copy, s.appearance_receipt(report));
            assert!(copy.contains(Official::Cie1931.sha256()) && copy.contains(Official::D65.sha256()));
            copies.push(copy);
        }
        assert_ne!(copies[0], copies[1]);
        eprintln!("NATIVE VERIFIED SPECTRAL VIEWING INPUT OUTER AND NESTED ACTUAL COPY ROUND-TRIP EXECUTED");
    }
}
