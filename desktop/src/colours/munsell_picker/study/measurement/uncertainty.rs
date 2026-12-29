//! Optional scalar uncertainty study for the actual same-condition A/B
//! pair. Declarations are attached to this exact pair and one coordinate;
//! nothing is written to either admitted sample or the drawing session.

use super::{DraftError, NumericRefusal, number, numeric_field};
use egui::Ui;
use menrva_core::munsell::measurement::{
    Error as NumericError, Measurement,
    uncertainty::{Coordinate, Declaration, Report, scalar},
};

#[derive(Default)]
pub(super) struct UncertaintyState {
    open: bool,
    pair: Option<(Measurement, Measurement)>,
    coordinate: Coordinate,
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
    coordinates: [Option<egui::Rect>; 3],
    fields: [Option<egui::Rect>; 3],
}

impl UncertaintyState {
    fn clear_entries(&mut self) {
        self.values = std::array::from_fn(|_| String::new());
        self.refusals = [None; 3];
        // Different pair/coordinate has a new native TextEdit identity:
        // undo/caret state from the previous scientific owner cannot jump.
        self.generation = self.generation.wrapping_add(1);
    }
    pub(super) fn clear_pair(&mut self) {
        if self.pair.take().is_some() {
            self.clear_entries();
            self.coordinate = Coordinate::default();
        }
        #[cfg(test)]
        {
            self.hits = Hits::default();
        }
    }
    fn bind(&mut self, a: &Measurement, b: &Measurement) {
        if !self.pair.as_ref().is_some_and(|(old_a, old_b)| old_a == a && old_b == b) {
            self.clear_entries();
            self.coordinate = Coordinate::default();
            self.pair = Some((a.clone(), b.clone()));
        }
    }
    fn result(&self, a: &Measurement, b: &Measurement) -> Result<Option<Report>, &'static str> {
        if !self.pair.as_ref().is_some_and(|(old_a, old_b)| old_a == a && old_b == b) {
            return Err("The admitted A/B pair changed; make new uncertainty declarations.");
        }
        if self.refusals.iter().any(Option::is_some) {
            return Err("Correct the rejected numeric entry; no scalar uncertainty is calculated.");
        }
        let optional = |s: &str, error| {
            if s.trim().is_empty() {
                Ok(None)
            } else {
                number(s, NumericError::Input).map(Some).map_err(|e| match e {
                    DraftError::Underflow => e.message(),
                    DraftError::Invalid(_) => error,
                })
            }
        };
        let declaration = Declaration {
            u_a: optional(&self.values[0], "u(A) must be one finite number or blank (unknown).")?,
            u_b: optional(&self.values[1], "u(B) must be one finite number or blank (unknown).")?,
            rho: optional(&self.values[2], "Correlation rho must be one finite number or blank (unknown).")?,
        };
        scalar(a, b, self.coordinate, declaration).map_err(|e| e.message())
    }

    /// Called only inside the successful same-condition comparison route.
    /// The returned exact supplement is the one shown and copied.
    pub(super) fn show(&mut self, ui: &mut Ui, a: &Measurement, b: &Measurement) -> Option<String> {
        self.bind(a, b);
        #[cfg(test)]
        {
            self.hits = Hits::default();
        }
        let _toggle = ui.checkbox(&mut self.open, "Declare scalar standard uncertainty (optional)");
        #[cfg(test)]
        {
            self.hits.open = Some(_toggle.rect);
        }
        if !self.open {
            return None;
        }
        ui.label("Choose one CIELAB coordinate. Enter the standard uncertainties for that coordinate of the recorded A and B values directly in its units. No uncertainty is transferred from another coordinate system.");
        ui.label("Enter both nonnegative standard uncertainties (0..1000000 numerical pilot) and their dimensionless correlation (-1..+1). An empty field is unknown, not zero; enter 0 correlation only if you explicitly assume it.");
        let previous = self.coordinate;
        ui.horizontal_wrapped(|ui| {
            let _rects = Coordinate::ALL
                .map(|coordinate| ui.selectable_value(&mut self.coordinate, coordinate, coordinate.label()).rect);
            #[cfg(test)]
            {
                self.hits.coordinates = _rects.map(Some);
            }
        });
        if self.coordinate != previous {
            self.clear_entries();
        }
        if ui.button("Clear uncertainty declarations").clicked() {
            self.clear_entries();
        }
        ui.label("Changing the admitted sample pair or coordinate clears the uncertainty declarations.");
        ui.push_id(("scalar uncertainty fields", self.generation), |ui| {
            let names = ["Standard uncertainty u(A)", "Standard uncertainty u(B)", "Correlation rho"];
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
        let c = self.coordinate.label();
        let receipt = match self.result(a, b) {
            Ok(Some(r)) => r.receipt(),
            Ok(None) => format!(
                "Scalar standard uncertainty ({c}): unknown. Supply u(A), u(B) and correlation rho. No estimate inferred."
            ),
            Err(message) => format!("Scalar standard uncertainty ({c}): not calculated. {message}"),
        };
        ui.label(&receipt);
        ui.hyperlink_to(
            "Basis: NIST TN 1297, Appendix A (linear covariance)",
            "https://www.nist.gov/pml/nist-technical-note-1297/nist-tn-1297-appendix-law-propagation-uncertainty",
        );
        Some(receipt)
    }
}

#[cfg(test)]
mod tests {
    use super::super::MeasurementState;
    use super::*;
    use egui::{
        Context, Event, FullOutput, Key, Modifiers, OutputCommand, PointerButton, Pos2, RawInput, Rect, Shape, vec2,
    };
    use menrva_core::munsell::{lookup_notation, measurement::compare};

    fn text_at(shape: &Shape, label: &str) -> Option<Pos2> {
        match shape {
            Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() / 2.),
            Shape::Vec(children) => children.iter().find_map(|s| text_at(s, label)),
            _ => None,
        }
    }

    #[test]
    fn measurement_native_refused_coordinates_suspend_exact_pair_publication_and_supplements() {
        use super::super::{Draft, Format, NUMERIC_BYTES};
        use menrva_core::munsell::measurement::compare_hyab;
        let ctx = Context::default();
        let candidate = lookup_notation("5R 4/6").unwrap();
        let mut state = MeasurementState::default();
        for (i, values) in [["30", "40", "20"], ["31", "45", "21"]].into_iter().enumerate() {
            state.slots[i].draft =
                Draft { format: Format::Xyz, values: values.map(str::to_owned), ..Draft::example(i) };
        }
        let mut time = 0.;
        let mut frame = |s: &mut MeasurementState, events| {
            time += 1. / 60.;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 4600.))),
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
            let _ = frame(s, pointer(at, true));
            let out = frame(s, pointer(at, false));
            let _ = frame(s, vec![]);
            out
        };
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        let entry = |s: &mut MeasurementState,
                     at: Pos2,
                     token: &str,
                     frame: &mut dyn FnMut(&mut MeasurementState, Vec<Event>) -> FullOutput| {
            let _ = click(s, at, frame);
            let _ = frame(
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
            let _ = frame(s, vec![]);
        };
        let find = |out: &FullOutput, label: &str| {
            out.shapes.iter().find_map(|p| text_at(&p.shape, label).filter(|at| p.clip_rect.contains(*at)))
        };
        let copied = |out: FullOutput| {
            out.platform_output.commands.into_iter().find_map(|cmd| match cmd {
                OutputCommand::CopyText(t) => Some(t),
                _ => None,
            })
        };
        macro_rules! hit {
            ($field:ident) => {{
                let at = state.hits.$field.expect(stringify!($field)).center();
                click(&mut state, at, &mut frame)
            }};
        }
        macro_rules! label {
            ($label:expr) => {{
                let out = frame(&mut state, vec![]);
                let at = find(&out, $label).expect($label);
                click(&mut state, at, &mut frame)
            }};
        }
        let _ = frame(&mut state, vec![]);
        let _ = frame(&mut state, vec![]);
        hit!(record);
        hit!(b);
        hit!(record);
        let a = state.slots[0].record.clone().unwrap();
        let b = state.slots[1].record.clone().unwrap();
        let normal = format!("A: {}\n\nB: {}\n\n{}", a.receipt(), b.receipt(), compare(&a, &b).unwrap().receipt());
        assert_eq!(copied(hit!(pair_copy)).unwrap(), normal);
        hit!(hyab);
        let at = state.uncertainty.hits.open.unwrap().center();
        click(&mut state, at, &mut frame);
        for (i, token) in ["3", "4", "0"].into_iter().enumerate() {
            let at = state.uncertainty.hits.fields[i].unwrap().center();
            entry(&mut state, at, token, &mut frame);
        }
        let scalar = state.uncertainty.result(&a, &b).unwrap().unwrap();
        assert!((scalar.standard - 5.).abs() < 1e-12);
        let expected_pair = format!("{normal}\n\n{}\n\n{}", compare_hyab(&a, &b).unwrap().receipt(), scalar.receipt());
        assert_eq!(copied(hit!(pair_copy)).unwrap(), expected_pair);

        // Both detached same-pair studies actually expose independent
        // clipboard actions after declaring their explicit assumptions.
        // Their unknown-remainder receipts still contain the exact A/B
        // records and therefore must also be hidden on a refused edit.
        label!("Propagate declared Y uncertainty to L* (optional)");
        label!("Assume the common normalized Yn=100 is fixed for this calculation");
        let y_copy = copied(label!("Copy Y → L* uncertainty study")).unwrap();
        assert!(y_copy.contains(&a.receipt()) && y_copy.contains(&b.receipt()));
        assert!(y_copy.contains("unknown"));
        label!("Paired scalar repeatability (optional Type A study)");
        label!(
            "Each row is a matched A/B run; the runs are independent under the stated sample condition and protocol"
        );
        let repeat_copy = copied(label!("Copy paired repeatability study")).unwrap();
        assert!(repeat_copy.contains(&a.receipt()) && repeat_copy.contains(&b.receipt()));
        assert!(repeat_copy.contains("unknown"));
        hit!(atlas);
        let atlas = state.report.unwrap();
        let atlas_copy = copied(label!("Copy numerical atlas report")).unwrap();
        let check_hidden = |out: &FullOutput| {
            for label in [
                "Copy same-condition A/B report",
                "Optional HyAB large-difference metric",
                "Declare scalar standard uncertainty (optional)",
                "Propagate declared Y uncertainty to L* (optional)",
                "Copy Y → L* uncertainty study",
                "Paired scalar repeatability (optional Type A study)",
                "Copy paired repeatability study",
            ] {
                assert!(find(out, label).is_none(), "inactive pair leaked {label}");
            }
        };

        // Refusal intentionally preserves the complete old draft and
        // admitted samples. Former copy/compare routes tested only setup.
        let at = state.hits.first_value.unwrap().center();
        entry(&mut state, at, &"1".repeat(NUMERIC_BYTES + 1), &mut frame);
        assert_eq!(state.slots[1].draft.values[0], "31");
        assert_eq!(state.slots[1].numeric_refusals[0], Some(NumericRefusal::Length(NUMERIC_BYTES + 1)));
        assert!(state.slots[1].setup_refusal.is_none());
        assert_eq!(state.slots[0].record.as_ref(), Some(&a));
        assert_eq!(state.slots[1].record.as_ref(), Some(&b));
        assert_eq!(state.report, Some(atlas));
        let out = frame(&mut state, vec![]);
        assert!(find(&out, "Copy numerical atlas report").is_none());
        assert!(state.hits.pair_copy.is_none() && state.hits.hyab.is_none() && state.hits.atlas.is_none());
        check_hidden(&out);
        assert_eq!(copied(hit!(record_copy)), None, "actual refused B Copy cannot publish old coordinates");
        hit!(record);
        assert_eq!(state.slots[1].record.as_ref(), Some(&b));
        assert_eq!(state.report, Some(atlas));

        // Replacing with exactly the already admitted token is explicit
        // recovery, not a new numerical sample. Its atlas and detached
        // receipts are restored without erasing declarations or assumptions.
        let at = state.hits.first_value.unwrap().center();
        entry(&mut state, at, "31", &mut frame);
        assert!(!state.slots[1].numeric_refused());
        assert_eq!(state.report, Some(atlas));
        assert_eq!(copied(label!("Copy numerical atlas report")).unwrap(), atlas_copy);
        assert_eq!(copied(hit!(pair_copy)).unwrap(), expected_pair);
        assert_eq!(copied(label!("Copy Y → L* uncertainty study")).unwrap(), y_copy);
        assert_eq!(copied(label!("Copy paired repeatability study")).unwrap(), repeat_copy);

        // Hidden B refusal must continue to suspend the pair, but not
        // interfere with A's independently valid individual publication.
        let at = state.hits.first_value.unwrap().center();
        entry(&mut state, at, "31\n", &mut frame);
        assert_eq!(state.slots[1].numeric_refusals[0], Some(NumericRefusal::Control));
        hit!(a);
        assert!(!state.slots[0].numeric_refused() && state.slots[1].numeric_refused());
        assert_eq!(copied(hit!(record_copy)).unwrap(), a.receipt());
        hit!(atlas);
        assert!(
            copied(label!("Copy numerical atlas report")).unwrap().starts_with(&format!("Sample: {}", a.receipt()))
        );
        let out = frame(&mut state, vec![]);
        check_hidden(&out);
        assert!(state.hits.pair_copy.is_none() && state.hits.hyab.is_none());
        hit!(b);
        assert_eq!(copied(hit!(record_copy)), None);
        let at = state.hits.first_value.unwrap().center();
        entry(&mut state, at, "31", &mut frame);
        assert_eq!(state.slots[0].record.as_ref(), Some(&a));
        assert_eq!(state.slots[1].record.as_ref(), Some(&b));
        assert_eq!(state.uncertainty.result(&a, &b), Ok(Some(scalar)));
        assert_eq!(copied(hit!(pair_copy)).unwrap(), expected_pair);
        assert_eq!(copied(label!("Copy Y → L* uncertainty study")).unwrap(), y_copy);
        assert_eq!(copied(label!("Copy paired repeatability study")).unwrap(), repeat_copy);
        eprintln!(
            "NATIVE MEASUREMENT REFUSED COORDINATE PUBLICATION, INDEPENDENT SAMPLE AND ALL PAIR SUPPLEMENTS EXECUTED"
        );
    }

    #[test]
    fn measurement_native_scalar_uncertainty_exact_entry_copy_and_pair_ownership() {
        let ctx = Context::default();
        let candidate = lookup_notation("5R 4/6").unwrap();
        let mut state = MeasurementState::default();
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
        let pointer = |p, pressed| {
            vec![
                Event::PointerMoved(p),
                Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        let click =
            |s: &mut MeasurementState, p, frame: &mut dyn FnMut(&mut MeasurementState, Vec<Event>) -> FullOutput| {
                frame(s, pointer(p, true));
                let out = frame(s, pointer(p, false));
                frame(s, vec![]);
                out
            };
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        let entry = |s: &mut MeasurementState,
                     at,
                     text: &str,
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
                    Event::Paste(text.to_owned()),
                ],
            );
            frame(s, vec![]);
        };
        let copy = |s: &mut MeasurementState,
                    frame: &mut dyn FnMut(&mut MeasurementState, Vec<Event>) -> FullOutput| {
            let out = frame(s, vec![]);
            let at = out
                .shapes
                .iter()
                .find_map(|p| {
                    text_at(&p.shape, "Copy same-condition A/B report").filter(|at| p.clip_rect.contains(*at))
                })
                .unwrap();
            let out = click(s, at, frame);
            out.platform_output
                .commands
                .into_iter()
                .find_map(|cmd| if let OutputCommand::CopyText(t) = cmd { Some(t) } else { None })
                .expect("actual A/B copy command")
        };
        frame(&mut state, vec![]);
        frame(&mut state, vec![]);
        let at = state.hits.demo.unwrap().center();
        click(&mut state, at, &mut frame);
        let a = state.slots[0].record.clone().unwrap();
        let b = state.slots[1].record.clone().unwrap();
        let d = compare(&a, &b).unwrap();
        let normal = format!("A: {}\n\nB: {}\n\n{}", a.receipt(), b.receipt(), d.receipt());
        assert_eq!(copy(&mut state, &mut frame), normal);
        let at = state.hits.atlas.unwrap().center();
        click(&mut state, at, &mut frame);
        let atlas = state.report.unwrap();
        let at = state.uncertainty.hits.open.unwrap().center();
        click(&mut state, at, &mut frame);
        assert!(state.uncertainty.open);
        let at = state.uncertainty.hits.coordinates[1].unwrap().center();
        click(&mut state, at, &mut frame);
        assert_eq!(state.uncertainty.coordinate, Coordinate::A);
        assert_eq!(state.uncertainty.result(&a, &b), Ok(None));
        for (i, text) in [(0, "3"), (1, "4")] {
            let at = state.uncertainty.hits.fields[i].unwrap().center();
            entry(&mut state, at, text, &mut frame);
        }
        assert_eq!(state.uncertainty.result(&a, &b), Ok(None));
        let missing = copy(&mut state, &mut frame);
        assert!(missing.starts_with(&normal));
        assert!(missing.contains("Scalar standard uncertainty (a*): unknown"));
        assert!(!missing.contains("Combined u(B-A)"));

        // An explicitly entered rho=0 is different from omitted rho.
        // Each covariance endpoint is an actual UI entry and actual copy.
        for (text, rho, expected) in [("0", 0., 5.), ("-1", -1., 7.), ("1", 1., 1.)] {
            let at = state.uncertainty.hits.fields[2].unwrap().center();
            entry(&mut state, at, text, &mut frame);
            let r = state.uncertainty.result(&a, &b).unwrap().unwrap();
            assert_eq!((r.coordinate, r.rho, r.difference), (Coordinate::A, rho, d.da));
            assert!((r.standard - expected).abs() < 1e-12);
            assert_eq!(copy(&mut state, &mut frame), format!("{normal}\n\n{}", r.receipt()));
            assert_eq!(state.slots[0].record.as_ref(), Some(&a));
            assert_eq!(state.slots[1].record.as_ref(), Some(&b));
            assert_eq!(state.report, Some(atlas));
        }
        // Disabled/closed optional feature leaves ordinary report exact.
        let at = state.uncertainty.hits.open.unwrap().center();
        click(&mut state, at, &mut frame);
        assert!(!state.uncertainty.open);
        assert_eq!(copy(&mut state, &mut frame), normal);
        let at = state.uncertainty.hits.open.unwrap().center();
        click(&mut state, at, &mut frame);
        assert_eq!(state.uncertainty.values, ["3", "4", "1"].map(str::to_owned));

        let at = state.uncertainty.hits.fields[2].unwrap().center();
        entry(&mut state, at, "1.01", &mut frame);
        assert!(state.uncertainty.result(&a, &b).is_err());
        let invalid = copy(&mut state, &mut frame);
        assert!(invalid.contains("Scalar standard uncertainty (a*): not calculated"));
        assert!(invalid.contains("Declared correlation rho must be finite and between -1 and +1"));
        assert!(!invalid.contains("Combined u(B-A)"));
        let at = state.uncertainty.hits.fields[2].unwrap().center();
        entry(&mut state, at, "0", &mut frame);
        let at = state.uncertainty.hits.fields[1].unwrap().center();
        entry(&mut state, at, "-4", &mut frame);
        let invalid = copy(&mut state, &mut frame);
        assert!(invalid.contains("Standard uncertainty u(B) must be finite"));
        assert!(!invalid.contains("Combined u(B-A)"));
        let at = state.uncertainty.hits.fields[1].unwrap().center();
        entry(&mut state, at, "4", &mut frame);
        assert!((state.uncertainty.result(&a, &b).unwrap().unwrap().standard - 5.).abs() < 1e-12);
        // All three declaration fields share the nonzero-to-zero parser
        // refusal; the actual A/B report must never publish a guessed
        // zero standard uncertainty or correlation from the token.
        for (i, correction) in [(0, "3"), (1, "4"), (2, "0")] {
            let at = state.uncertainty.hits.fields[i].unwrap().center();
            entry(&mut state, at, "1e-400", &mut frame);
            assert_eq!(state.uncertainty.values[i], "1e-400");
            assert!(state.uncertainty.refusals[i].is_none());
            assert_eq!(state.uncertainty.result(&a, &b), Err(DraftError::Underflow.message()));
            let refused = copy(&mut state, &mut frame);
            assert!(refused.starts_with(&normal));
            assert!(refused.contains(DraftError::Underflow.message()));
            assert!(!refused.contains("Combined u(B-A)"));
            assert_eq!(state.slots[0].record.as_ref(), Some(&a));
            assert_eq!(state.slots[1].record.as_ref(), Some(&b));
            assert_eq!(state.report, Some(atlas));
            let at = state.uncertainty.hits.fields[i].unwrap().center();
            entry(&mut state, at, "-1e-400", &mut frame);
            assert_eq!(state.uncertainty.result(&a, &b), Err(DraftError::Underflow.message()));
            let at = state.uncertainty.hits.fields[i].unwrap().center();
            entry(&mut state, at, correction, &mut frame);
            assert!((state.uncertainty.result(&a, &b).unwrap().unwrap().standard - 5.).abs() < 1e-12);
        }
        let at = state.uncertainty.hits.fields[0].unwrap().center();
        entry(&mut state, at, "-0.000E-999999", &mut frame);
        let at = state.uncertainty.hits.fields[2].unwrap().center();
        entry(&mut state, at, "0e999999", &mut frame);
        let zero = state.uncertainty.result(&a, &b).unwrap().unwrap();
        assert_eq!(zero.u_a.to_bits(), 1_u64 << 63);
        assert_eq!(zero.rho, 0.);
        assert_eq!(zero.standard, 4.);
        let at = state.uncertainty.hits.fields[0].unwrap().center();
        entry(&mut state, at, "5e-324", &mut frame);
        let tiny = state.uncertainty.result(&a, &b).unwrap().unwrap();
        assert_eq!(tiny.u_a.to_bits(), 1);
        assert!(copy(&mut state, &mut frame).contains("Declared u(A) 5e-324"));
        let at = state.uncertainty.hits.fields[0].unwrap().center();
        entry(&mut state, at, "3", &mut frame);
        assert!((state.uncertainty.result(&a, &b).unwrap().unwrap().standard - 5.).abs() < 1e-12);
        eprintln!("NATIVE MEASUREMENT SCALAR DECIMAL UNDERFLOW REFUSAL EXECUTED");

        // Reuse the actual complete-token numeric editor. A refused paste
        // cannot cause the retained previous 4 to become a stale result.
        let at = state.uncertainty.hits.fields[1].unwrap().center();
        entry(&mut state, at, &"1".repeat(65), &mut frame);
        assert_eq!(state.uncertainty.values[1], "4");
        assert!(state.uncertainty.result(&a, &b).is_err());
        let refused = copy(&mut state, &mut frame);
        assert!(refused.contains("Correct the rejected numeric entry"));
        assert!(!refused.contains("Combined u(B-A)"));
        let at = state.uncertainty.hits.fields[1].unwrap().center();
        entry(&mut state, at, "4", &mut frame);
        assert!((state.uncertainty.result(&a, &b).unwrap().unwrap().standard - 5.).abs() < 1e-12);

        // Changing coordinate explicitly creates a different owner; these
        // uncertainty declarations cannot follow the same pair into b*.
        let old_generation = state.uncertainty.generation;
        let at = state.uncertainty.hits.coordinates[2].unwrap().center();
        click(&mut state, at, &mut frame);
        assert_eq!(state.uncertainty.coordinate, Coordinate::B);
        assert!(state.uncertainty.values.iter().all(String::is_empty));
        assert_ne!(state.uncertainty.generation, old_generation);
        assert_eq!(state.uncertainty.result(&a, &b), Ok(None));
        for (i, text) in ["3", "4", "0"].into_iter().enumerate() {
            let at = state.uncertainty.hits.fields[i].unwrap().center();
            entry(&mut state, at, text, &mut frame);
        }
        assert_eq!(state.uncertainty.result(&a, &b).unwrap().unwrap().difference, d.db);
        assert_eq!(state.slots[0].record.as_ref(), Some(&a));
        assert_eq!(state.slots[1].record.as_ref(), Some(&b));
        assert_eq!(state.report, Some(atlas));

        // Actual accepted edit of sample A invalidates its old record and
        // thereby the scalar declarations. A new valid pair starts blank.
        let at = state.hits.first_value.unwrap().center();
        entry(&mut state, at, "52", &mut frame);
        assert!(state.slots[0].record.is_none());
        assert!(state.uncertainty.pair.is_none());
        assert!(state.uncertainty.values.iter().all(String::is_empty));
        assert!(state.uncertainty.hits.open.is_none());
        let at = state.hits.record.unwrap().center();
        click(&mut state, at, &mut frame);
        let new_a = state.slots[0].record.clone().unwrap();
        assert_ne!(new_a, a);
        assert_eq!(state.uncertainty.result(&new_a, &b), Ok(None));

        // Incompatible white condition is an actual newly recorded A.
        let at = state.hits.declared.unwrap().center();
        click(&mut state, at, &mut frame);
        for (i, text) in ["96.42", "82.52"].into_iter().enumerate() {
            let at = state.hits.white[i].unwrap().center();
            entry(&mut state, at, text, &mut frame);
        }
        let at = state.hits.record.unwrap().center();
        click(&mut state, at, &mut frame);
        let incompatible = state.slots[0].record.as_ref().unwrap();
        assert!(compare(incompatible, &b).is_err());
        assert!(state.uncertainty.pair.is_none());
        assert!(state.uncertainty.hits.open.is_none());
        assert_eq!(state.slots[1].record.as_ref(), Some(&b));
        eprintln!("NATIVE MEASUREMENT SCALAR STANDARD UNCERTAINTY EXACT OWNER EXECUTED");
    }
}
