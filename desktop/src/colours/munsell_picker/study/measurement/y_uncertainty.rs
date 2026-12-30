//! Detached first-order Y→L* uncertainty study, for original XYZ inputs
//! only. Pair lifetime and native edit state are independent of the direct
//! scalar Lab uncertainty study and the ordinary A/B receipt.

use super::{DraftError, NumericRefusal, number, numeric_field};
use egui::Ui;
use menrva_core::{
    munsell::measurement::{
        Error as NumericError, Input, Measurement,
        y_uncertainty::{Declaration, Report, propagate},
    },
    tr, trf,
};

#[derive(Default)]
pub(super) struct State {
    open: bool,
    pair: Option<(Measurement, Measurement)>,
    fixed_yn: bool,
    values: [String; 3],
    refusals: [Option<NumericRefusal>; 3],
    generation: u64,
    #[cfg(test)]
    hits: Hits,
}
#[cfg(test)]
#[derive(Default)]
struct Hits {
    open: Option<egui::Rect>,
    fixed: Option<egui::Rect>,
    fields: [Option<egui::Rect>; 3],
    copy: Option<egui::Rect>,
}

impl State {
    fn clear_entries(&mut self) {
        self.fixed_yn = false;
        self.values = std::array::from_fn(|_| String::new());
        self.refusals = [None; 3];
        self.generation = self.generation.wrapping_add(1);
    }
    pub(super) fn clear_pair(&mut self) {
        if self.pair.take().is_some() {
            self.clear_entries();
        }
        #[cfg(test)]
        {
            self.hits = Hits::default();
        }
    }
    fn bind(&mut self, a: &Measurement, b: &Measurement) {
        if !self.pair.as_ref().is_some_and(|(old_a, old_b)| old_a == a && old_b == b) {
            self.clear_entries();
            self.pair = Some((a.clone(), b.clone()));
        }
    }
    fn result(&self, a: &Measurement, b: &Measurement) -> Result<Option<Report>, &'static str> {
        if !self.pair.as_ref().is_some_and(|(old_a, old_b)| old_a == a && old_b == b) {
            return Err(tr("The admitted XYZ pair changed; make new relative Y declarations."));
        }
        if self.refusals.iter().any(Option::is_some) {
            return Err(tr("Correct the rejected numeric entry; no lightness uncertainty is propagated."));
        }
        let optional = |s: &str, invalid| {
            if s.trim().is_empty() {
                Ok(None)
            } else {
                number(s, NumericError::Input).map(Some).map_err(|e| match e {
                    DraftError::Underflow => e.message(),
                    DraftError::Invalid(_) => invalid,
                })
            }
        };
        let declaration = Declaration {
            fixed_yn: self.fixed_yn,
            u_y_a: optional(&self.values[0], tr("Enter one finite standard uncertainty of Y_A, or blank (unknown)."))?,
            u_y_b: optional(&self.values[1], tr("Enter one finite standard uncertainty of Y_B, or blank (unknown)."))?,
            rho: optional(&self.values[2], tr("Enter one finite Y correlation, or blank (unknown)."))?,
        };
        propagate(a, b, declaration).map_err(|e| e.message())
    }

    /// Only the successful same-condition comparison host calls this.
    /// Keep its copy action and owner independent of direct Lab uncertainty.
    pub(super) fn show(&mut self, ui: &mut Ui, a: &Measurement, b: &Measurement) {
        let (Input::Xyz(_), Input::Xyz(_)) = (a.input(), b.input()) else {
            self.clear_pair();
            ui.label(tr("Y → L* uncertainty propagation requires two recorded XYZ input samples, not Lab-derived Y."));
            return;
        };
        self.bind(a, b);
        #[cfg(test)]
        {
            self.hits = Hits::default();
        }
        let _toggle = ui.checkbox(&mut self.open, tr("Propagate declared Y uncertainty to L* (optional)"));
        #[cfg(test)]
        {
            self.hits.open = Some(_toggle.rect);
        }
        if !self.open {
            return;
        }
        ui.label(tr("This is separate from directly declared CIELAB uncertainty. The relative Y standard uncertainties describe the original recorded XYZ values, in units where Yn=100, not normalized 0..1 values or RGB."));
        let _fixed =
            ui.checkbox(&mut self.fixed_yn, tr("Assume the common normalized Yn=100 is fixed for this calculation"));
        #[cfg(test)]
        {
            self.hits.fixed = Some(_fixed.rect);
        }
        ui.label(tr("Enter nonnegative standard uncertainties (0..1000000 numerical pilot) and their explicit correlation (-1..+1). Blank is unknown; 0 correlation is a declaration, not a default. The first-order tangent estimate can be inadequate for large uncertainties or near physical bounds."));
        if ui.button(tr("Clear relative Y declarations")).clicked() {
            self.clear_entries();
        }
        ui.label(tr("Changing the admitted XYZ pair clears these detached declarations."));
        // i18n: literal (native field owner id)
        ui.push_id(("relative y uncertainty", self.generation), |ui| {
            let names = [
                tr("Standard uncertainty of relative Y_A"),
                tr("Standard uncertainty of relative Y_B"),
                tr("Correlation of Y_A and Y_B"),
            ];
            #[cfg(test)]
            let mut hits = self.hits.fields.iter_mut();
            for ((name, value), refusal) in names.into_iter().zip(&mut self.values).zip(&mut self.refusals) {
                let _r = numeric_field(ui, name, value, refusal);
                #[cfg(test)]
                if let Some(hit) = hits.next() {
                    *hit = Some(_r.rect);
                }
            }
        });
        let receipt = match self.result(a, b) {
            Ok(Some(r)) => r.receipt(),
            Ok(None) => tr("Relative Y → L* standard uncertainty: unknown. Supply both relative Y uncertainties and their correlation. No estimate inferred.").to_owned(),
            Err(message) => trf("Relative Y → L* standard uncertainty: not calculated. {0}", &[("0", &message)]),
        };
        ui.label(&receipt);
        ui.hyperlink_to(tr("Basis: CIE 1976 lightness equation"), "https://cie.co.at/eilv/157");
        ui.hyperlink_to(
            tr("Basis: NIST TN 1297, Appendix A (first-order covariance)"),
            "https://www.nist.gov/pml/nist-technical-note-1297/nist-tn-1297-appendix-law-propagation-uncertainty",
        );
        let _copy = ui.button(tr("Copy Y → L* uncertainty study"));
        #[cfg(test)]
        {
            self.hits.copy = Some(_copy.rect);
        }
        if _copy.clicked() {
            ui.ctx().copy_text(trf(
                "Sample A: {0}\n\nSample B: {1}\n\n{2}",
                &[("0", &a.receipt()), ("1", &b.receipt()), ("2", &receipt)],
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Draft, Format, MeasurementState};
    use super::*;
    use egui::{
        Context, Event, FullOutput, Key, Modifiers, OutputCommand, PointerButton, Pos2, RawInput, Rect, Shape, vec2,
    };
    use menrva_core::munsell::lookup_notation;

    fn text_at(shape: &Shape, label: &str) -> Option<Pos2> {
        match shape {
            Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() / 2.),
            Shape::Vec(children) => children.iter().find_map(|s| text_at(s, label)),
            _ => None,
        }
    }

    #[test]
    fn measurement_native_detached_relative_y_lightness_uncertainty_owner_and_copy() {
        let ctx = Context::default();
        let candidate = lookup_notation("5R 4/6").unwrap();
        let mut state = MeasurementState::default();
        state.slots[0].draft =
            Draft { format: Format::Xyz, values: ["0.5", "0.5", "0.5"].map(str::to_owned), ..Draft::example(0) };
        state.slots[1].draft =
            Draft { format: Format::Xyz, values: ["25", "25", "25"].map(str::to_owned), ..Draft::example(1) };
        let mut time = 0.;
        let mut frame = |s: &mut MeasurementState, events| {
            time += 1. / 60.;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 3400.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, candidate),
            );
            out.textures_delta.clear();
            out
        };
        let pointer = |p, pressed| {
            vec![
                Event::PointerMoved(p),
                Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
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
        let entry = |s: &mut MeasurementState,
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
        let copy = |s: &mut MeasurementState,
                    at: Pos2,
                    frame: &mut dyn FnMut(&mut MeasurementState, Vec<Event>) -> FullOutput| {
            let out = click(s, at, frame);
            out.platform_output
                .commands
                .into_iter()
                .find_map(|c| if let OutputCommand::CopyText(text) = c { Some(text) } else { None })
                .expect("actual copy action")
        };
        let normal_copy =
            |s: &mut MeasurementState, frame: &mut dyn FnMut(&mut MeasurementState, Vec<Event>) -> FullOutput| {
                let out = frame(s, vec![]);
                let at = out
                    .shapes
                    .iter()
                    .find_map(|p| {
                        text_at(&p.shape, "Copy same-condition A/B report").filter(|at| p.clip_rect.contains(*at))
                    })
                    .unwrap();
                copy(s, at, frame)
            };

        frame(&mut state, vec![]);
        frame(&mut state, vec![]);
        let at = state.hits.record.unwrap().center();
        click(&mut state, at, &mut frame);
        let a = state.slots[0].record.clone().unwrap();
        let at = state.hits.b.unwrap().center();
        click(&mut state, at, &mut frame);
        let at = state.hits.record.unwrap().center();
        click(&mut state, at, &mut frame);
        let b = state.slots[1].record.clone().unwrap();
        let normal = normal_copy(&mut state, &mut frame);
        assert!(!state.y_uncertainty.open && state.y_uncertainty.hits.copy.is_none());
        let at = state.hits.atlas.unwrap().center();
        click(&mut state, at, &mut frame);
        let atlas = state.report.unwrap();

        let at = state.y_uncertainty.hits.open.unwrap().center();
        click(&mut state, at, &mut frame);
        assert!(state.y_uncertainty.open && !state.y_uncertainty.fixed_yn);
        assert!(state.y_uncertainty.result(&a, &b).is_err());
        let at = state.y_uncertainty.hits.fixed.unwrap().center();
        click(&mut state, at, &mut frame);
        assert!(state.y_uncertainty.fixed_yn);
        assert_eq!(state.y_uncertainty.result(&a, &b), Ok(None));

        for (i, token) in [(0, "0.1"), (1, "0.2")] {
            let at = state.y_uncertainty.hits.fields[i].unwrap().center();
            entry(&mut state, at, token, &mut frame);
        }
        assert_eq!(state.y_uncertainty.result(&a, &b), Ok(None));
        let at = state.y_uncertainty.hits.copy.unwrap().center();
        let missing = copy(&mut state, at, &mut frame);
        assert!(missing.contains("Relative Y → L* standard uncertainty: unknown"));
        assert!(!missing.contains("Combined u(ΔL*)"));
        for (token, expected) in [("-1", 1.0981640853467033), ("0", 0.9240766494788191), ("1", 0.7084285072458892)] {
            let at = state.y_uncertainty.hits.fields[2].unwrap().center();
            entry(&mut state, at, token, &mut frame);
            let r = state.y_uncertainty.result(&a, &b).unwrap().unwrap();
            assert_eq!((r.y_a, r.y_b, r.yn), (0.5, 25., 100.));
            assert!((r.standard - expected).abs() < 1e-12);
            let at = state.y_uncertainty.hits.copy.unwrap().center();
            assert_eq!(
                copy(&mut state, at, &mut frame),
                format!("Sample A: {}\n\nSample B: {}\n\n{}", a.receipt(), b.receipt(), r.receipt())
            );
            assert_eq!(normal_copy(&mut state, &mut frame), normal);
            assert_eq!(state.slots[0].record.as_ref(), Some(&a));
            assert_eq!(state.slots[1].record.as_ref(), Some(&b));
            assert_eq!(state.report, Some(atlas));
        }
        // R94's actual original-decimal refusal and R91's complete token
        // edit refusal are still shared; neither publishes a stale result.
        let at = state.y_uncertainty.hits.fields[0].unwrap().center();
        entry(&mut state, at, "1e-400", &mut frame);
        assert_eq!(state.y_uncertainty.result(&a, &b), Err(DraftError::Underflow.message()));
        let at = state.y_uncertainty.hits.copy.unwrap().center();
        let refused = copy(&mut state, at, &mut frame);
        assert!(refused.contains(DraftError::Underflow.message()));
        assert!(!refused.contains("Combined u(ΔL*)"));
        let at = state.y_uncertainty.hits.fields[0].unwrap().center();
        entry(&mut state, at, "0.1", &mut frame);
        let at = state.y_uncertainty.hits.fields[1].unwrap().center();
        entry(&mut state, at, &"1".repeat(65), &mut frame);
        assert_eq!(state.y_uncertainty.values[1], "0.2");
        assert!(state.y_uncertainty.result(&a, &b).is_err());
        let at = state.y_uncertainty.hits.fields[1].unwrap().center();
        entry(&mut state, at, "0.2", &mut frame);
        assert!((state.y_uncertainty.result(&a, &b).unwrap().unwrap().standard - 0.7084285072458892).abs() < 1e-12);
        let at = state.y_uncertainty.hits.fixed.unwrap().center();
        click(&mut state, at, &mut frame);
        assert!(state.y_uncertainty.result(&a, &b).is_err());
        let at = state.y_uncertainty.hits.fixed.unwrap().center();
        click(&mut state, at, &mut frame);
        assert!(state.y_uncertainty.result(&a, &b).unwrap().is_some());

        let at = state.y_uncertainty.hits.open.unwrap().center();
        click(&mut state, at, &mut frame);
        assert!(state.y_uncertainty.hits.copy.is_none());
        assert_eq!(normal_copy(&mut state, &mut frame), normal);
        let at = state.y_uncertainty.hits.open.unwrap().center();
        click(&mut state, at, &mut frame);
        assert!(state.y_uncertainty.fixed_yn);
        let previous = state.y_uncertainty.generation;
        // Accepted actual edit of B invalidates its record, the pair and
        // all relative-Y assumptions; re-recording starts unknown.
        let at = state.hits.first_value.unwrap().center();
        entry(&mut state, at, "26", &mut frame);
        assert!(state.slots[1].record.is_none());
        assert!(state.y_uncertainty.pair.is_none());
        assert!(state.y_uncertainty.values.iter().all(String::is_empty));
        assert!(!state.y_uncertainty.fixed_yn);
        assert_ne!(state.y_uncertainty.generation, previous);
        let at = state.hits.record.unwrap().center();
        click(&mut state, at, &mut frame);
        let new_b = state.slots[1].record.clone().unwrap();
        assert_eq!(new_b.input(), Input::Xyz([26., 25., 25.]));
        assert!(!state.y_uncertainty.fixed_yn && state.y_uncertainty.result(&a, &new_b).is_err());
        // Even a same-condition admitted Lab sample with mathematically
        // corresponding XYZ has no original reported Y owner.
        state.slots[1].draft = Draft::example(1);
        state.slots[1].record = None;
        frame(&mut state, vec![]);
        let at = state.hits.record.unwrap().center();
        click(&mut state, at, &mut frame);
        assert!(state.slots[1].record.is_some());
        assert!(state.y_uncertainty.pair.is_none() && state.y_uncertainty.hits.open.is_none());
        assert_eq!(state.slots[0].record.as_ref(), Some(&a));
        eprintln!("NATIVE DETACHED RELATIVE Y LIGHTNESS UNCERTAINTY EXECUTED");
    }
}
