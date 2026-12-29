//! Detached coherent optical phase study using the existing exact CIE
//! source owners only for an optional numerical display. No paint action.
use egui::{Color32, Sense, Stroke, Ui, pos2, vec2};
use menrva_core::{
    munsell::spectral::{Illuminant, Observer, Official},
    pigment_mixture::{
        DisplayReference, N, Spectrum,
        coherent_film::{self as lab, Axis, Comparison, Input, Preview},
    },
    tr,
};
const A: Color32 = Color32::from_rgb(222, 174, 91);
const B: Color32 = Color32::from_rgb(91, 169, 212);

struct DisplayCache {
    input: Input,
    axis: Axis,
    light_sha: String,
    observer_sha: String,
    result: Result<[Preview; 2], lab::Error>,
}

#[derive(Default)]
pub(super) struct CoherentFilmPanel {
    enabled: bool,
    input: Input,
    axis: Axis,
    transmission: bool,
    result: Option<(Input, Result<Comparison, lab::Error>)>,
    display: Option<DisplayCache>,
    #[cfg(test)]
    rebuilds: [usize; 2],
    #[cfg(test)]
    preview_evaluations: usize,
    #[cfg(test)]
    buttons: [Option<egui::Rect>; 8],
}
#[cfg(test)]
pub(super) type Evidence<'a> =
    (Input, Option<&'a Result<Comparison, lab::Error>>, Option<Result<[Preview; 2], lab::Error>>, [usize; 2]);
impl CoherentFilmPanel {
    #[cfg(test)]
    pub(super) fn button_rect(&self, i: usize) -> Option<egui::Rect> {
        self.buttons.get(i).copied().flatten()
    }
    #[cfg(test)]
    pub(super) fn evidence(&self) -> Evidence<'_> {
        (self.input, self.result.as_ref().map(|(_, r)| r), self.display.as_ref().map(|r| r.result), self.rebuilds)
    }
    fn refresh(&mut self, light: Option<&Illuminant>, observer: Option<&Observer>) {
        if self.result.as_ref().is_none_or(|(old, _)| *old != self.input) {
            self.result = Some((self.input, lab::compare(self.input)));
            self.display = None;
            #[cfg(test)]
            {
                self.rebuilds[0] += 1;
            }
        }
        let (Some((_, Ok(result))), Some(light), Some(observer)) = (&self.result, light, observer) else {
            self.display = None;
            return;
        };
        if light.receipt().official() != Some(Official::D65) || observer.verified_cie() != Some(Official::Cie1931) {
            self.display = None;
            return;
        }
        let light_sha = light.receipt().sha256();
        let observer_sha = observer.receipt().sha256();
        if self.display.as_ref().is_none_or(|d| {
            d.input != self.input || d.axis != self.axis || d.light_sha != light_sha || d.observer_sha != observer_sha
        }) {
            // The admitted core comparison owns one film under both
            // angles. Only an exact equal-angle result is the same
            // spectral input to these authenticated display references.
            // Keep distinct A/B swatch values and the original receipt
            // and axis cache gates; no preview on failed standard admission.
            let axis = self.axis;
            #[cfg(test)]
            let evaluations = &mut self.preview_evaluations;
            #[cfg(test)]
            {
                *evaluations += 1;
            }
            let result = lab::preview(result.a.axis(axis), light, observer).and_then(|a| {
                if result.a.incidence.to_bits() == result.b.incidence.to_bits() {
                    Ok([a, a])
                } else {
                    #[cfg(test)]
                    {
                        *evaluations += 1;
                    }
                    lab::preview(result.b.axis(axis), light, observer).map(|b| [a, b])
                }
            });
            self.display = Some(DisplayCache {
                input: self.input,
                axis: self.axis,
                light_sha: light_sha.into(),
                observer_sha: observer_sha.into(),
                result,
            });
            #[cfg(test)]
            {
                self.rebuilds[1] += 1;
            }
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, light: Option<&Illuminant>, observer: Option<&Observer>) {
        let _enable = ui.checkbox(&mut self.enabled, tr("Explore coherent thin-film color (ideal optics)"));
        #[cfg(test)]
        {
            self.buttons = [None; 8];
            self.buttons[0] = Some(_enable.rect);
        }
        if !self.enabled {
            self.result = None;
            self.display = None;
            return;
        }
        ui.small(tr("One smooth transparent film between two lossless media; coherent multiple reflections inside it, not diffuse K/S films. The three constant indices and nanometer thickness describe only a virtual optical film, never a named pigment or actual paint."));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Incident medium index"));
            ui.add(egui::DragValue::new(&mut self.input.film.indices[0]).range(1.0..=4.).speed(0.01).max_decimals(4));
            ui.label(tr("Film index"));
            ui.add(egui::DragValue::new(&mut self.input.film.indices[1]).range(1.0..=4.).speed(0.01).max_decimals(4));
            ui.label(tr("Exit medium index"));
            ui.add(egui::DragValue::new(&mut self.input.film.indices[2]).range(1.0..=4.).speed(0.01).max_decimals(4));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Virtual film thickness (nm)"));
            ui.add(
                egui::DragValue::new(&mut self.input.film.thickness_nm)
                    .range(0.0..=lab::MAX_THICKNESS_NM)
                    .speed(0.5)
                    .max_decimals(3),
            );
            let zero = ui.button(tr("Absent film (0 nm)"));
            #[cfg(test)]
            {
                self.buttons[1] = Some(zero.rect);
            }
            if zero.clicked() {
                self.input.film.thickness_nm = 0.;
            }
            let reset = ui.button(tr("Reset coherent example"));
            #[cfg(test)]
            {
                self.buttons[2] = Some(reset.rect);
            }
            if reset.clicked() {
                self.input = Input::default();
                self.axis = Axis::Unpolarized;
                self.transmission = false;
            }
        });
        ui.horizontal_wrapped(|ui| {
            let [a, b] = &mut self.input.incidence;
            ui.label(tr("Incidence A from normal °"));
            ui.add(egui::DragValue::new(a).range(0.0..=lab::MAX_INCIDENCE).speed(0.1).max_decimals(3));
            ui.label(tr("Incidence B from normal °"));
            ui.add(egui::DragValue::new(b).range(0.0..=lab::MAX_INCIDENCE).speed(0.1).max_decimals(3));
            let equal = ui.button(tr("Match angle B to A"));
            #[cfg(test)]
            {
                self.buttons[3] = Some(equal.rect);
            }
            if equal.clicked() {
                *b = *a;
            }
        });
        ui.small(tr("This bounded model requires three real propagating directions with cosine at least 0.05. Near-critical, grazing and evanescent cases are refused instead of guessing their intensity. No absorbing, dispersive, rough or multilayer material."));
        ui.horizontal_wrapped(|ui| {
            for (i, (kind, name)) in [
                (Axis::S, tr("s polarization")),
                (Axis::P, tr("p polarization")),
                (Axis::Unpolarized, tr("Unpolarized mean power")),
            ]
            .into_iter()
            .enumerate()
            {
                let r = ui.selectable_value(&mut self.axis, kind, name);
                #[cfg(test)]
                {
                    self.buttons[4 + i] = Some(r.rect);
                }
                #[cfg(not(test))]
                let _ = (i, r);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.transmission, false, tr("Reflected spectrum"));
            let t = ui.selectable_value(&mut self.transmission, true, tr("Transmitted spectrum"));
            #[cfg(test)]
            {
                self.buttons[7] = Some(t.rect);
            }
            #[cfg(not(test))]
            let _ = t;
        });
        self.refresh(light, observer);
        let Some((_, result)) = &self.result else { return };
        let result = match result {
            Ok(v) => v,
            Err(e) => {
                ui.colored_label(ui.visuals().warn_fg_color, error(*e));
                return;
            }
        };
        for (label, film) in [(tr("Angle A"), &result.a), (tr("Angle B"), &result.b)] {
            ui.small(format!(
                "{label}: {:.3}° · {} {:.3}° · {} {:.3}°",
                film.incidence,
                tr("inside film"),
                film.refraction[0],
                tr("exit direction"),
                film.refraction[1]
            ));
        }
        let first = result.a.axis(self.axis);
        let second = result.b.axis(self.axis);
        let (a, b, ra, rb) = if self.transmission {
            (
                first.transmitted(),
                second.transmitted(),
                first.phase_average().transmitted,
                second.phase_average().transmitted,
            )
        } else {
            (first.reflected(), second.reflected(), first.phase_average().reflected, second.phase_average().reflected)
        };
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(A, tr("Coherent A"));
            ui.colored_label(B, tr("Coherent B"));
        });
        ui.small(tr("Absolute spectral power fraction 0–1 · 380–780 nm, 81 samples. Dashed lines are the separate uniform-phase reference at each angle. A and B always use the same thickness and indices."));
        plot(ui, a, b, ra, rb);
        ui.small(tr("The uniform-phase reference averages optical phase, independent of thickness. At zero thickness the coherent film disappears; the separate reference still represents the two interfaces. It is not a measured rough-film model."));
        ui.small(tr("At each sampled wavelength reflected plus transmitted power is one. The equal incoherent s/p input averages powers, not field amplitudes. Fine resonances can lie between the fixed wavelength samples. No fluorescence, subsurface scatter or colorimetric calibration."));

        match self.display.as_ref().map(|d| d.result) {
            None => {
                ui.small(tr("No standard display preview: import both exact CIE D65 and CIE 1931 2° inputs above. The spectral curves do not require those files."));
            }
            Some(Err(e)) => {
                ui.colored_label(ui.visuals().warn_fg_color, error(e));
            }
            Some(Ok([a, b])) => {
                ui.strong(tr("Numerical D65 / CIE 1931 spectral-power preview"));
                ui.small(tr("These swatches use a shared relative perfect-diffuser white to display the two directional power spectra. They are not a diffuse object-color or monitor prediction and cannot be applied to the brush."));
                preview(ui, tr("Angle A"), a);
                preview(ui, tr("Angle B"), b);
            }
        }
        ui.hyperlink_to(
            tr("Coherent film modeling · Schramm et al. (1997)"),
            "https://graphicsinterface.org/wp-content/uploads/gi1997-7.pdf",
        );
        ui.hyperlink_to(
            tr("Measured pearlescent coating angle dependence · Nadal and Early (2004)"),
            "https://doi.org/10.1002/col.10210",
        );
    }
}

