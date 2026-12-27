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
use menrva_core::viewing_conditions::{Surround, ViewingConditions};
use std::path::PathBuf;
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
    fn index(self) -> usize {
        match self {
            Self::A => 0,
            Self::B => 1,
            Self::ReferenceLight => 2,
            Self::AlternateLight => 3,
            Self::ReferenceObserver => 4,
            Self::AlternateObserver => 5,
        }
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
struct Draft {
    path: String,
    selected_path: Option<PathBuf>,
    name: String,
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
            path: String::new(),
            selected_path: None,
            name: String::new(),
            geometry: Geometry::Unknown,
            backing: Backing::Unknown,
            uv: Uv::Unknown,
            setup: String::new(),
            confirmed: false,
            origin: Origin::Declared,
        }
    }
}
impl Draft {
    fn path(&self) -> PathBuf {
        self.selected_path.clone().unwrap_or_else(|| PathBuf::from(&self.path))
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
    import: Option<Rect>,
    calculate: Option<Rect>,
    clear: Option<Rect>,
    appearance_calculate: Option<Rect>,
    appearance_surround: [Option<Rect>; 3],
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
        let i = slot.index();
        let d = &self.drafts[i];
        let bytes = read_file(&d.path()).map_err(|e| e.message().to_owned())?;
        let err = |e: Error| e.message().to_owned();
        // Construct the entire newly admitted typed value before assigning.
        match slot {
            Slot::A | Slot::B => {
                let method = Method::new(d.geometry, d.backing, d.uv, &d.setup).map_err(|e| e.message().to_owned())?;
                let value = Reflectance::from_csv(&d.name, &bytes, method, d.origin, d.confirmed).map_err(err)?;
                self.samples[i] = Some(value);
            }
            Slot::ReferenceLight | Slot::AlternateLight => {
                let value = Illuminant::from_csv(&d.name, &bytes).map_err(err)?;
                self.lights[i - 2] = Some(value);
            }
            Slot::ReferenceObserver | Slot::AlternateObserver => {
                let value = Observer::from_csv(&d.name, &bytes).map_err(err)?;
                self.observers[i - 4] = Some(value);
            }
        }
        self.report = None;
        self.appearance_report = None;
        self.resolution.source_changed(slot);
        self.mismatch.source_changed(slot);
        Ok(())
    }
    fn clear(&mut self, slot: Slot) {
        let i = slot.index();
        match slot {
            Slot::A | Slot::B => self.samples[i] = None,
            Slot::ReferenceLight | Slot::AlternateLight => self.lights[i - 2] = None,
            Slot::ReferenceObserver | Slot::AlternateObserver => self.observers[i - 4] = None,
        }
        self.notice[i] = None;
        self.drafts[i] = Draft::default();
        self.report = None;
        self.appearance_report = None;
        self.resolution.source_changed(slot);
        self.mismatch.source_changed(slot);
    }
    fn source(&self, slot: Slot) -> Option<String> {
        let i = slot.index();
        match slot {
            Slot::A | Slot::B => Some(self.samples[i].as_ref()?.description()),
            Slot::ReferenceLight | Slot::AlternateLight => Some(self.lights[i - 2].as_ref()?.receipt().description()),
            Slot::ReferenceObserver | Slot::AlternateObserver => {
                Some(self.observers[i - 4].as_ref()?.receipt().description())
            }
        }
    }
    fn present(&self, slot: Slot) -> bool {
        let i = slot.index();
        match slot {
            Slot::A | Slot::B => self.samples[i].is_some(),
            Slot::ReferenceLight | Slot::AlternateLight => self.lights[i - 2].is_some(),
            Slot::ReferenceObserver | Slot::AlternateObserver => self.observers[i - 4].is_some(),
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
            "Spectral CAM16 — verified CIE 1931 2° only; actual sampled XYZ/white; hypothetical related-color model\nLA {:.3} cd/m²; Yb {:.3}; {:?} surround; full illuminant discount {}\n",
            p.adapting_luminance, p.background_luminance, p.surround, p.discount_illuminant
        );
        for slot in Slot::ALL {
            if let Some(r) = self.source(slot) {
                s.push_str(&format!("\n{}\n{}\n", slot.label(), r));
            }
        }
        let text = |r: Result<SpectralAppearancePair, SpectralAppearanceError>| match r {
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
            ui.add(
                egui::DragValue::new(&mut self.appearance_conditions.adapting_luminance).range(1.0..=1000.0).speed(0.5),
            );
            ui.label("Yb (white Y=100)");
            ui.add(
                egui::DragValue::new(&mut self.appearance_conditions.background_luminance)
                    .range(1.0..=100.0)
                    .speed(0.25),
            );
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
        ui.checkbox(&mut self.appearance_conditions.discount_illuminant, "Full illuminant discount (D=1)");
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
            if ui.button("Copy spectral appearance receipt").clicked() {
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
                let r = ui.selectable_value(&mut self.active, slot, text);
                #[cfg(test)]
                {
                    self.hits.slots[slot.index()] = Some(r.rect);
                }
            }
        });
        let slot = self.active;
        let i = slot.index();
        ui.push_id(("spectral import",i),|ui|{
            ui.strong(slot.label());ui.label(slot.help());
            let d=&mut self.drafts[i];
            if ui.button("Choose local CSV").clicked(){
                if let Some((path,name))=crate::files::pick_path("Import local spectral CSV"){
                    d.path=path.to_string_lossy().into_owned();d.selected_path=Some(path);
                    if d.name.trim().is_empty(){d.name=name.chars().take(64).collect();}
                }
            }
            if field(ui,"File path (local only)",&mut d.path,4096).changed(){d.selected_path=None;}
            field(ui,"Source label",&mut d.name,64);
            if slot.reflectance(){
                ui.label("Declare reflectance source");
                ui.horizontal_wrapped(|ui|{
                    ui.selectable_value(&mut d.origin,Origin::Declared,"Declared measured values");
                    ui.selectable_value(&mut d.origin,Origin::Synthetic,"Authored synthetic exercise");
                });
                ui.label("Reported geometry");select(ui,"geometry",&mut d.geometry,&Geometry::ALL,Geometry::label);
                ui.label("Backing");select(ui,"backing",&mut d.backing,&Backing::ALL,Backing::label);
                ui.label("UV");select(ui,"uv",&mut d.uv,&Uv::ALL,Uv::label);
                field(ui,"Same specific instrument/setup, reference, aperture and finish ID",&mut d.setup,96);
                ui.checkbox(&mut d.confirmed,"Confirm bounded opaque passive nonfluorescent, non-emissive reflectance");
            }
            ui.label("Editing the draft does not replace an admitted table. Import explicitly; a failed replacement preserves the old receipt.");
            let import=ui.button("Import / replace admitted CSV");
            #[cfg(test)]{self.hits.import=Some(import.rect);}
            if import.clicked(){
                let notice=match self.import(slot){
                    Ok(())=>"Admitted replacement. Calculate the new pair explicitly.".into(),
                    Err(e)=>e,
                };
                self.notice[i]=Some(notice);
            }
            let clear=ui.button("Clear this source");
            #[cfg(test)]{self.hits.clear=Some(clear.rect);}
            if clear.clicked(){self.clear(slot);}
            if let Some(n)=&self.notice[i]{ui.label(n);}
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
            if ui.button("Copy spectral calculation receipt").clicked() {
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
        if self.lights.iter().any(Option::is_some) {
            ui.label("SPD shape diagrams only: reference amber, alternate cyan; each displayed with its own maximum as 1 (actual import units retained).");
            let rect = plot_rect(ui);
            for (i, s) in self.lights.iter().enumerate() {
                if let Some(s) = s {
                    plot(ui, rect, s.values(), s.values().iter().copied().fold(0.0_f64, f64::max), colors(i));
                }
            }
        }
        for (i, o) in self.observers.iter().enumerate() {
            let Some(o) = o else { continue };
            ui.label(if i == 0 {
                "Reference matching functions: x red, y green, z blue; common display scale."
            } else {
                "Alternate matching functions: x red, y green, z blue; common display scale."
            });
            let rect = plot_rect(ui);
            let max = o.values().iter().flatten().copied().fold(0.0_f64, f64::max);
            for (j, c) in
                [Color32::from_rgb(252, 115, 104), Color32::from_rgb(121, 231, 141), Color32::from_rgb(116, 161, 255)]
                    .into_iter()
                    .enumerate()
            {
                let vals = std::array::from_fn(|i| o.values()[i][j]);
                plot(ui, rect, &vals, max, c);
            }
        }
    }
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
    if !max.is_finite() || max <= 0.0 {
        return;
    }
    let points: Vec<Pos2> = values
        .iter()
        .enumerate()
        .map(|(i, v)| {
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
                confirmed: true,
                origin: Origin::Synthetic,
                ..Default::default()
            };
            resolution_frame(&ctx, &mut s, vec![]);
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
            confirmed: true,
            origin: Origin::Synthetic,
            ..Default::default()
        };
        resolution_frame(&ctx, &mut s, vec![]);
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
                confirmed: true,
                origin: Origin::Synthetic,
                ..Default::default()
            };
            resolution_frame(&ctx, &mut s, vec![]);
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
                confirmed: true,
                origin: Origin::Synthetic,
                ..Default::default()
            };
            frame(&mut s, vec![]);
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
        std::fs::write(&valid, &files[2]).unwrap();
        s.drafts[3].path = valid.to_string_lossy().into_owned();
        frame(&mut s, vec![]);
        let p = s.hits.import.unwrap().center();
        click(&mut s, p);
        assert!(
            s.report.is_none()
                && s.appearance_report.is_none()
                && s.samples.iter().all(Option::is_some)
                && s.observers.iter().all(Option::is_some)
        );
        let p = s.hits.calculate.unwrap().center();
        click(&mut s, p);
        assert_eq!(s.report.unwrap().light.unwrap().unwrap().response_l2, 0.0);
        let p = s.hits.clear.unwrap().center();
        click(&mut s, p);
        assert!(s.lights[1].is_none() && s.report.is_none() && s.appearance_report.is_none());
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
                confirmed: true,
                origin: Origin::Synthetic,
                ..Default::default()
            };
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
    }
}
