//! Optional visible-only Stokes redistribution on a passive numerical
//! base. Current calculated spectrum is borrowed, never modified.
use egui::{Color32, Sense, Stroke, Ui, pos2, vec2};
use menrva_core::{
    munsell::spectral::{Illuminant, Observer, Official},
    pigment_mixture::{
        FIRST_NM, N, STEP_NM, Spectrum,
        fluorescence::{self as lab, Band, Comparison, Display, Light, RadiancePreview, Response, Settings},
    },
    tr,
};
const IN: Color32 = Color32::from_gray(128);
const ELASTIC: Color32 = Color32::from_rgb(88, 169, 212);
const EMITTED: Color32 = Color32::from_rgb(229, 167, 86);
const TOTAL: Color32 = Color32::from_rgb(119, 191, 137);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Base {
    #[default]
    Uniform,
    Current,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Source {
    #[default]
    Flat,
    D65,
}
#[derive(Clone, Debug, PartialEq)]
struct Key {
    settings: Settings,
    base: Spectrum,
    base_kind: Base,
    source: Source,
}
struct Ready {
    key: Key,
    result: Result<Comparison, lab::Error>,
}
pub(super) struct FluorescencePanel {
    enabled: bool,
    settings: Settings,
    base: Base,
    uniform: f64,
    source: Source,
    result: Option<Ready>,
    preview: Option<Result<RadiancePreview, lab::Error>>,
    #[cfg(test)]
    rebuilds: [usize; 2],
    #[cfg(test)]
    buttons: [Option<egui::Rect>; 7],
}
impl Default for FluorescencePanel {
    fn default() -> Self {
        Self {
            enabled: false,
            settings: Settings::default(),
            base: Base::Uniform,
            uniform: 0.25,
            source: Source::Flat,
            result: None,
            preview: None,
            #[cfg(test)]
            rebuilds: [0; 2],
            #[cfg(test)]
            buttons: [None; 7],
        }
    }
}
impl FluorescencePanel {
    #[cfg(test)]
    pub(super) fn button_rect(&self, i: usize) -> Option<egui::Rect> {
        self.buttons.get(i).copied().flatten()
    }
    #[cfg(test)]
    pub(super) fn evidence(
        &self,
    ) -> (Option<&Result<Comparison, lab::Error>>, Option<Result<RadiancePreview, lab::Error>>, [usize; 2]) {
        (self.result.as_ref().map(|r| &r.result), self.preview, self.rebuilds)
    }
    fn clear(&mut self) {
        self.result = None;
        self.preview = None;
    }
    fn refresh(
        &mut self,
        current: Option<&Spectrum>,
        light: Option<&Illuminant>,
        observer: Option<&Observer>,
    ) -> Result<(), &'static str> {
        let base = match self.base {
            Base::Uniform => [self.uniform; N],
            Base::Current => match current {
                Some(v) => *v,
                None => {
                    self.clear();
                    return Err(tr(
                        "Calculate a current passive spectral mixture first; no previous spectrum or uniform fallback is used.",
                    ));
                }
            },
        };
        let official = light.filter(|l| l.receipt().official() == Some(Official::D65));
        if self.source == Source::D65 && official.is_none() {
            self.clear();
            return Err(tr(
                "Import the exact original CIE D65 table above, or explicitly choose synthetic flat incident light.",
            ));
        }
        let key = Key { settings: self.settings, base, base_kind: self.base, source: self.source };
        // The official light branch admits only one exact standard byte
        // identity; no replacement or arbitrary label can alter its result.
        if self.result.as_ref().is_none_or(|r| r.key != key) {
            let source = match self.source {
                Source::Flat => Light::synthetic(&[1.; N]),
                Source::D65 => official.ok_or(lab::Error::Standard).and_then(Light::d65),
            };
            let result = source.and_then(|l| lab::compare(&key.base, &l, key.settings));
            self.result = Some(Ready { key, result });
            self.preview = None;
            #[cfg(test)]
            {
                self.rebuilds[0] += 1;
            }
        }
        if self.source != Source::D65 {
            self.preview = None;
            return Ok(());
        }
        if let (Some(Ready { result: Ok(r), .. }), Some(o)) =
            (&self.result, observer.filter(|o| o.verified_cie() == Some(Official::Cie1931)))
        {
            // The only admitted observer is the existing exact original
            // byte identity. A changed optical result clears this cache.
            if self.preview.is_none() {
                self.preview = Some(lab::preview(r, o));
                #[cfg(test)]
                {
                    self.rebuilds[1] += 1;
                }
            }
        } else {
            self.preview = None;
        }
        Ok(())
    }
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        current: Option<&Spectrum>,
        light: Option<&Illuminant>,
        observer: Option<&Observer>,
    ) {
        let enable = ui.checkbox(&mut self.enabled, tr("Explore visible fluorescence (virtual photon budget)"));
        #[cfg(test)]
        {
            self.buttons = [None; 7];
            self.buttons[0] = Some(enable.rect);
        }
        if !self.enabled {
            self.clear();
            return;
        }
        ui.small(tr("Add a hypothetical longer-wavelength emission to an independently passive base by redirecting a share of otherwise unreturned input. This is a visible-band numerical exercise, not a fluorescent pigment, overlying physical layer, curing, real optical brightener or RGB conversion."));
        ui.horizontal_wrapped(|ui| {
            let uniform = ui.selectable_value(&mut self.base, Base::Uniform, tr("Uniform virtual passive base"));
            let current = ui.selectable_value(&mut self.base, Base::Current, tr("Current calculated passive film"));
            #[cfg(test)]
            {
                self.buttons[1] = Some(uniform.rect);
                self.buttons[2] = Some(current.rect);
            }
            #[cfg(not(test))]
            let _ = (uniform, current);
        });
        if self.base == Base::Uniform {
            ui.add(egui::Slider::new(&mut self.uniform, 0.0..=1.).text(tr("Uniform base reflectance")));
        } else {
            ui.small(tr("Uses the exact current calculated passive spectrum, not a real fluorescence property of that source. Recalculation is required after the parent mixture expires."));
        }
        ui.horizontal_wrapped(|ui| {
            let flat = ui.selectable_value(&mut self.source, Source::Flat, tr("Synthetic flat visible light"));
            let d65 = ui.selectable_value(&mut self.source, Source::D65, tr("Exact admitted D65 (visible samples)"));
            #[cfg(test)]
            {
                self.buttons[3] = Some(flat.rect);
                self.buttons[4] = Some(d65.rect);
            }
            #[cfg(not(test))]
            let _ = (flat, d65);
        });
        ui.small(tr("On the same original unit incident-power basis, A receives the full selected visible source; B removes just the declared excitation band without renormalizing. All wavelengths outside 380–780 nm are omitted."));
        band(ui, tr("Excitation band (nm)"), &mut self.settings.excitation);
        band(ui, tr("Emission band (nm)"), &mut self.settings.emission);
        ui.small(tr("Both ranges are inclusive 5 nm grid codes. Every emission wavelength must be strictly longer than every excitation wavelength. Uniform emitted photon allocation across the chosen emission bins; no actual dye spectra or anti-Stokes process."));
        ui.add(
            egui::Slider::new(&mut self.settings.capture, 0.0..=1.)
                .text(tr("Redirect share of otherwise unreturned excitation")),
        );
        ui.add(egui::Slider::new(&mut self.settings.yield_fraction, 0.0..=1.).text(tr("Virtual escaped photon yield")));
        ui.horizontal_wrapped(|ui| {
            let off = ui.button(tr("Zero emission yield"));
            #[cfg(test)]
            {
                self.buttons[5] = Some(off.rect);
            }
            if off.clicked() {
                self.settings.yield_fraction = 0.;
            }
            let reset = ui.button(tr("Reset virtual fluorescence example"));
            #[cfg(test)]
            {
                self.buttons[6] = Some(reset.rect);
            }
            if reset.clicked() {
                self.settings = Settings::default();
                self.base = Base::Uniform;
                self.uniform = 0.25;
                self.source = Source::Flat;
            }
        });
        if let Err(message) = self.refresh(current, light, observer) {
            ui.colored_label(ui.visuals().warn_fg_color, message);
            return;
        }
        let Some(ready) = &self.result else { return };
        let r = match &ready.result {
            Ok(v) => v,
            Err(e) => {
                ui.colored_label(ui.visuals().warn_fg_color, error(*e));
                return;
            }
        };
        let peak = r
            .a()
            .incoming()
            .iter()
            .chain(r.a().outgoing())
            .chain(r.b().incoming())
            .chain(r.b().outgoing())
            .copied()
            .fold(0., f64::max);
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(IN, tr("Incident"));
            ui.colored_label(ELASTIC, tr("Elastic return"));
            ui.colored_label(EMITTED, tr("Emitted power"));
            ui.colored_label(TOTAL, tr("Combined outgoing"));
        });
        ui.small(format!("{} {:.6}", tr("Shared upper plot power per bin"), peak));
        ui.small(tr("Both spectra share this absolute vertical scale, not independent normalization. Combined power at a wavelength may exceed its incident bin, even though total power cannot exceed total incident."));
        ui.strong(tr("A · selected incident spectrum"));
        plot(ui, r.a(), peak);
        ui.strong(tr("B · same source with excitation band removed"));
        plot(ui, r.b(), peak);
        budget(ui, r.a().budget, r.b().budget);
        ui.small(tr("Excitation power is an intermediate budget, not additional incident power. Elastic + emitted + the two unreturned amounts account for input. Photon proxies use power × wavelength, with one shared constant omitted, not measured photon counts or pigment inventory."));
        match self.preview {
            None => {
                ui.small(tr("No standard spectral-power swatches unless the exact D65 source is selected and the exact CIE 1931 observer above is admitted."));
            }
            Some(Err(e)) => {
                ui.colored_label(ui.visuals().warn_fg_color, error(e));
            }
            Some(Ok(p)) => {
                ui.strong(tr("Numerical outgoing power · common original D65 white"));
                ui.small(tr("Relative XYZ uses the outgoing power directly, with the same original perfect-diffuser white and exposure in A and B. No second illuminant multiplication or passive-reflectance clipping. Out-of-display values are marked, not used as brush colors."));
                let [x, y, z] = p.original_white;
                ui.small(format!("{}: {x:.5}, {y:.5}, {z:.5}", tr("Original reference white XYZ")));
                ui.horizontal_wrapped(|ui| {
                    swatch(ui, tr("A elastic only"), p.elastic_a);
                    swatch(ui, tr("A elastic + emission"), p.total_a);
                    swatch(ui, tr("B combined outgoing"), p.total_b);
                });
                ui.small(tr("B is filtered without a new white adaptation. This is a controlled shared numerical reference, not a perceived color match."));
                ui.small(tr("No paint, material or palette is changed."));
            }
        }
        ui.hyperlink_to(
            tr("Daylight fluorescent watercolor appearance · Connors-Rowe et al. (2005)"),
            "https://cool.culturalheritage.org/jaic/articles/jaic44-02-002.html",
        );
        ui.hyperlink_to(
            tr("Daylight fluorescent artists’ paint measurements · Reiß et al. (2022)"),
            "https://doi.org/10.1186/s40494-022-00812-4",
        );
    }
}
fn error(e: lab::Error) -> &'static str {
    match e {
        lab::Error::Base => tr("The base must be a finite passive reflectance spectrum."),
        lab::Error::Light => tr("Invalid nonnegative incident power spectrum."),
        lab::Error::Bands => {
            tr("Use valid inclusive 5 nm grid bands; the entire emission range must follow the excitation range.")
        }
        lab::Error::Strength => tr("Use a finite redirect share from 0 to 1."),
        lab::Error::Yield => tr("Use a finite virtual escaped photon yield from 0 to 1."),
        lab::Error::Energy => tr("The virtual photon and radiant-power budgets did not close."),
        lab::Error::Standard => tr("Exact original D65 and CIE 1931 2° inputs are required for these swatches."),
        lab::Error::Display => tr("The numerical outgoing-power display conversion refused the result."),
    }
}
fn band(ui: &mut Ui, label: &str, b: &mut Band) {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        ui.add(egui::Slider::new(&mut b.first, FIRST_NM..=780).step_by(f64::from(STEP_NM)).text(tr("First")));
        ui.add(egui::Slider::new(&mut b.last, FIRST_NM..=780).step_by(f64::from(STEP_NM)).text(tr("Last")));
    });
}
fn plot(ui: &mut Ui, r: &Response, peak: f64) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(1., 540.), 108.), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 1., ui.visuals().extreme_bg_color);
    let at = |i: usize, v: f64| {
        pos2(
            rect.left() + rect.width() * i as f32 / (N - 1) as f32,
            rect.bottom() - rect.height() * (v / peak.max(f64::MIN_POSITIVE)) as f32,
        )
    };
    for (s, color) in [(r.incoming(), IN), (r.elastic(), ELASTIC), (r.emitted(), EMITTED), (r.outgoing(), TOTAL)] {
        for (i, pair) in s.windows(2).enumerate() {
            painter.line_segment([at(i, pair[0]), at(i + 1, pair[1])], Stroke::new(1.5, color));
        }
    }
}
fn budget(ui: &mut Ui, a: lab::Budget, b: lab::Budget) {
    egui::Grid::new("visible-fluorescence-budget").striped(true).show(ui, |ui| {
        ui.label(tr("Relative budget"));
        ui.strong("A");
        ui.strong("B");
        ui.end_row();
        for (label, x, y) in [
            (tr("Incident power"), a.incident, b.incident),
            (tr("Elastic power"), a.elastic, b.elastic),
            (tr("Excitation power"), a.excitation, b.excitation),
            (tr("Emitted power"), a.emitted, b.emitted),
            (tr("Other unreturned"), a.other_unreturned, b.other_unreturned),
            (tr("Excitation unreturned"), a.excitation_unreturned, b.excitation_unreturned),
            (tr("Combined outgoing"), a.returned, b.returned),
            (tr("Excitation photon proxy"), a.excitation_photons, b.excitation_photons),
            (tr("Emission photon proxy"), a.emitted_photons, b.emitted_photons),
        ] {
            ui.label(label);
            ui.monospace(format!("{x:.8}"));
            ui.monospace(format!("{y:.8}"));
            ui.end_row();
        }
    });
}
fn swatch(ui: &mut Ui, label: &str, d: Display) {
    ui.vertical(|ui| {
        ui.small(label);
        let [r, g, b] = [16, 8, 0].map(|shift| ((d.rgb >> shift) & 255) as u8);
        let (rect, _) = ui.allocate_exact_size(vec2(84., 32.), Sense::hover());
        ui.painter().rect_filled(rect, 2., Color32::from_rgb(r, g, b));
        ui.monospace(format!("#{:06X}", d.rgb));
        let [x, y, z] = d.xyz;
        ui.small(format!("XYZ: {x:.3}, {y:.3}, {z:.3}"));
        let [r, g, b] = d.linear_srgb;
        ui.small(format!("{}: {r:.4}, {g:.4}, {b:.4}", tr("Linear sRGB")));
        if !d.in_gamut {
            ui.small(tr("Clipped display only"));
        }
    });
}
