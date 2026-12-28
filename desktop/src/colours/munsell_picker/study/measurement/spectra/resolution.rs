//! Explicit held-out wavelength experiment on one admitted sample. Nothing
//! here replaces a source receipt, estimates an unmeasured spectrum, changes
//! spectral conditions, relights the atlas, or commits a brush/color.
use super::*;
use menrva_core::munsell::spectral::{
    STEP_NM,
    grid_resolution::{self as grid, SamplingGrid, Study},
    sampled_metric_text, wavelengths,
};
use std::fmt::Write as _;

struct Report {
    slot: Slot,
    sample: Reflectance,
    light: Illuminant,
    observer: Observer,
    study: Study,
}
impl Report {
    fn current(&self, sample: Option<&Reflectance>, light: Option<&Illuminant>, observer: Option<&Observer>) -> bool {
        sample == Some(&self.sample) && light == Some(&self.light) && observer == Some(&self.observer)
    }
    fn text(&self) -> String {
        let s = &self.study;
        let mut out = format!(
            "Spectral grid sensitivity — original admitted 5 nm record vs a bounded linear holdout reconstruction\nSample slot: {}\n{}\nReference SPD unchanged:\n{}\nReference observer unchanged:\n{}\nNominal interval {} nm, interior phase {} nm, retained {}/{} exact samples; both 380 and 780 nm retained.\nA=original full record; B=reconstructed on same 5 nm integration grid.\n{}\n",
            self.slot.label(),
            self.sample.description(),
            self.light.receipt().description(),
            self.observer.receipt().description(),
            s.grid.spacing_nm(),
            s.grid.phase_nm(),
            s.reconstruction.retained_count(),
            N,
            s.comparison.description()
        );
        let pair = s.comparison;
        let _ = writeln!(
            out,
            "Raw sampled triples (white, A, B, B−A): {:?}; {:?}; {:?}; {:?}",
            pair.white, pair.a, pair.b, pair.delta
        );
        if let Some(c) = pair.cie {
            let _ = writeln!(
                out,
                "Raw common-white Lab A/B: {:?}; {:?}; ΔE00 {:.17e}; ΔE76 {:.17e}",
                c.a_lab, c.b_lab, c.de00, c.de76
            );
        }
        out.push_str(
            "nm\tretained exact?\toriginal fraction\tretained or bounded linear estimate\testimate minus original\n",
        );
        for (((nm, &retained), original), estimate) in wavelengths()
            .into_iter()
            .zip(&s.reconstruction.retained)
            .zip(self.sample.values())
            .zip(&s.reconstruction.values)
        {
            let _ = writeln!(out, "{nm}\t{retained}\t{original:.17e}\t{estimate:.17e}\t{:.17e}", estimate - original);
        }
        out.push_str("\nAll tested interior phases (same sample, same SPD/observer and 5 nm weighted sum)\nphase nm\tretained\tmax reflectance difference\tRMS reflectance difference\tresponse L2\tCIE DE00 (only verified observer)\tCIE DE76\n");
        for p in &s.phases {
            let c = p.comparison;
            let colour = c
                .cie
                .map(|v| format!("{:.17e}\t{:.17e}", v.de00, v.de76))
                .unwrap_or_else(|| "unavailable\tunavailable".into());
            let _ = writeln!(
                out,
                "{}\t{}\t{:.17e}\t{:.17e}\t{:.17e}\t{colour}",
                p.grid.phase_nm(),
                p.retained_count,
                c.max_reflectance_delta,
                c.rms_reflectance_delta,
                c.response_l2
            );
        }
        out.push_str("Sensitivity to this finite admitted record only; not true high-resolution reflectance, instrument bandwidth/error, CIE correction or calibrated uncertainty. No new admitted spectral source.");
        out
    }
}

