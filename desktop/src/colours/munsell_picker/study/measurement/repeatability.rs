//! Detached paired Type A repeatability study. The repeated scalar
//! observations belong to the exact admitted pair and original coordinate,
//! not to the brush, existing A/B report or either uncertainty adapter.
use super::{DraftError, NumericRefusal, number, numeric_field};
use egui::Ui;
use menrva_core::{
    munsell::measurement::{
        Error as NumericError, Measurement,
        repeatability::{Coordinate, Error as RepeatError, MAX_PAIRS, MIN_PAIRS, Report, estimate},
    },
    tr, trf,
};

const PAGE_ROWS: usize = 4;
#[derive(Default)]
struct Row {
    id: u64,
    values: [String; 2],
    refusals: [Option<NumericRefusal>; 2],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowError {
    RejectedEdit,
    Underflow,
    InvalidScalar,
    OutsideDomain,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AdmissionError {
    PairChanged,
    Confirmation,
    Row(usize, usize, RowError),
    Core(RepeatError),
}
impl AdmissionError {
    fn message(self) -> String {
        match self {
            Self::PairChanged => tr("The admitted sample pair changed; enter new repeat readings.").into(),
            Self::Confirmation => {
                tr("Declare independent matched repeat pairs for this exact coordinate and protocol.").into()
            }
            Self::Row(row, side, error) => {
                let explanation = match error {
                    RowError::RejectedEdit => tr("Correct the rejected numeric edit."),
                    RowError::Underflow => DraftError::Underflow.message(),
                    RowError::InvalidScalar => tr("Enter one finite numeric scalar."),
                    RowError::OutsideDomain => tr("Value is outside the admitted scalar coordinate domain."),
                };
                trf(
                    "Paired reading {0}, sample {1}: {2}",
                    &[("0", &(row + 1)), ("1", &if side == 0 { "A" } else { "B" }), ("2", &explanation)],
                )
            }
            Self::Core(error) => error.message(),
        }
    }
}
struct Cached {
    result: Result<Option<Report>, AdmissionError>,
}
#[derive(Default)]
pub(super) struct State {
    open: bool,
    pair: Option<(Measurement, Measurement)>,
    coordinate: Coordinate,
    confirmed: bool,
    rows: Vec<Row>,
    next_row: u64,
    generation: u64,
    page: usize,
    cache: Option<Cached>,
    #[cfg(test)]
    hits: Hits,
}
#[cfg(test)]
#[derive(Default)]
struct Hits {
    open: Option<egui::Rect>,
    confirm: Option<egui::Rect>,
    coordinates: [Option<egui::Rect>; 3],
    add: Option<egui::Rect>,
    remove: Option<egui::Rect>,
    next: Option<egui::Rect>,
    previous: Option<egui::Rect>,
    rows: Vec<(usize, [Option<egui::Rect>; 2])>,
    copy: Option<egui::Rect>,
}
impl State {
    fn clear_entries(&mut self) {
        self.confirmed = false;
        self.rows = (0..MIN_PAIRS).map(|i| Row { id: i as u64, ..Row::default() }).collect();
        self.next_row = MIN_PAIRS as u64;
        self.generation = self.generation.wrapping_add(1);
        self.page = 0;
        self.cache = None;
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
    fn bind(&mut self, a: &Measurement, b: &Measurement, coordinates: [Coordinate; 3]) {
        if !self.pair.as_ref().is_some_and(|(old_a, old_b)| old_a == a && old_b == b) {
            self.pair = Some((a.clone(), b.clone()));
            self.coordinate = coordinates[0];
            self.clear_entries();
        }
    }
    fn add(&mut self) {
        if self.rows.len() < MAX_PAIRS {
            self.rows.push(Row { id: self.next_row, ..Row::default() });
            self.next_row = self.next_row.wrapping_add(1);
            self.page = (self.rows.len() - 1) / PAGE_ROWS;
            self.confirmed = false;
            self.cache = None;
        }
    }
    fn remove(&mut self) {
        if self.rows.len() > MIN_PAIRS {
            let _ = self.rows.pop();
            self.page = self.page.min((self.rows.len() - 1) / PAGE_ROWS);
            self.confirmed = false;
            self.cache = None;
        }
    }
    fn calculate(&self, a: &Measurement, b: &Measurement) -> Result<Option<Report>, AdmissionError> {
        if !self.pair.as_ref().is_some_and(|(old_a, old_b)| old_a == a && old_b == b) {
            return Err(AdmissionError::PairChanged);
        }
        if !self.confirmed {
            return Err(AdmissionError::Confirmation);
        }
        let mut readings = Vec::with_capacity(self.rows.len());
        let mut incomplete = false;
        for (i, row) in self.rows.iter().enumerate() {
            let mut pair = [0.; 2];
            for (side, ((value, text), refusal)) in pair.iter_mut().zip(&row.values).zip(&row.refusals).enumerate() {
                let context = |error| AdmissionError::Row(i, side, error);
                if refusal.is_some() {
                    return Err(context(RowError::RejectedEdit));
                }
                if text.trim().is_empty() {
                    incomplete = true;
                } else {
                    *value = number(text, NumericError::Input).map_err(|e| match e {
                        DraftError::Underflow => context(RowError::Underflow),
                        DraftError::Invalid(_) => context(RowError::InvalidScalar),
                    })?;
                    let sample = if side == 0 { a } else { b };
                    if !self.coordinate.admits_reading(*value, sample) {
                        return Err(context(RowError::OutsideDomain));
                    }
                }
            }
            readings.push(pair);
        }
        if incomplete {
            return Ok(None);
        }
        estimate(a, b, self.coordinate, self.confirmed, &readings).map(Some).map_err(AdmissionError::Core)
    }
    fn ensure_cache(&mut self, a: &Measurement, b: &Measurement) {
        if self.cache.is_none() {
            self.cache = Some(Cached { result: self.calculate(a, b) });
        }
    }

    /// Called only after the host's actual matched A/B comparison.
    pub(super) fn show(&mut self, ui: &mut Ui, a: &Measurement, b: &Measurement) {
        let Some(coordinates) = Coordinate::available(a, b) else {
            self.clear_pair();
            ui.label(tr("Paired repeatability requires two original XYZ or two original Lab input samples."));
            return;
        };
        self.bind(a, b, coordinates);
        #[cfg(test)]
        {
            self.hits = Hits::default();
        }
        let _open = ui.checkbox(&mut self.open, tr("Paired scalar repeatability (optional Type A study)"));
        #[cfg(test)]
        {
            self.hits.open = Some(_open.rect);
        }
        if !self.open {
            return;
        }
        ui.label(tr("Enter repeated readings of one directly reported coordinate, paired by actual A/B measurement run. The original records are fixed references, not assumed to be repeat means. This estimates uncertainty of the mean of the entered differences only, not the uncertainty of those records."));
        let previous = self.coordinate;
        ui.horizontal_wrapped(|ui| {
            let _rects = coordinates
                .map(|coordinate| ui.selectable_value(&mut self.coordinate, coordinate, coordinate.label()).rect);
            #[cfg(test)]
            {
                self.hits.coordinates = _rects.map(Some);
            }
        });
        if self.coordinate != previous {
            self.clear_entries();
        }
        if ui.button(tr("Clear paired repeat readings")).clicked() {
            self.clear_entries();
        }
        ui.label(tr("Changing the admitted pair or coordinate clears repeat readings. No automatic transfer to the other uncertainty studies."));
        if matches!(self.coordinate, Coordinate::X | Coordinate::Y | Coordinate::Z) {
            ui.label(tr("Use relative XYZ units from the common white (Yn=100), not RGB or normalized 0..1 values."));
        }
        let previous_confirmation = self.confirmed;
        let _confirm = ui.checkbox(&mut self.confirmed, tr("Each row is a matched A/B run; the runs are independent under the stated sample condition and protocol"));
        if self.confirmed != previous_confirmation {
            self.cache = None;
        }
        #[cfg(test)]
        {
            self.hits.confirm = Some(_confirm.rect);
        }
        ui.horizontal_wrapped(|ui| {
            let _add = ui.add_enabled(self.rows.len() < MAX_PAIRS, egui::Button::new(tr("Add paired reading")));
            if _add.clicked() {
                self.add();
            }
            let _remove = ui.add_enabled(self.rows.len() > MIN_PAIRS, egui::Button::new(tr("Remove last pair")));
            if _remove.clicked() {
                self.remove();
            }
            #[cfg(test)]
            {
                self.hits.add = Some(_add.rect);
                self.hits.remove = Some(_remove.rect);
            }
        });
        ui.label(tr("2–32 complete pairs. Adding or removing a row requires independent-pairs confirmation again."));
        let pages = self.rows.len().div_ceil(PAGE_ROWS);
        ui.horizontal_wrapped(|ui| {
            let _previous = ui.add_enabled(self.page > 0, egui::Button::new(tr("Previous pairs")));
            if _previous.clicked() {
                self.page -= 1;
            }
            let _next = ui.add_enabled(self.page + 1 < pages, egui::Button::new(tr("Next pairs")));
            if _next.clicked() {
                self.page += 1;
            }
            #[cfg(test)]
            {
                self.hits.previous = Some(_previous.rect);
                self.hits.next = Some(_next.rect);
            }
        });
        let start = self.page * PAGE_ROWS;
        let end = (start + PAGE_ROWS).min(self.rows.len());
        ui.label(trf("Pairs {0}–{1} of {2}", &[("0", &(start + 1)), ("1", &end), ("2", &self.rows.len())]));
        let mut changed = false;
        #[cfg(test)]
        let mut visible_hits = Vec::new();
        // i18n: literal (native field owner id)
        ui.push_id(("paired repeat readings", self.generation), |ui| {
            for (i, row) in self.rows.iter_mut().enumerate().take(end).skip(start) {
                ui.push_id(row.id, |ui| {
                    ui.label(trf("Paired reading {0}", &[("0", &(i + 1))]));
                    #[cfg(test)]
                    let mut hits = [None; 2];
                    ui.columns(2, |columns| {
                        let edits = row.values.iter_mut().zip(&mut row.refusals);
                        for (side, (column, (value, refusal))) in columns.iter_mut().zip(edits).enumerate() {
                            let previous_value = value.clone();
                            let previous_refusal = *refusal;
                            let _r = numeric_field(
                                column,
                                if side == 0 { tr("A reading") } else { tr("B reading") },
                                value,
                                refusal,
                            );
                            changed |= *value != previous_value || *refusal != previous_refusal;
                            #[cfg(test)]
                            {
                                hits[side] = Some(_r.rect);
                            }
                        }
                    });
                    #[cfg(test)]
                    visible_hits.push((i, hits));
                });
            }
        });
        #[cfg(test)]
        {
            self.hits.rows = visible_hits;
        }
        if changed {
            self.cache = None;
        }
        self.ensure_cache(a, b);
        let Some(cache) = &self.cache else { return };
        // Keep the calculation cached, not the localized text. A language
        // change never retains old-language labels or copy receipts.
        let display = match &cache.result {
            Ok(Some(report)) => report.summary(),
            Ok(None) => tr(
                "Type A paired repeatability: unknown. Complete every entered pair; no partial or omitted rows used.",
            )
            .to_owned(),
            Err(error) => trf("Type A paired repeatability: not calculated. {0}", &[("0", &error.message())]),
        };
        ui.label(&display);
        ui.hyperlink_to(
            tr("Basis: NIST Type A standard uncertainty"),
            "https://www.nist.gov/pml/nist-technical-note-1297/nist-tn-1297-3-type-evaluation-standard-uncertainty",
        );
        ui.hyperlink_to(
            tr("Basis: NIST analysis of paired observations"),
            "https://www.itl.nist.gov/div898/handbook/prc/section3/prc311.htm",
        );
        let _copy = ui.button(tr("Copy paired repeatability study"));
        #[cfg(test)]
        {
            self.hits.copy = Some(_copy.rect);
        }
        if _copy.clicked() {
            let receipt = match &cache.result {
                Ok(Some(report)) => report.receipt(),
                _ => display,
            };
            ui.ctx().copy_text(trf(
                "Sample A: {0}\n\nSample B: {1}\n\n{2}",
                &[("0", &a.receipt()), ("1", &b.receipt()), ("2", &receipt)],
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::MeasurementState;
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
    fn field_at(s: &MeasurementState, row: usize, side: usize) -> Pos2 {
        s.repeatability.hits.rows.iter().find(|(i, _)| *i == row).unwrap().1[side].unwrap().center()
    }
    #[test]
    fn measurement_native_paired_repeatability_rows_and_source_ownership() {
        let ctx = Context::default();
        let candidate = lookup_notation("5R 4/6").unwrap();
        let mut s = MeasurementState::default();
        let mut time = 0.;
        let mut frame = |s: &mut MeasurementState, events| {
            time += 1. / 60.;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 3800.))),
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
            click(s, at, frame)
                .platform_output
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

        frame(&mut s, vec![]);
        frame(&mut s, vec![]);
        let at = s.hits.demo.unwrap().center();
        click(&mut s, at, &mut frame);
        let a = s.slots[0].record.clone().unwrap();
        let b = s.slots[1].record.clone().unwrap();
        let normal = normal_copy(&mut s, &mut frame);
        let at = s.hits.atlas.unwrap().center();
        click(&mut s, at, &mut frame);
        let atlas = s.report.unwrap();
        assert!(s.repeatability.hits.copy.is_none());
        let at = s.repeatability.hits.open.unwrap().center();
        click(&mut s, at, &mut frame);
        assert_eq!(s.repeatability.coordinate, Coordinate::Lightness);
        assert_eq!(s.repeatability.rows.len(), MIN_PAIRS);
        assert!(s.repeatability.cache.as_ref().unwrap().result.is_err());
        let at = s.repeatability.hits.confirm.unwrap().center();
        click(&mut s, at, &mut frame);
        assert_eq!(s.repeatability.cache.as_ref().unwrap().result, Ok(None));
        for (row, side, token) in [(0, 0, "40"), (0, 1, "41"), (1, 0, "44"), (1, 1, "45")] {
            let at = field_at(&s, row, side);
            entry(&mut s, at, token, &mut frame);
        }
        let same = s.repeatability.cache.as_ref().unwrap().result.as_ref().unwrap().as_ref().unwrap();
        assert_eq!((same.recorded_a, same.recorded_b, same.mean_difference, same.standard_of_mean), (51., 54., 1., 0.));
        let at = field_at(&s, 0, 1);
        entry(&mut s, at, "45", &mut frame);
        let at = field_at(&s, 1, 1);
        entry(&mut s, at, "41", &mut frame);
        let changed = s.repeatability.cache.as_ref().unwrap().result.as_ref().unwrap().as_ref().unwrap().clone();
        assert_eq!(changed.mean_difference, 1.);
        assert!((changed.sample_sd - 32_f64.sqrt()).abs() < 1e-12);
        assert!((changed.standard_of_mean - 4.).abs() < 1e-12);
        let at = s.repeatability.hits.copy.unwrap().center();
        assert_eq!(
            copy(&mut s, at, &mut frame),
            format!("Sample A: {}\n\nSample B: {}\n\n{}", a.receipt(), b.receipt(), changed.receipt())
        );
        assert_eq!(normal_copy(&mut s, &mut frame), normal);
        assert_eq!(s.report, Some(atlas));

        // The genuine numeric editors invalidate the completed cache on
        // semantic underflow and rejected overlong edits. No stale result.
        let at = field_at(&s, 0, 0);
        entry(&mut s, at, "1e-400", &mut frame);
        let result = s.repeatability.cache.as_ref().unwrap().result.as_ref().unwrap_err().message();
        assert!(result.contains(DraftError::Underflow.message()) && result.contains("Paired reading 1, sample A"));
        let at = s.repeatability.hits.copy.unwrap().center();
        let refused = copy(&mut s, at, &mut frame);
        assert!(refused.contains(DraftError::Underflow.message()));
        assert!(!refused.contains("Type A standard uncertainty of their mean"));
        let at = field_at(&s, 0, 0);
        entry(&mut s, at, "40", &mut frame);
        let at = field_at(&s, 0, 1);
        entry(&mut s, at, &"1".repeat(65), &mut frame);
        assert_eq!(s.repeatability.rows[0].values[1], "45");
        assert!(s.repeatability.cache.as_ref().unwrap().result.is_err());
        let at = field_at(&s, 0, 1);
        entry(&mut s, at, "45", &mut frame);
        assert_eq!(s.repeatability.cache.as_ref().unwrap().result, Ok(Some(changed)));

        // Add three rows: page 2 owns its one blank row; earlier rows
        // stay exact and all rows must be completed. No stale cached mean.
        for _ in 0..3 {
            let at = s.repeatability.hits.add.unwrap().center();
            click(&mut s, at, &mut frame);
        }
        assert_eq!(s.repeatability.page, 1);
        assert_eq!(s.repeatability.rows.len(), 5);
        assert!(!s.repeatability.confirmed);
        assert_eq!(s.repeatability.rows[0].values, ["40", "45"].map(str::to_owned));
        let old_id = s.repeatability.rows[4].id;
        let at = s.repeatability.hits.confirm.unwrap().center();
        click(&mut s, at, &mut frame);
        assert_eq!(s.repeatability.cache.as_ref().unwrap().result, Ok(None));
        let at = field_at(&s, 4, 0);
        entry(&mut s, at, "101", &mut frame);
        assert!(
            s.repeatability
                .cache
                .as_ref()
                .unwrap()
                .result
                .as_ref()
                .unwrap_err()
                .message()
                .contains("Paired reading 5, sample A")
        );
        let at = field_at(&s, 4, 0);
        entry(&mut s, at, "42", &mut frame);
        let at = s.repeatability.hits.previous.unwrap().center();
        click(&mut s, at, &mut frame);
        assert_eq!(s.repeatability.page, 0);
        let at = s.repeatability.hits.next.unwrap().center();
        click(&mut s, at, &mut frame);
        assert_eq!(s.repeatability.rows[4].values[0], "42");
        let at = s.repeatability.hits.remove.unwrap().center();
        click(&mut s, at, &mut frame);
        assert_eq!(s.repeatability.page, 0);
        let at = s.repeatability.hits.add.unwrap().center();
        click(&mut s, at, &mut frame);
        assert_ne!(s.repeatability.rows[4].id, old_id);
        assert!(s.repeatability.rows[4].values.iter().all(String::is_empty));
        let at = s.repeatability.hits.coordinates[1].unwrap().center();
        click(&mut s, at, &mut frame);
        assert_eq!(s.repeatability.coordinate, Coordinate::A);
        assert_eq!(s.repeatability.rows.len(), MIN_PAIRS);
        assert!(!s.repeatability.confirmed);
        assert!(s.repeatability.rows.iter().all(|row| row.values.iter().all(String::is_empty)));
        assert_eq!(normal_copy(&mut s, &mut frame), normal);
        assert_eq!(s.slots[0].record.as_ref(), Some(&a));
        assert_eq!(s.slots[1].record.as_ref(), Some(&b));
        assert_eq!(s.report, Some(atlas));

        let at = s.hits.first_value.unwrap().center();
        entry(&mut s, at, "52", &mut frame);
        assert!(s.slots[0].record.is_none() && s.repeatability.pair.is_none());
        assert!(s.repeatability.cache.is_none() && s.repeatability.hits.open.is_none());
        let at = s.hits.record.unwrap().center();
        click(&mut s, at, &mut frame);
        assert!(s.slots[0].record.is_some());
        assert_eq!(s.repeatability.coordinate, Coordinate::Lightness);
        assert!(!s.repeatability.confirmed);
        assert!(s.repeatability.rows.iter().all(|row| row.values.iter().all(String::is_empty)));
        assert_eq!(s.slots[1].record.as_ref(), Some(&b));
        eprintln!("NATIVE DETACHED TYPE A PAIRED REPEATABILITY EXECUTED");
    }
}
