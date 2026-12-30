//! Detached 98% contrast worksheet; does not apply color or material.
use super::{EvaluatedSource, Report, receipt_number};
#[cfg(test)]
use egui::Rect;
use egui::{Color32, Sense, Shape, Stroke, Ui, pos2, vec2};
use menrva_core::{
    munsell::spectral::{Illuminant, Observer, Receipt},
    pigment_mixture::{
        self as mix, Mixture,
        hiding_contrast::{self as lab, Error, Input, Point, Reach, Study},
    },
    tr,
};
use std::fmt::Write;

const DARK: Color32 = Color32::from_rgb(92, 174, 180);
const LIGHT: Color32 = Color32::from_rgb(187, 190, 197);
const CONTRAST: Color32 = Color32::from_rgb(227, 167, 88);
const TARGET: Color32 = Color32::from_rgb(112, 183, 123);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Uniform,
    Current,
}
enum Source {
    Uniform { scattering_q: u32 },
    Current { mixture: Box<Mixture>, sources: Vec<EvaluatedSource>, light: Receipt, observer: Receipt },
}
impl Source {
    fn current(
        &self,
        mode: Mode,
        s: u32,
        current: Option<&Report>,
        light: Option<&Illuminant>,
        obs: Option<&Observer>,
    ) -> bool {
        match self {
            Self::Uniform { scattering_q } => mode == Mode::Uniform && s == *scattering_q,
            Self::Current { mixture, sources, light: old_light, observer } => {
                mode == Mode::Current
                    && current.is_some_and(|r| &r.mixture == mixture.as_ref() && &r.sources == sources)
                    && light.is_some_and(|l| l.receipt() == old_light)
                    && obs.is_some_and(|o| o.receipt() == observer)
            }
        }
    }
}
struct Loaded {
    source: Source,
    study: Study,
}
impl Loaded {
    fn text(&self) -> Result<String, std::fmt::Error> {
        let mut t = String::new();
        writeln!(
            &mut t,
            "menrva_hiding_contrast_98_model_v1\ncriterion_exact_ratio\t49/50\nscope\tmodel_milli_depth_bracket_not_measured_hiding_power_or_visibility"
        )?;
        let i = self.study.input;
        match &self.source {
            Source::Uniform { scattering_q } => {
                writeln!(
                    &mut t,
                    "source\tauthored_uniform_nonabsorbing_scattering_K0\nS_per_1024_virtual_inverse_length\t{scattering_q}\nreturned_quantity\tuniform_return_times_100_any_normalized_positive_weight"
                )?;
            }
            Source::Current { mixture, sources, light, observer } => {
                let p = mixture.protocol();
                writeln!(
                    &mut t,
                    "source\tevaluated_positive_volume_mixture\nreturned_quantity\tsampled_relative_Y_Yw100\n{}\n{}\nMedium: {}\nProtocol: {}",
                    p.origin().label(),
                    p.units().label(),
                    p.medium_state(),
                    p.method_id()
                )?;
                for (c, s) in mixture.components().iter().zip(sources) {
                    writeln!(
                        &mut t,
                        "Constituent: {} · volume fraction {}", // i18n: literal — canonical scientific source receipt.
                        c.pigment.name(),
                        receipt_number(c.volume_fraction)
                    )?;
                    t.push_str(&s.text());
                }
                writeln!(&mut t, "Light: {}\nObserver: {}", light.description(), observer.description())?;
                writeln!(&mut t, "nm\taggregate_K\taggregate_S")?;
                let c = mixture.coefficients();
                for ((nm, &k), &s) in mix::wavelengths().into_iter().zip(c.absorption()).zip(c.scattering()) {
                    writeln!(&mut t, "{nm}\t{}\t{}", receipt_number(k), receipt_number(s))?;
                }
            }
        }
        writeln!(
            &mut t,
            "dark_uniform_backing_permille\t{}\nlight_uniform_backing_permille\t{}\nmax_depth_milli\t{}",
            i.dark_permille, i.light_permille, i.max_depth_milli
        )?;
        match self.study.reach {
            Reach::Bracket { below, first } => {
                writeln!(
                    &mut t,
                    "outcome\tmodel_milli_depth_bracket\nnot_meeting_depth_milli\t{}\nfirst_meeting_depth_milli\t{}",
                    below.depth_milli, first.depth_milli
                )?;
            }
            Reach::OutsideCap { last } => {
                writeln!(&mut t, "outcome\tnot_reached_within_model_cap\ncap_milli_depth\t{}", last.depth_milli)?;
            }
        }
        writeln!(
            &mut t,
            "role\tdepth_milli\tdark_return_x100_or_Y\tlight_return_x100_or_Y\tcontrast_f64\texact_uniform_ratio_or_numerical_Y_predicate\tmeets_exact_49_over_50"
        )?;
        match self.study.reach {
            Reach::Bracket { below, first } => {
                Self::row(&mut t, "bracket_below", below)?;
                Self::row(&mut t, "bracket_first", first)?;
            }
            Reach::OutsideCap { last } => Self::row(&mut t, "cap", last)?,
        }
        for &p in &self.study.samples {
            Self::row(&mut t, "sample", p)?;
        }
        Ok(t)
    }
    fn row(t: &mut String, role: &str, p: Point) -> std::fmt::Result {
        let identity = p
            .exact
            .map_or_else(|| "exact_binary64_Y_comparison".to_owned(), |r| format!("{}/{}", r.numerator, r.denominator));
        writeln!(
            t,
            "{role}\t{}\t{}\t{}\t{}\t{identity}\t{}",
            p.depth_milli,
            receipt_number(p.dark),
            receipt_number(p.light),
            receipt_number(p.contrast),
            p.meets
        )
    }
}