pub(super) struct ResolutionPanel {
    selected: Slot,
    stride: u16,
    phase: u16,
    report: Option<Report>,
    notice: Option<String>,
    #[cfg(test)]
    pub(super) evaluate_rect: Option<Rect>,
    #[cfg(test)]
    pub(super) next_rect: Option<Rect>,
    #[cfg(test)]
    pub(super) copy_rect: Option<Rect>,
}
impl Default for ResolutionPanel {
    fn default() -> Self {
        Self {
            selected: Slot::A,
            stride: 4,
            phase: 0,
            report: None,
            notice: None,
            #[cfg(test)]
            evaluate_rect: None,
            #[cfg(test)]
            next_rect: None,
            #[cfg(test)]
            copy_rect: None,
        }
    }
}
impl ResolutionPanel {
    fn changed(&mut self) {
        self.report = None;
        self.notice = None;
    }
    pub(super) fn source_changed(&mut self, slot: Slot) {
        if slot == self.selected || slot == Slot::ReferenceLight || slot == Slot::ReferenceObserver {
            self.changed();
        }
    }
    fn selected_sample<'a>(&self, samples: &'a [Option<Reflectance>; 2]) -> Option<&'a Reflectance> {
        match self.selected {
            Slot::A => samples.first()?.as_ref(),
            Slot::B => samples.get(1)?.as_ref(),
            _ => None,
        }
    }
    fn evaluate(&mut self, sample: Option<&Reflectance>, light: Option<&Illuminant>, observer: Option<&Observer>) {
        self.report = None;
        let outcome = (|| -> Result<Report, String> {
            let (sample, light, observer) = (
                sample.ok_or("Select one admitted reflectance")?,
                light.ok_or("Reference SPD not admitted")?,
                observer.ok_or("Reference observer not admitted")?,
            );
            let g =
                SamplingGrid::new(self.stride * STEP_NM, self.phase * STEP_NM).map_err(|e| e.message().to_owned())?;
            let study = grid::study(sample, light, observer, g).map_err(|e| e.message().to_owned())?;
            Ok(Report {
                slot: self.selected,
                sample: sample.clone(),
                light: light.clone(),
                observer: observer.clone(),
                study,
            })
        })();
        match outcome {
            Ok(v) => {
                self.report = Some(v);
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }
    #[cfg(test)]
    pub(super) fn fixture_study(&self) -> Option<&Study> {
        self.report.as_ref().map(|r| &r.study)
    }
    #[cfg(test)]
    pub(super) fn fixture_text(&self) -> Option<String> {
        self.report.as_ref().map(Report::text)
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        samples: &[Option<Reflectance>; 2],
        light: Option<&Illuminant>,
        observer: Option<&Observer>,
    ) {
        #[cfg(test)]
        {
            self.evaluate_rect = None;
            self.next_rect = None;
            self.copy_rect = None;
        }
        ui.label("How much would the current recorded reflectance change if you retained fewer wavelengths? One admitted A or B sample; the actual reference illuminant and observer remain on the same 5 nm grid.");
        ui.small("The original 5 nm values are the comparison reference, not unknown true 1 nm or continuous reflectance. Both exact endpoint readings are always retained. No extrapolation, bandwidth simulation, instrument uncertainty correction, or interpolation of the illuminant/observer.");
        let previous = (self.selected, self.stride, self.phase);
        ui.horizontal_wrapped(|ui| {
            for (i, slot) in [Slot::A, Slot::B].into_iter().enumerate() {
                let label =
                    format!("{} {}", if samples.get(i).is_some_and(Option::is_some) { "✓" } else { "○" }, slot.label());
                ui.selectable_value(&mut self.selected, slot, label);
            }
        });
        ui.add(
            egui::Slider::new(&mut self.stride, 1..=grid::MAX_SPACING_NM / STEP_NM)
                .text("Nominal interval (5 nm steps)"),
        );
        self.phase = self.phase.min(self.stride - 1);
        ui.horizontal_wrapped(|ui| {
            if self.stride > 1 {
                ui.add(egui::Slider::new(&mut self.phase, 0..=self.stride - 1).text("Interior phase (5 nm steps)"));
            }
            let next = ui.add_enabled(self.stride > 1, egui::Button::new("Next phase"));
            #[cfg(test)]
            {
                self.next_rect = Some(next.rect);
            }
            if next.clicked() {
                self.phase = (self.phase + 1) % self.stride;
            }
        });
        if previous != (self.selected, self.stride, self.phase) {
            self.changed();
        }
        ui.label(format!(
            "Nominal interval {} nm · interior phase {} nm from 380; endpoint intervals may be shorter.",
            self.stride * STEP_NM,
            self.phase * STEP_NM
        ));
        let sample = self.selected_sample(samples);
        if let Some(sample) = sample {
            ui.small(sample.description());
        } else {
            ui.small("No admitted sample selected.");
        }
        if let (Some(l), Some(o)) = (light, observer) {
            ui.small(format!("Reference: {} · {}", l.receipt().name(), o.receipt().name()));
        }
        let ready = sample.is_some() && light.is_some() && observer.is_some();
        if !ready {
            ui.small("Requires one admitted sample, reference SPD and reference observer; no B/alternate condition required.");
        }
        let evaluate = ui.add_enabled(ready, egui::Button::new("Evaluate wavelength holdout"));
        #[cfg(test)]
        {
            self.evaluate_rect = Some(evaluate.rect);
        }
        if evaluate.clicked() {
            self.evaluate(sample, light, observer);
        }
        if let Some(e) = &self.notice {
            ui.label(e);
        }
        let Some(report) = &self.report else {
            return;
        };
        if !report.current(sample, light, observer) {
            ui.colored_label(ui.visuals().warn_fg_color,"Detached prior result; current admitted reference inputs differ. Evaluate again for the current sources.");
        }
        let s = &report.study;
        ui.strong(format!("Retained {} / {} original readings", s.reconstruction.retained_count(), N));
        graph(ui, &report.sample, s);
        ui.small("Amber: full original recorded fractions. Cyan: bounded linear estimate. Dots: the exact retained source readings.");
        ui.label("In the following numbers, A = full original source and B = reconstructed values on the same integration grid.");
        ui.label(s.comparison.description());
        ui.separator();
        ui.strong(format!("All {} tested phases on this record", s.phases.len()));
        if let Some(p) = s.worst_response() {
            ui.label(menrva_core::trf(
                "Largest relative-response L2 {0} at phase {1} nm (not a perceptual metric).",
                &[("0", &sampled_metric_text(p.comparison.response_l2, 7)), ("1", &p.grid.phase_nm())],
            ));
        }
        if let Some(p) = s.worst_rms() {
            ui.label(menrva_core::trf(
                "Largest sample RMS difference {0} at phase {1} nm.",
                &[("0", &sampled_metric_text(p.comparison.rms_reflectance_delta, 7)), ("1", &p.grid.phase_nm())],
            ));
        }
        if let Some(p) = s.worst_cie()
            && let Some(v) = p.comparison.cie
        {
            ui.label(menrva_core::trf(
                "Largest sampled ΔE00 {0} at phase {1} nm.",
                &[("0", &sampled_metric_text(v.de00, 7)), ("1", &p.grid.phase_nm())],
            ));
        } else {
            ui.small("No standardized ΔE00: exact CIE observer and suitable sampled white required.");
        }
        ui.collapsing("Per-phase numerical results", |ui| {
            for p in &s.phases {
                let c = p.comparison;
                let d = c
                    .cie
                    .map(|v| {
                        format!("ΔE00 {}; ΔE76 {}", sampled_metric_text(v.de00, 6), sampled_metric_text(v.de76, 6))
                    })
                    .unwrap_or_else(|| "CIE metrics unavailable".into());
                ui.small(menrva_core::trf(
                    "Phase {0} nm · {1} retained · max {2} · RMS {3} · response L2 {4} · {5}",
                    &[
                        ("0", &p.grid.phase_nm()),
                        ("1", &p.retained_count),
                        ("2", &sampled_metric_text(c.max_reflectance_delta, 6)),
                        ("3", &sampled_metric_text(c.rms_reflectance_delta, 6)),
                        ("4", &sampled_metric_text(c.response_l2, 6)),
                        ("5", &d),
                    ],
                ));
            }
        });
        ui.small("These are finite holdout comparisons of the actual record, not guaranteed error limits on unmeasured spectral details, tolerance claims or a CIE standard abridgement method. A retained narrow feature may still spread to nearby discarded bins during linear reconstruction.");
        let copy = ui.button("Copy wavelength holdout receipt");
        #[cfg(test)]
        {
            self.copy_rect = Some(copy.rect);
        }
        if copy.clicked() {
            ui.ctx().copy_text(report.text());
        }
    }
}
fn graph(ui: &mut Ui, sample: &Reflectance, s: &Study) {
    let (frame, _) = ui.allocate_exact_size(vec2(ui.available_width().max(80.), 104.), Sense::hover());
    ui.painter().rect_filled(frame, 3, Color32::from_rgb(32, 37, 42));
    let r = frame.shrink(5.);
    plot(ui, r, sample.values(), 1., colors(0));
    plot(ui, r, &s.reconstruction.values, 1., colors(1));
    for (i, (&keep, &value)) in s.reconstruction.retained.iter().zip(sample.values()).enumerate() {
        if keep {
            let p = pos2(r.left() + r.width() * i as f32 / (N - 1) as f32, r.bottom() - r.height() * value as f32);
            ui.painter().circle_filled(p, 2., Color32::WHITE);
        }
    }
}