fn error(e: lab::Error) -> &'static str {
    match e {
        lab::Error::Index => tr("Use three finite declared indices from 1 to 4."),
        lab::Error::Thickness => tr("Use a finite virtual thickness from 0 to 600 nm."),
        lab::Error::Incidence => tr("Use two finite incidence angles from 0° to 80°."),
        lab::Error::Propagation => tr(
            "At least one angle produces an unsupported near-critical or evanescent direction. Change the angle or indices; no spectral result is admitted.",
        ),
        lab::Error::Numerical => tr("The coherent power balance did not close within the bounded model."),
        lab::Error::Standard => tr("Exact original D65 and CIE 1931 2° tables are required."),
        lab::Error::Display => tr("The authenticated numerical display conversion refused the result."),
    }
}
fn plot(ui: &mut Ui, a: &Spectrum, b: &Spectrum, ra: f64, rb: f64) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(1., 540.), 146.), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 1., ui.visuals().extreme_bg_color);
    let at = |i: usize, power: f64| {
        pos2(rect.left() + rect.width() * i as f32 / (N - 1) as f32, rect.bottom() - rect.height() * power as f32)
    };
    for (s, reference, color) in [(a, ra, A), (b, rb, B)] {
        for i in (0..N - 1).step_by(4) {
            painter.line_segment([at(i, reference), at((i + 2).min(N - 1), reference)], Stroke::new(1., color));
        }
        for (i, (&left, &right)) in s.iter().zip(s.iter().skip(1)).enumerate() {
            painter.line_segment([at(i, left), at(i + 1, right)], Stroke::new(1.6, color));
        }
    }
}