#[cfg(test)]
#[derive(Default)]
struct Hits {
    enable: Option<Rect>,
    current: Option<Rect>,
    evaluate: Option<Rect>,
    copy: Option<Rect>,
    fields: [Option<egui::Id>; 4],
}
pub(super) struct HidingPanel {
    enabled: bool,
    mode: Mode,
    draft: Input,
    scattering_q: u32,
    loaded: Option<Loaded>,
    notice: Option<String>,
    #[cfg(test)]
    hits: Hits,
}
impl Default for HidingPanel {
    fn default() -> Self {
        let draft = Input::default();
        let s = 2048;
        let result = lab::uniform(draft, s).map(|study| Loaded { source: Source::Uniform { scattering_q: s }, study });
        Self::with_initial(draft, s, result)
    }
}
impl HidingPanel {
    fn with_initial(draft: Input, s: u32, result: Result<Loaded, Error>) -> Self {
        let (loaded, notice) = match result {
            Ok(loaded) => (Some(loaded), None),
            Err(error) => (None, Some(Self::error(error))),
        };
        Self {
            enabled: false,
            mode: Mode::Uniform,
            draft,
            scattering_q: s,
            loaded,
            notice,
            #[cfg(test)]
            hits: Hits::default(),
        }
    }
}
impl HidingPanel {
    #[cfg(test)]
    pub(super) fn fixture_enable_rect(&self) -> Option<Rect> {
        self.hits.enable
    }
    #[cfg(test)]
    pub(super) fn fixture_current_rect(&self) -> Option<Rect> {
        self.hits.current
    }
    #[cfg(test)]
    pub(super) fn fixture_evaluate_rect(&self) -> Option<Rect> {
        self.hits.evaluate
    }
    #[cfg(test)]
    pub(super) fn fixture_copy_rect(&self) -> Option<Rect> {
        self.hits.copy
    }
    #[cfg(test)]
    pub(super) fn fixture_study(&self) -> &Study {
        &self.loaded.as_ref().expect("admitted test study").study // i18n: literal — test diagnostic.
    }
    fn error(e: Error) -> String {
        match e {
            Error::Backings => tr("Use distinct ordered uniform backings, bright greater than dark"),
            Error::AlreadySimilar => tr("Uncoated supports already meet 98%; choose a discriminating pair"),
            Error::Depth => tr("Use a positive bounded maximum model depth"),
            Error::Scattering => tr("Uniform scattering outside the declared study range"),
            Error::BlackRequired => {
                tr("The source-backed spectral threshold search requires ideal black as the dark support")
            }
            Error::Standard => tr("Both exact original D65 and CIE 1931 2° tables must be admitted"),
            Error::BrightUndefined => {
                tr("A lighter-support return is zero, unordered or not finite; no contrast threshold is admitted")
            }
            Error::NumericalOrder => tr("Evaluated numerical threshold order contradicted the monotone domain"),
            Error::Optical(e) => return e.to_string(),
        }
        .into()
    }
    fn evaluate(&mut self, current: Option<&Report>, light: Option<&Illuminant>, observer: Option<&Observer>) {
        let result = (|| match self.mode {
            Mode::Uniform => Ok(Loaded {
                source: Source::Uniform { scattering_q: self.scattering_q },
                study: lab::uniform(self.draft, self.scattering_q).map_err(Self::error)?,
            }),
            Mode::Current => {
                let current =
                    current.ok_or_else(|| tr("Calculate a current positive-volume mixture first.").to_owned())?;
                let (Some(l), Some(o)) = (light, observer) else {
                    return Err(Self::error(Error::Standard));
                };
                let study = lab::spectral(self.draft, current.mixture.coefficients(), l, o).map_err(Self::error)?;
                Ok(Loaded {
                    source: Source::Current {
                        mixture: Box::new(current.mixture.clone()),
                        sources: current.sources.clone(),
                        light: l.receipt().clone(),
                        observer: o.receipt().clone(),
                    },
                    study,
                })
            }
        })();
        match result {
            Ok(r) => {
                self.loaded = Some(r);
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        current: Option<&Report>,
        light: Option<&Illuminant>,
        observer: Option<&Observer>,
    ) {
        let enable = ui.checkbox(&mut self.enabled, tr("Explore 98% hiding contrast (model thickness)"));
        #[cfg(test)]
        {
            self.hits = Hits::default();
            self.hits.enable = Some(enable.rect);
        }
        #[cfg(not(test))]
        let _ = enable;
        if !self.enabled {
            return;
        }
        ui.small(tr("Compare a uniform darker and lighter support under the same homogeneous diffuse film at each thickness. The historical 98% contrast criterion means darker return divided by lighter return reaches 49/50. It is a selected numerical target, not full opacity, visual detectability, or a calibrated hiding-power/spreading-rate test."));
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.mode, Mode::Uniform, tr("Exact uniform nonabsorbing scattering control"));
            let current =
                ui.selectable_value(&mut self.mode, Mode::Current, tr("Current calculated mixture with exact CIE Y"));
            #[cfg(test)]
            {
                self.hits.current = Some(current.rect);
            }
            #[cfg(not(test))]
            let _ = current;
        });
        if self.mode == Mode::Uniform {
            ui.small(tr("All spectral bands have the same authored K=0 and S. Return ×100 is independent of normalized positive spectral weighting; no CIE source is inferred."));
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Uniform virtual inverse-length scattering (per 1024)"));
                let _s = ui.add(egui::DragValue::new(&mut self.scattering_q).range(0..=lab::MAX_SCATTER_Q));
                #[cfg(test)]
                {
                    self.hits.fields[0] = Some(_s.id);
                }
            });
        } else {
            ui.small(tr("Use the current evaluated positive-volume K/S and exact original CIE D65/1931. The spectral thickness search admits ideal black as the darker support only; this gives a proven monotonic contrast domain even if some bands extinguish. No fallback to a synthetic weighting or nonblack spectral threshold."));
            if current.is_none() {
                ui.small(tr("No current calculated mixture."));
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Darker uniform support (per 1000)"));
            let _d = ui.add(egui::DragValue::new(&mut self.draft.dark_permille).range(0..=1000));
            ui.label(tr("Lighter uniform support (per 1000)"));
            let _l = ui.add(egui::DragValue::new(&mut self.draft.light_permille).range(0..=1000));
            ui.label(tr("Maximum film depth in thousandths of declared length"));
            let _m = ui.add(egui::DragValue::new(&mut self.draft.max_depth_milli).range(0..=lab::MAX_DEPTH_MILLI));
            #[cfg(test)]
            {
                self.hits.fields[1] = Some(_d.id);
                self.hits.fields[2] = Some(_l.id);
                self.hits.fields[3] = Some(_m.id);
            }
        });
        ui.small(tr("Distinct supports must not already meet 98% at zero thickness. Search bounded model depth up to 64 declared lengths on a 0.001 length grid. Undefined lighter return refuses rather than dividing by zero."));
        let run = ui.button(tr("Evaluate hiding contrast bracket"));
        #[cfg(test)]
        {
            self.hits.evaluate = Some(run.rect);
        }
        if run.clicked() {
            self.evaluate(current, light, observer);
        }
        if let Some(msg) = &self.notice {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                if self.loaded.is_some() {
                    format!("{}: {msg}", tr("Evaluated hiding comparison unchanged"))
                } else {
                    msg.clone()
                },
            );
        }
        let Some(loaded) = &self.loaded else { return };
        if self.draft != loaded.study.input
            || !loaded.source.current(self.mode, self.scattering_q, current, light, observer)
        {
            ui.small(tr("Draft or source changed. Curves, threshold and Copy retain the previously admitted inputs until Evaluate succeeds."));
        }
        ui.separator();
        ui.strong(tr("Evaluated hiding comparison (frozen)"));
        let r = &loaded.study;
        let i = r.input;
        match &loaded.source {
            Source::Uniform { scattering_q } => {
                ui.monospace(format!("{} K=0 · S={scattering_q}/1024", tr("Authored uniform virtual source")));
            }
            Source::Current { mixture, sources, light, observer } => {
                ui.small(mixture.protocol().origin().label());
                ui.small(mixture.protocol().units().label());
                for (c, s) in mixture.components().iter().zip(sources) {
                    ui.small(format!(
                        "{} · {} {}",
                        c.pigment.name(),
                        tr("Volume fraction"),
                        receipt_number(c.volume_fraction)
                    ));
                    s.show(ui);
                }
                ui.small(light.description());
                ui.small(observer.description());
            }
        }
        ui.monospace(format!(
            "{} {}/1000 · {} {}/1000 · {} {}/1000",
            tr("Evaluated darker support"),
            i.dark_permille,
            tr("Evaluated lighter support"),
            i.light_permille,
            tr("Evaluated maximum depth"),
            i.max_depth_milli
        ));
        match r.reach {
            Reach::Bracket { below, first } => {
                ui.strong(tr("98% bracket found on the model depth grid"));
                point_label(ui, tr("Adjacent below target"), below);
                point_label(ui, tr("First grid depth meeting target"), first);
                ui.small(tr("The threshold lies in this model grid bracket; no exact continuous physical hiding thickness or uncertainty is claimed."));
            }
            Reach::OutsideCap { last } => {
                ui.colored_label(ui.visuals().warn_fg_color, tr("98% not reached within the bounded model depth"));
                point_label(ui, tr("At evaluated maximum depth"), last);
                ui.small(tr("No extrapolated thickness or infinite-depth guarantee. Membership uses the unrounded exact uniform ratio or the exact comparison of represented numerical Y values, never the formatted percentage."));
            }
        }
        diagram(ui, r);
        ui.horizontal_wrapped(|ui| {
            for (label, color) in [
                (tr("Darker return / 100"), DARK),
                (tr("Lighter return / 100"), LIGHT),
                (tr("Contrast ratio"), CONTRAST),
                (tr("98% contrast target"), TARGET),
            ] {
                let (rect, _) = ui.allocate_exact_size(vec2(14., 7.), Sense::hover());
                ui.painter().rect_filled(rect, 0., color);
                ui.label(label);
            }
        });
        ui.small(tr("All three model quantities share a normalized 0–1 plot. The 98% line applies only to the contrast curve. The plot samples depth; separate calculation supplies the adjacent integer-depth threshold bracket."));
        let copy = ui.button(tr("Copy evaluated hiding contrast (TSV)"));
        #[cfg(test)]
        {
            self.hits.copy = Some(copy.rect);
        }
        if copy.clicked() {
            match loaded.text() {
                Ok(text) => ui.ctx().copy_text(text),
                Err(error) => {
                    ui.colored_label(ui.visuals().warn_fg_color, error.to_string());
                }
            }
        }
        ui.small(tr("No physical drawdown, substrate roughness, gloss, illumination geometry, spread area, drying, calibration, or measurement uncertainty is represented. Equal source films and the ideal homogeneous model are assumed. No claim of compliance with a hiding-power standard or observer threshold."));
        ui.hyperlink_to(
            tr("Bruce · historical photometric hiding contrast criterion, p. 177"),
            "https://nvlpubs.nist.gov/nistpubs/nbstechnologic/nbstechnologicpaperT306.pdf",
        );
    }
}
fn point_label(ui: &mut Ui, label: &str, p: Point) {
    ui.monospace(format!(
        "{label} · {}/1000 · {:.9}% · {}",
        p.depth_milli,
        100. * p.contrast,
        if p.meets { tr("Meets target") } else { tr("Below target") }
    ));
    if let Some(r) = p.exact {
        ui.monospace(format!("{} {}/{}", tr("Exact uniform contrast ratio"), r.numerator, r.denominator));
    }
}
fn diagram(ui: &mut Ui, r: &Study) {
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(0., 560.), 174.), Sense::hover());
    let rect = outer.shrink(8.);
    if !rect.is_positive() {
        return;
    }
    let p = ui.painter().with_clip_rect(outer);
    let x = |depth: u32| rect.left() + rect.width() * depth as f32 / r.input.max_depth_milli as f32;
    let y = |v: f64| rect.bottom() - rect.height() * v as f32;
    p.line_segment([pos2(rect.left(), y(0.98)), pos2(rect.right(), y(0.98))], Stroke::new(1., TARGET));
    type Curve = (Color32, fn(&Point) -> f64);
    let curves: [Curve; 3] = [(DARK, |p| p.dark / 100.), (LIGHT, |p| p.light / 100.), (CONTRAST, |p| p.contrast)];
    for (color, value) in curves {
        let points = r.samples.iter().map(|p| pos2(x(p.depth_milli), y(value(p)))).collect::<Vec<_>>();
        p.add(Shape::line(points, Stroke::new(2., color)));
    }
    ui.monospace(format!(
        "{} 0 – {}/1000 · {} 0–1",
        tr("Depth / declared length"),
        r.input.max_depth_milli,
        tr("Normalized return or contrast")
    ));
}
#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, RawInput,
        accesskit::{Action, ActionData, ActionRequest, TreeId},
    };
    #[test]
    fn native_hiding_contrast_actual_curves_exact_cap_and_refused_draft() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 2300.));
        let mut p = HidingPanel::default();
        let mut time = 0.;
        let mut frame = |p: &mut HidingPanel, events| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui, None, None, None)
                });
            out.textures_delta.clear();
            out
        };
        let click =
            |p: &mut HidingPanel, at: Pos2, frame: &mut dyn FnMut(&mut HidingPanel, Vec<Event>) -> FullOutput| {
                assert!(screen.contains(at));
                let pointer = |pressed| {
                    vec![
                        Event::PointerMoved(at),
                        Event::PointerButton {
                            pos: at,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ]
                };
                let _ = frame(p, pointer(true));
                let out = frame(p, pointer(false));
                let _ = frame(p, vec![]);
                out
            };
        let set = |p: &mut HidingPanel,
                   field: usize,
                   value: u32,
                   frame: &mut dyn FnMut(&mut HidingPanel, Vec<Event>) -> FullOutput| {
            let id = p.hits.fields[field].unwrap();
            let _ = frame(
                p,
                vec![Event::AccessKitActionRequest(ActionRequest {
                    action: Action::SetValue,
                    target_tree: TreeId::ROOT,
                    target_node: id.accesskit_id(),
                    data: Some(ActionData::NumericValue(f64::from(value))),
                })],
            );
            let _ = frame(p, vec![]);
        };
        let run = |p: &mut HidingPanel, frame: &mut dyn FnMut(&mut HidingPanel, Vec<Event>) -> FullOutput| {
            let at = p.hits.evaluate.unwrap().center();
            click(p, at, frame)
        };
        let copy = |p: &mut HidingPanel, frame: &mut dyn FnMut(&mut HidingPanel, Vec<Event>) -> FullOutput| {
            let at = p.hits.copy.unwrap().center();
            click(p, at, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|c| match c {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .unwrap()
        };
        let _ = frame(&mut p, vec![]);
        let at = p.hits.enable.unwrap().center();
        click(&mut p, at, &mut frame);
        let out = frame(&mut p, vec![]);
        let paths = |o: &FullOutput| -> Vec<(Pos2, Pos2)> {
            o.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Path(p) if p.points.len() == 129 => Some((p.points[0], p.points[128])),
                    _ => None,
                })
                .collect()
        };
        let ps = paths(&out);
        assert_eq!(ps.len(), 3);
        assert!(ps.iter().all(|(a, b)| a.x < b.x));
        assert_eq!(ps[0].0, ps[2].0); // Black and zero-depth contrast both 0.
        assert!(ps[0].0.y > ps[1].0.y);
        assert_eq!(ps[0].1, ps[2].1); // Pure scattering on white returns exactly 1.
        let first = copy(&mut p, &mut frame);
        assert!(first.contains("not_meeting_depth_milli\t24499\nfirst_meeting_depth_milli\t24500\n"));
        assert!(first.lines().any(|l| l.starts_with("bracket_first\t24500\t") && l.contains("\t49/50\ttrue")));
        set(&mut p, 0, 178, &mut frame);
        set(&mut p, 1, 200, &mut frame);
        set(&mut p, 2, 800, &mut frame);
        assert_eq!(copy(&mut p, &mut frame), first);
        run(&mut p, &mut frame);
        let miss = copy(&mut p, &mut frame);
        assert!(miss.contains("outcome\tnot_reached_within_model_cap\n"));
        let Reach::OutsideCap { last } = p.loaded.as_ref().unwrap().study.reach else {
            panic!("no crossing");
        };
        assert!((last.contrast - 0.9799649386).abs() < 1e-10 && !last.meets);
        set(&mut p, 0, 192, &mut frame);
        run(&mut p, &mut frame);
        let hit = copy(&mut p, &mut frame);
        assert!(hit.contains("not_meeting_depth_milli\t59396\nfirst_meeting_depth_milli\t59397\n"));
        set(&mut p, 1, 800, &mut frame);
        run(&mut p, &mut frame);
        assert!(p.notice.is_some());
        assert_eq!(copy(&mut p, &mut frame), hit);
        let at = p.hits.current.unwrap().center();
        click(&mut p, at, &mut frame);
        run(&mut p, &mut frame);
        assert!(p.notice.is_some()); // No current mixture or verified CIE.
        assert_eq!(copy(&mut p, &mut frame), hit);
    }

    #[test]
    fn default_failure_recovery_retention() {
        let i = Input::default();
        let p = HidingPanel::default();
        let expected = Loaded { source: Source::Uniform { scattering_q: 2048 }, study: lab::uniform(i, 2048).unwrap() };
        assert_eq!(p.loaded.as_ref().unwrap().study, expected.study);
        assert_eq!(p.loaded.as_ref().unwrap().text().unwrap(), expected.text().unwrap());
        assert!(p.notice.is_none());
        let mut q = HidingPanel::with_initial(i, 2048, Err(Error::Depth));
        assert!(q.loaded.is_none());
        assert_eq!(q.notice, Some(HidingPanel::error(Error::Depth)));
        q.enabled = true;
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| q.show(ui, None, None, None));
        assert!(q.hits.evaluate.is_some() && q.hits.copy.is_none());
        q.draft.max_depth_milli = 0;
        q.evaluate(None, None, None);
        assert!(q.loaded.is_none());
        q.draft = i;
        q.evaluate(None, None, None);
        assert_eq!(q.loaded.as_ref().unwrap().text().unwrap(), expected.text().unwrap());
        assert!(q.notice.is_none());
        q.draft.dark_permille = 1000;
        q.evaluate(None, None, None);
        assert!(q.notice.is_some());
        assert_eq!(q.loaded.as_ref().unwrap().text().unwrap(), expected.text().unwrap());
    }
}