fn preview(ui: &mut Ui, label: &str, p: Preview) {
    ui.group(|ui| {
        ui.strong(label);
        ui.horizontal_wrapped(|ui| {
            for (label, d) in [
                (tr("Coherent reflection"), p.reflected),
                (tr("Coherent transmission"), p.transmitted),
                (tr("Phase-average reflection"), p.phase_reflected),
                (tr("Phase-average transmission"), p.phase_transmitted),
            ] {
                swatch(ui, label, d);
            }
        });
    });
}
fn swatch(ui: &mut Ui, label: &str, d: DisplayReference) {
    ui.vertical(|ui| {
        ui.small(label);
        let [r, g, b] = [16, 8, 0].map(|shift| ((d.rgb >> shift) & 255) as u8);
        let (rect, _) = ui.allocate_exact_size(vec2(76., 32.), Sense::hover());
        ui.painter().rect_filled(rect, 2., Color32::from_rgb(r, g, b));
        ui.monospace(format!("#{:06X} · Y {:.3}", d.rgb, d.sampled.object[1]));
        if !d.in_gamut {
            ui.small(tr("Clipped display only"));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect};
    use lab::{Film, FilmSpectrum};

    struct View {
        ctx: Context,
        time: f64,
    }
    impl View {
        fn new() -> Self {
            let ctx = Context::default();
            crate::look::install_fonts(&ctx);
            Self { ctx, time: 0. }
        }
        fn frame(
            &mut self,
            panel: &mut CoherentFilmPanel,
            light: Option<&Illuminant>,
            observer: Option<&Observer>,
            events: Vec<Event>,
        ) {
            self.time += 1. / 60.;
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000., 1600.));
            let mut out = self.ctx.run_ui(
                RawInput { screen_rect: Some(screen), time: Some(self.time), events, ..Default::default() },
                |ui| panel.show(ui, light, observer),
            );
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
        }
        fn click(
            &mut self,
            panel: &mut CoherentFilmPanel,
            i: usize,
            light: Option<&Illuminant>,
            observer: Option<&Observer>,
        ) {
            let pos = panel.button_rect(i).unwrap().center();
            for pressed in [true, false] {
                self.frame(
                    panel,
                    light,
                    observer,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
            self.frame(panel, light, observer, vec![]);
        }
    }

    fn old_pair(input: Input) -> Comparison {
        Comparison {
            a: lab::spectrum(input.film, input.incidence[0]).unwrap(),
            b: lab::spectrum(input.film, input.incidence[1]).unwrap(),
        }
    }
    fn spectrum_bits(actual: &FilmSpectrum, old: &FilmSpectrum) {
        assert_eq!(actual.incidence.to_bits(), old.incidence.to_bits());
        assert_eq!(actual.refraction.map(f64::to_bits), old.refraction.map(f64::to_bits));
        for axis in Axis::ALL {
            let a = actual.axis(axis);
            let b = old.axis(axis);
            assert_eq!((*a.reflected()).map(f64::to_bits), (*b.reflected()).map(f64::to_bits));
            assert_eq!((*a.transmitted()).map(f64::to_bits), (*b.transmitted()).map(f64::to_bits));
            assert_eq!(a.phase_average().reflected.to_bits(), b.phase_average().reflected.to_bits());
            assert_eq!(a.phase_average().transmitted.to_bits(), b.phase_average().transmitted.to_bits());
        }
    }
    fn current_pair(p: &CoherentFilmPanel) -> Comparison {
        let (key, result) = p.result.as_ref().unwrap();
        assert_eq!(*key, p.input);
        let current = result.as_ref().unwrap();
        let former = old_pair(*key);
        spectrum_bits(&current.a, &former.a);
        spectrum_bits(&current.b, &former.b);
        former
    }
    #[test]
    fn native_coherent_match_nonzero_angle_keeps_exact_pair_and_no_unverified_preview() {
        let mut view = View::new();
        let mut p = CoherentFilmPanel {
            enabled: true,
            input: Input { incidence: [15., 50.], ..Input::default() },
            ..Default::default()
        };
        let mut light = String::from("wavelength_nm,relative_spd\n");
        let mut observer = String::from("wavelength_nm,x_bar,y_bar,z_bar\n");
        for nm in menrva_core::pigment_mixture::wavelengths() {
            light.push_str(&format!("{nm},1\n"));
            observer.push_str(&format!("{nm},0.9,1,0.7\n"));
        }
        let light = Illuminant::from_csv("D65 misleading name", light.as_bytes()).unwrap();
        let observer = Observer::from_csv("1931 misleading name", observer.as_bytes()).unwrap();
        view.frame(&mut p, Some(&light), Some(&observer), vec![]);
        current_pair(&p);
        assert_eq!(p.rebuilds, [1, 0]);
        assert_eq!(p.preview_evaluations, 0);
        view.click(&mut p, 3, Some(&light), Some(&observer));
        assert_eq!(p.input.incidence, [15., 15.]);
        let old = current_pair(&p);
        spectrum_bits(&old.a, &old.b);
        assert_eq!(p.rebuilds, [2, 0]);
        assert!(p.display.is_none());
        assert_eq!(p.preview_evaluations, 0);
        view.click(&mut p, 4, None, None);
        view.click(&mut p, 7, None, None);
        assert_eq!(p.rebuilds, [2, 0]);
        assert_eq!(p.preview_evaluations, 0);
        assert_eq!(p.axis, Axis::S);
        assert!(p.transmission);
        current_pair(&p);
        view.click(&mut p, 2, None, None);
        assert_eq!(p.input, Input::default());
        current_pair(&p);
        assert_eq!(p.rebuilds, [3, 0]);
        assert_eq!(p.preview_evaluations, 0);
    }

    fn assert_preview_bits(actual: Preview, old: Preview) {
        for (a, b) in [
            (actual.reflected, old.reflected),
            (actual.transmitted, old.transmitted),
            (actual.phase_reflected, old.phase_reflected),
            (actual.phase_transmitted, old.phase_transmitted),
        ] {
            assert_eq!(a.sampled.white.map(f64::to_bits), b.sampled.white.map(f64::to_bits));
            assert_eq!(a.sampled.object.map(f64::to_bits), b.sampled.object.map(f64::to_bits));
            assert_eq!(a.adapted_xyz.map(f64::to_bits), b.adapted_xyz.map(f64::to_bits));
            assert_eq!(a.linear_srgb.map(f64::to_bits), b.linear_srgb.map(f64::to_bits));
            assert_eq!((a.rgb, a.in_gamut), (b.rgb, b.in_gamut));
        }
    }

    #[test]
    #[ignore = "requires original local public CIE files (documented env paths)"]
    fn native_coherent_matched_angle_display_evaluates_once_with_exact_standard_receipt_and_refusal() {
        let paths = ["PROCRAFT_PIGMENT_D65_CSV", "PROCRAFT_PIGMENT_CMF_CSV"].map(|v| std::env::var_os(v).unwrap());
        let [light_bytes, observer_bytes] = paths.map(|v| std::fs::read(v).unwrap());
        let light = Illuminant::from_csv("Original D65", &light_bytes).unwrap();
        let observer = Observer::from_csv("Original 1931", &observer_bytes).unwrap();
        let mut view = View::new();
        let mut p = CoherentFilmPanel {
            enabled: true,
            input: Input { incidence: [15., 50.], ..Input::default() },
            ..Default::default()
        };
        let verify = |p: &CoherentFilmPanel| {
            let old = current_pair(p);
            let display = p.display.as_ref().unwrap();
            assert_eq!(display.input, p.input);
            assert_eq!(display.axis, p.axis);
            assert_eq!(display.light_sha, light.receipt().sha256());
            assert_eq!(display.observer_sha, observer.receipt().sha256());
            let actual = display.result.unwrap();
            let old_a = lab::preview(old.a.axis(p.axis), &light, &observer).unwrap();
            let old_b = lab::preview(old.b.axis(p.axis), &light, &observer).unwrap();
            assert_preview_bits(actual[0], old_a);
            assert_preview_bits(actual[1], old_b);
        };
        view.frame(&mut p, Some(&light), Some(&observer), vec![]);
        assert_eq!(p.preview_evaluations, 2);
        verify(&p);
        view.click(&mut p, 3, Some(&light), Some(&observer));
        assert_eq!(p.input.incidence, [15., 15.]);
        assert_eq!(p.preview_evaluations, 3);
        verify(&p);
        view.click(&mut p, 4, Some(&light), Some(&observer));
        assert_eq!(p.axis, Axis::S);
        assert_eq!(p.preview_evaluations, 4);
        verify(&p);
        view.click(&mut p, 7, Some(&light), Some(&observer));
        assert!(p.transmission);
        assert_eq!(p.preview_evaluations, 4);
        verify(&p);

        view.frame(&mut p, None, Some(&observer), vec![]);
        assert!(p.display.is_none());
        assert_eq!(p.preview_evaluations, 4);
        view.frame(&mut p, Some(&light), Some(&observer), vec![]);
        assert_eq!(p.preview_evaluations, 5);
        verify(&p);
        p.input.incidence[1] = 35.;
        view.frame(&mut p, Some(&light), Some(&observer), vec![]);
        assert_eq!(p.preview_evaluations, 7);
        verify(&p);

        p.input = Input { film: Film { indices: [4., 1., 4.], thickness_nm: 10. }, incidence: [45.; 2] };
        view.frame(&mut p, Some(&light), Some(&observer), vec![]);
        assert!(matches!(p.result.as_ref().map(|(_, r)| r), Some(Err(lab::Error::Propagation))));
        assert!(p.display.is_none());
        assert_eq!(p.preview_evaluations, 7);
        view.click(&mut p, 2, Some(&light), Some(&observer));
        assert_eq!(p.preview_evaluations, 9);
        verify(&p);
    }
}
