//! Local diagnostic only; never returns an RGB, material slot or palette.
use super::*;
use menrva_core::pigment_mixture::conditioning::{
    self as cond, BandStudy, Bounds, CsvSourceReceipt, Interval, Readings, Study,
};
use std::cmp::Ordering;

struct Imported {
    label: String,
    readings: Readings,
    receipt: CsvSourceReceipt,
}
#[derive(Clone, Debug, PartialEq)]
enum EvaluatedSource {
    Authored { k: f64, s: f64 },
    Imported { label: String, receipt: CsvSourceReceipt },
}
/// All attribution belongs to the successful calculation. It is not
/// reconstructed from editable controls, a current filename or a later
/// re-import of an equal-valued table.
#[derive(Clone, Debug, PartialEq)]
struct Evaluated {
    study: Study,
    source: EvaluatedSource,
    model_units: bool,
    counts: ReportCounts,
}
type ReportCounts = (usize, usize, usize, usize);
#[cfg(test)]
std::thread_local! {
    static COUNT_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static FORMER_COUNT_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
impl Evaluated {
    fn new(study: Study, source: EvaluatedSource, model_units: bool) -> Self {
        // Only a successfully admitted study gets summary ownership.
        // Keep numeric counts with its immutable bands, not a localized
        // line, current filename or draft controls.
        let mut counts = (0, 0, 0, 0);
        for b in &study.bands {
            #[cfg(test)]
            COUNT_VISITS.with(|work| work.set(work.get() + 1));
            counts.0 += usize::from(b.nominal.is_ok());
            counts.1 += usize::from(b.weak_backing());
            counts.2 += usize::from(b.overlap());
            counts.3 += usize::from(matches!(b.bounds, Bounds::Enclosure { .. }));
        }
        Self { study, source, model_units, counts }
    }
    fn source_text(&self) -> String {
        match &self.source {
            EvaluatedSource::Authored { k, s } => format!(
                "Authored virtual uniform K={k:.17e} S={s:.17e}; film readings rounded only for a nonzero step", // i18n: literal — canonical receipt.
            ),
            EvaluatedSource::Imported { label, receipt } => {
                let [first, last, step] = receipt.grid();
                format!(
                    "Local drawdown readings: {label}\nOriginal CSV bytes: {}\nOriginal CSV SHA-256: {}\nSource format: UTF-8 CSV, four reflectance fractions\nOriginal CSV header: {}\nOriginal/calculation grid: {first}–{last} nm / {step} nm, {} rows\nDigest identifies original admitted bytes, not validated measurement hardware or a retained copy of the file.", // i18n: literal — canonical receipt.
                    receipt.byte_count(),
                    receipt.sha256(),
                    receipt.header(),
                    receipt.rows(),
                )
            }
        }
    }
    fn units(&self) -> &'static str {
        if self.model_units {
            "virtual inverse length; thickness in virtual length"
        } else {
            "declared mm⁻¹; thickness in mm; not instrument verified"
        }
    }
    fn show_source(&self, ui: &mut Ui) {
        ui.small(tr("Evaluated source (frozen at calculation)"));
        match &self.source {
            EvaluatedSource::Authored { k, s } => {
                ui.small(format!("{} · K {k} · S {s}", tr("Authored virtual model")));
            }
            EvaluatedSource::Imported { label, receipt } => {
                ui.small(format!("{}: {label}", tr("Evaluated table")));
                ui.monospace(format!("{}: {}", tr("Evaluated CSV SHA-256"), receipt.sha256()));
                let [first, last, step] = receipt.grid();
                ui.small(format!(
                    "{} · {} {} · {} {} · {first}–{last} nm / {step} nm",
                    tr("UTF-8 CSV, four reflectance fractions"),
                    receipt.byte_count(),
                    tr("original bytes"),
                    receipt.rows(),
                    tr("rows"),
                ));
            }
        }
        ui.small(if self.model_units {
            tr("Evaluated units: model / virtual length")
        } else {
            tr("Evaluated units: declared measurements / mm, not instrument verified")
        });
    }
}
pub(super) struct ConditioningPanel {
    authored: bool,
    k: f64,
    s: f64,
    d: f64,
    g0: f64,
    g1: f64,
    step: f64,
    imported: Option<Imported>,
    model_units: bool,
    confirmed: bool,
    band: usize,
    report: Option<Evaluated>,
    status: Option<String>,
    #[cfg(test)]
    pub(super) evaluate_rect: Option<Rect>,
    #[cfg(test)]
    pub(super) copy_rect: Option<Rect>,
    #[cfg(test)]
    confirm_rect: Option<Rect>,
    #[cfg(test)]
    unit_rects: [Option<Rect>; 2],
}
impl Default for ConditioningPanel {
    fn default() -> Self {
        Self {
            authored: true,
            k: 0.8,
            s: 1.7,
            d: 0.37,
            g0: 0.04,
            g1: 0.91,
            step: 0.001,
            imported: None,
            model_units: true,
            confirmed: false,
            band: 0,
            report: None,
            status: None,
            #[cfg(test)]
            evaluate_rect: None,
            #[cfg(test)]
            copy_rect: None,
            #[cfg(test)]
            confirm_rect: None,
            #[cfg(test)]
            unit_rects: [None; 2],
        }
    }
}
impl ConditioningPanel {
    fn changed(&mut self) {
        self.report = None;
        self.status = None;
    }
    fn preset(&mut self, k: f64, s: f64, d: f64, g0: f64, g1: f64) {
        self.authored = true;
        self.k = k;
        self.s = s;
        self.d = d;
        self.g0 = g0;
        self.g1 = g1;
        self.step = 0.001;
        self.model_units = true;
        self.confirmed = false;
        self.changed();
    }
    fn import(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let (readings, receipt) = Readings::from_csv_with_receipt(bytes).map_err(|e| e.to_string())?;
        self.imported = Some(Imported { label: source_label(name), readings, receipt });
        self.authored = false;
        self.model_units = true;
        self.confirmed = false;
        self.changed();
        Ok(())
    }
    fn evaluate(&mut self) {
        self.report = None;
        let result = (|| -> Result<Evaluated, String> {
            if self.authored {
                let input = Readings::virtual_uniform(self.k, self.s, self.d, self.g0, self.g1, self.step)
                    .map_err(|e| e.to_string())?;
                let study = cond::analyze(&input, self.d, self.step).map_err(|e| e.to_string())?;
                Ok(Evaluated::new(study, EvaluatedSource::Authored { k: self.k, s: self.s }, true))
            } else {
                if !self.confirmed {
                    return Err(tr("Confirm the local drawdown assumptions first").into());
                }
                let source = self.imported.as_ref().ok_or_else(|| tr("No admitted local drawdown table").to_owned())?;
                let study = cond::analyze(&source.readings, self.d, self.step).map_err(|e| e.to_string())?;
                Ok(Evaluated::new(
                    study,
                    EvaluatedSource::Imported { label: source.label.clone(), receipt: source.receipt.clone() },
                    self.model_units,
                ))
            }
        })();
        match result {
            Ok(report) => {
                self.report = Some(report);
                self.status = None;
            }
            Err(e) => self.status = Some(e),
        }
    }
    // Former exact four-scan reduction remains only for native parity.
    #[cfg(test)]
    fn counts(report: &Study) -> ReportCounts {
        let visit = || FORMER_COUNT_VISITS.with(|work| work.set(work.get() + 1));
        (
            report
                .bands
                .iter()
                .filter(|b| {
                    visit();
                    b.nominal.is_ok()
                })
                .count(),
            report
                .bands
                .iter()
                .filter(|b| {
                    visit();
                    b.weak_backing()
                })
                .count(),
            report
                .bands
                .iter()
                .filter(|b| {
                    visit();
                    b.overlap()
                })
                .count(),
            report
                .bands
                .iter()
                .filter(|b| {
                    visit();
                    matches!(b.bounds, Bounds::Enclosure { .. })
                })
                .count(),
        )
    }
    fn range(i: Interval) -> String {
        format!("[{:.9e}, {:.9e}]", i.lo, i.hi)
    }
    fn exact_range(i: Interval) -> String {
        format!("[{:.17e}, {:.17e}]", i.lo, i.hi)
    }
    fn display_range(i: Interval, concealed: bool) -> String {
        if concealed { Self::exact_range(i) } else { Self::range(i) }
    }
    // Parse only a presentation string, never feed it back to a study.
    // The conservative nearby test avoids even this small formatting work
    // for ordinary bands. A displayed value has either nine fractional
    // digits or ten significant digits in the existing scientific range.
    fn compact_value(value: f64, scientific: bool) -> Option<f64> {
        if scientific { format!("{value:.9e}").parse().ok() } else { format!("{value:.9}").parse().ok() }
    }
    fn concealed_boundary(value: f64, boundary: f64, direction: Ordering, scientific: bool) -> bool {
        let nearby = if scientific { boundary.abs() * 2e-9 } else { 1e-9 };
        value.partial_cmp(&boundary) == Some(direction)
            && (value - boundary).abs() <= nearby
            && Self::compact_value(value, scientific)
                .is_some_and(|shown| shown.partial_cmp(&boundary) != Some(direction))
    }
    fn concealed_interval_gap(a: Interval, b: Interval) -> bool {
        // Only actual non-overlap can appear as overlap after monotone
        // rounding. Work with the two opposing endpoints, in either order.
        let (left, right) = if a.hi < b.lo {
            (a.hi, b.lo)
        } else if b.hi < a.lo {
            (b.hi, a.lo)
        } else {
            return false;
        };
        right - left <= right.abs() * 2e-9
            && Self::compact_value(left, true)
                .zip(Self::compact_value(right, true))
                .is_some_and(|(shown_left, shown_right)| shown_left >= shown_right)
    }
    fn text(report: &Evaluated) -> String {
        let study = &report.study;
        let mut text = format!(
            "Two-backing inverse resolution study — model only\n{}\n{}\nCommon exact thickness assumption: {:.17e}\nAbsolute reading step: {:.17e}, independent ±half-step clipped to 0–1\nBackings held exact; componentwise enclosures are not confidence intervals, jointly attainable ranges, or certified metrology.\n",
            report.source_text(),
            report.units(),
            study.thickness,
            study.step
        );
        text.push_str("nm\tdark backing\tlight backing\tfilm/dark\tfilm/light\tdark observed interval\tlight observed interval\tstrict nominal K,S or refusal\tresolution result\tR interval\tT interval\tK interval\tS interval\n");
        for b in &study.bands {
            let nominal = match b.nominal {
                Ok((k, s)) => format!("{k:.17e},{s:.17e}"),
                Err(e) => e.to_string(),
            };
            let blank = String::from("—");
            let (r, t, k, s) = match b.bounds {
                Bounds::Enclosure { r, t, k, s } => {
                    (Self::exact_range(r), Self::exact_range(t), Self::exact_range(k), Self::exact_range(s))
                }
                Bounds::TransmissionUnresolved { r, t } => {
                    (Self::exact_range(r), Self::exact_range(t), blank.clone(), blank)
                }
                _ => (blank.clone(), blank.clone(), blank.clone(), blank),
            };
            text.push_str(&format!(
                "{}\t{:.17e}\t{:.17e}\t{:.17e}\t{:.17e}\t{}\t{}\t{}\t{}\t{r}\t{t}\t{k}\t{s}\n",
                b.nm,
                b.g0,
                b.g1,
                b.y0,
                b.y1,
                Self::exact_range(b.observed0),
                Self::exact_range(b.observed1),
                nominal,
                b.bounds.label()
            ));
        }
        text
    }
    #[cfg(test)]
    pub(super) fn fixture_report(&self) -> Option<&Study> {
        self.report.as_ref().map(|r| &r.study)
    }
    fn band_ui(ui: &mut Ui, b: &BandStudy) {
        ui.strong(format!("{} nm", b.nm));
        let contrast = b.contrast();
        let backings = tr("Backings:");
        if Self::concealed_boundary(contrast, mix::MIN_BACKING_CONTRAST, Ordering::Less, false) {
            // Keep this existing comparison line, revealing the numerical
            // guard only when its compact display would disagree with it.
            ui.label(format!("{} {:.9}  /  {:.9}  ·  Δ {:.17e}", backings, b.g0, b.g1, contrast));
        } else {
            ui.label(format!("{} {:.9}  /  {:.9}  ·  Δ {:.9}", backings, b.g0, b.g1, contrast));
        }
        ui.label(format!("{} {:.9}  /  {:.9}  ·  Δ {:.9}", tr("Film readings:"), b.y0, b.y1, b.film_separation()));
        let hidden_gap = Self::concealed_interval_gap(b.observed0, b.observed1);
        ui.small(format!(
            "{} {} / {}",
            tr("Admitted reading intervals:"),
            Self::display_range(b.observed0, hidden_gap),
            Self::display_range(b.observed1, hidden_gap)
        ));
        if b.weak_backing() {
            ui.label(tr("Backing contrast below the existing strict fit guard (0.05). A resolution enclosure does not override it."));
        }
        if b.overlap() {
            ui.label(tr("Observed reading intervals overlap: the measured contrast does not separate a positive transmitted signal."));
        }
        match b.nominal {
            Ok((k, s)) => {
                ui.label(format!("{} K={k:.9e}  S={s:.9e}", tr("Strict point fit:")));
            }
            Err(e) => {
                ui.label(format!("{} {e}", tr("Strict point fit refused:")));
            }
        }
        ui.strong(tr(b.bounds.label()));
        match b.bounds {
            Bounds::Enclosure { r, t, k, s } => {
                ui.label(format!(
                    "R  {}\nT  {}\nK  {}\nS  {}",
                    Self::range(r),
                    Self::range(t),
                    Self::display_range(
                        k,
                        Self::concealed_boundary(k.hi, mix::MAX_COEFFICIENT, Ordering::Greater, true)
                    ),
                    Self::display_range(
                        s,
                        Self::concealed_boundary(s.hi, mix::MAX_COEFFICIENT, Ordering::Greater, true)
                    )
                ));
                if k.hi > mix::MAX_COEFFICIENT || s.hi > mix::MAX_COEFFICIENT {
                    ui.small(tr("Enclosure extends beyond the strict fit coefficient range; it is diagnostic only."));
                }
            }
            Bounds::TransmissionUnresolved { r, t } => {
                ui.label(format!(
                    "R  {}\nT  {}",
                    Self::range(r),
                    Self::display_range(
                        t,
                        Self::concealed_boundary(t.lo, mix::MIN_FIT_TRANSMITTANCE, Ordering::Less, true)
                    )
                ));
                ui.small(tr("No reliable positive lower transmission bound at the strict inverse threshold (0.000001). Separate finite K and S ranges are not reported."));
            }
            _ => {}
        }
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        self.show_with_counts(ui, |report| report.counts);
    }
    fn show_with_counts(&mut self, ui: &mut Ui, get_counts: impl FnOnce(&Evaluated) -> ReportCounts) {
        #[cfg(test)]
        {
            self.evaluate_rect = None;
            self.copy_rect = None;
            self.confirm_rect = None;
            self.unit_rects = [None; 2];
        }
        ui.label(tr("How much separate absorption/scattering information survives finite reflectance resolution? Two known opaque backings, identical homogeneous diffuse film of one known positive thickness, same preparation and measurement setup. No RGB or pigment identification."));
        ui.small(tr("Both backing readings and thickness are held exact; only the two film-over-backing readings have an independently declared ±half-step resolution window. Not calibrated instrument uncertainty, confidence intervals, or a guarantee that all—or any—interval combinations fit."));
        ui.horizontal_wrapped(|ui| {
            let mut changed = ui.selectable_value(&mut self.authored, true, tr("Authored model")).changed();
            changed |= ui
                .add_enabled_ui(self.imported.is_some(), |ui| {
                    ui.selectable_value(&mut self.authored, false, tr("Local readings"))
                })
                .inner
                .changed();
            if changed {
                self.confirmed = false;
                self.changed();
            }
            if ui.button(tr("Import drawdown CSV")).clicked()
                && let Some(chosen) = PigmentPanel::pick_bytes(tr("Choose local four-reading drawdown table"))
            {
                if let Err(e) = chosen.and_then(|(name, bytes)| self.import(&name, &bytes)) {
                    self.status = Some(e);
                }
            }
        });
        ui.small(format!("{} · {}", cond::CSV_HEADER, tr("81 ascending 5 nm rows, 380–780; reflectance fractions")));
        if self.authored {
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("Strong contrast")).clicked() {
                    self.preset(0.8, 1.7, 0.37, 0.04, 0.91);
                }
                if ui.button(tr("Weak contrast")).clicked() {
                    self.preset(0.8, 1.7, 0.37, 0.48, 0.52);
                }
                if ui.button(tr("Nearly identical")).clicked() {
                    self.preset(0.8, 1.7, 0.37, 0.4999, 0.5001);
                }
                if ui.button(tr("Opaque limit")).clicked() {
                    self.preset(200., 100., 2., 0., 1.);
                }
            });
            let mut dirty = false;
            ui.horizontal_wrapped(|ui| {
                for (value, prefix, range) in [
                    (&mut self.k, "K ", 0.0..=mix::MAX_COEFFICIENT),
                    (&mut self.s, "S ", 0.0..=mix::MAX_COEFFICIENT),
                    (&mut self.g0, "Dark ", 0.0..=1.),
                    (&mut self.g1, "Light ", 0.0..=1.),
                ] {
                    dirty |= ui.add(egui::DragValue::new(value).range(range).speed(0.001).prefix(prefix)).changed();
                }
            });
            if dirty {
                self.changed();
            }
            ui.small(tr("Original constant-band examples use the actual forward film model, then round each film reading to the selected step. They are not real measured pigments."));
        } else {
            if let Some(source) = &self.imported {
                ui.small(format!("{}: {}", tr("Admitted table"), source.label));
                ui.monospace(format!("{}: {}", tr("Original CSV SHA-256"), source.receipt.sha256()));
                ui.small(format!(
                    "{} {} · {}",
                    source.receipt.byte_count(),
                    tr("original bytes"),
                    tr("UTF-8 CSV, four reflectance fractions")
                ));
            }
            let before = self.model_units;
            ui.horizontal_wrapped(|ui| {
                let _model = ui.selectable_value(&mut self.model_units, true, tr("Model / virtual length"));
                let _measured = ui.selectable_value(&mut self.model_units, false, tr("Declared measurements / mm"));
                #[cfg(test)]
                {
                    self.unit_rects = [Some(_model.rect), Some(_measured.rect)];
                }
            });
            if before != self.model_units {
                self.confirmed = false;
                self.changed();
            }
            ui.small(tr("Explicitly declare the shared film thickness and reading resolution. The table supplies the four exact recorded fractions; the app does not alter, round or fit-repair any imported row."));
        }
        let mut dirty = false;
        ui.horizontal_wrapped(|ui| {
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut self.d)
                        .range(0.000001..=mix::MAX_THICKNESS)
                        .speed(0.001)
                        .prefix(tr("Common thickness ")),
                )
                .changed();
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut self.step)
                        .range(0.0..=cond::MAX_RESOLUTION)
                        .speed(0.0001)
                        .max_decimals(9)
                        .prefix(tr("Resolution step ")),
                )
                .changed();
            if ui.button(tr("Exact readings (zero step)")).clicked() {
                self.step = 0.;
                dirty = true;
            }
        });
        if dirty {
            self.confirmed = false;
            self.changed();
        }
        ui.small(tr("Readings step: zero or 0.000000001–0.1 absolute reflectance fraction. Values remain unweighted 5 nm samples."));
        if !self.authored {
            let confirm=ui.checkbox(&mut self.confirmed,tr("Confirm common positive film thickness, exact backing assumptions, shared preparation/geometry, and declared film-reading resolution."));
            #[cfg(test)]
            {
                self.confirm_rect = Some(confirm.rect);
            }
            if confirm.changed() {
                self.changed();
            }
        }
        let calculate = ui.add_enabled(
            self.authored || self.confirmed && self.imported.is_some(),
            egui::Button::new(tr("Evaluate inverse conditioning")),
        );
        #[cfg(test)]
        {
            self.evaluate_rect = Some(calculate.rect);
        }
        if calculate.clicked() {
            self.evaluate();
        }
        if let Some(status) = &self.status {
            ui.label(status);
        }
        let Some(report) = &self.report else {
            return;
        };
        report.show_source(ui);
        let study = &report.study;
        let (fit, weak, overlap, bounds) = get_counts(report);
        ui.label(format!(
            "{} {fit}/{} · {} {weak} · {} {overlap} · {} {bounds}",
            tr("Strict point-fit bands"),
            mix::N,
            tr("weak backing"),
            tr("overlapping readings"),
            tr("conditional finite enclosures")
        ));
        ui.add(egui::Slider::new(&mut self.band, 0..=mix::N - 1).text(tr("5 nm band index (0 = 380 nm)")));
        if let Some(b) = study.bands.get(self.band) {
            Self::band_ui(ui, b);
        }
        ui.small(tr("Ranges are componentwise, not necessarily jointly attainable or tight. Floating-point model arithmetic is not certified interval metrology. No correction for surface reflection, nonuniform thickness, covariance or model discrepancy."));
        let copy = ui.button(tr("Copy full inverse diagnostic"));
        #[cfg(test)]
        {
            self.copy_rect = Some(copy.rect);
        }
        if copy.clicked() {
            ui.ctx().copy_text(Self::text(report));
        }
        ui.small(tr("Study only. This cannot replace a pigment slot, create a palette, infer paint from RGB, or change the canvas."));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, OutputCommand, PointerButton, Pos2, RawInput};
    fn frame_output(ctx: &Context, p: &mut ConditioningPanel, events: Vec<Event>) -> egui::FullOutput {
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 1400.))),
                events,
                ..Default::default()
            },
            |ui| p.show(ui),
        );
        let drew = !output.shapes.is_empty();
        output.textures_delta.clear();
        assert!(drew);
        output
    }
    fn frame(ctx: &Context, p: &mut ConditioningPanel, events: Vec<Event>) -> Vec<OutputCommand> {
        frame_output(ctx, p, events).platform_output.commands
    }
    fn click(ctx: &Context, p: &mut ConditioningPanel, r: Rect) -> Vec<OutputCommand> {
        let at = r.center();
        let events = |pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        frame(ctx, p, events(true));
        let result = frame(ctx, p, events(false));
        frame(ctx, p, vec![]);
        result
    }
    #[test]
    fn native_inverse_drawdown_same_name_byte_provenance_and_refused_import_keep_evaluated_source() {
        fn has_text(s: &egui::Shape, expected: &str, clip: Rect) -> bool {
            match s {
                egui::Shape::Text(t) => t.galley.text() == expected && clip.contains(t.pos + t.galley.size() / 2.),
                egui::Shape::Vec(v) => v.iter().any(|s| has_text(s, expected, clip)),
                _ => false,
            }
        }
        let contains_text =
            |out: &egui::FullOutput, text: &str| out.shapes.iter().any(|s| has_text(&s.shape, text, s.clip_rect));
        let copy = |ctx: &Context, p: &mut ConditioningPanel| {
            frame(ctx, p, vec![]);
            let r = p.copy_rect.expect("actual native inverse Copy control");
            let copied: Vec<_> = click(ctx, p, r)
                .into_iter()
                .filter_map(|cmd| match cmd {
                    OutputCommand::CopyText(text) => Some(text),
                    _ => None,
                })
                .collect();
            assert_eq!(copied.len(), 1);
            assert_eq!(copied[0], ConditioningPanel::text(p.report.as_ref().unwrap()));
            copied.into_iter().next().unwrap()
        };
        let eval = |ctx: &Context, p: &mut ConditioningPanel| {
            frame(ctx, p, vec![]);
            let r = p.evaluate_rect.unwrap();
            click(ctx, p, r);
        };
        let confirm = |ctx: &Context, p: &mut ConditioningPanel| {
            frame(ctx, p, vec![]);
            let r = p.confirm_rect.unwrap();
            click(ctx, p, r);
            assert!(p.confirmed);
        };
        let declared = |ctx: &Context, p: &mut ConditioningPanel| {
            frame(ctx, p, vec![]);
            let r = p.unit_rects[1].unwrap();
            click(ctx, p, r);
            assert!(!p.model_units);
        };
        let mut a = format!("{}\n", cond::CSV_HEADER);
        let mut b = format!("{}\r\n", cond::CSV_HEADER);
        for nm in mix::wavelengths() {
            a.push_str(&format!("{nm},0,1,0.1,0.3\n"));
            b.push_str(&format!("{nm},0.0,1.0,.1,.3\r\n"));
        }
        let hash_a = "f951ff8667d7889ba3e2f73f4ef3dbab3a0a29c5e816f6ed997d57f4a3962298";
        let hash_b = "6013757a4b8feca87af2acfc36242afe28f2c7e68e05235f05ce6a635ce8ccf4";
        let name = "Same drawdown.csv";
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut p = ConditioningPanel::default();
        // This is the exact owner called after selecting a local file.
        // Import itself never runs Evaluate or supplies confirmation.
        p.import(name, a.as_bytes()).unwrap();
        frame(&ctx, &mut p, vec![]);
        eval(&ctx, &mut p);
        assert!(p.report.is_none() && p.copy_rect.is_none());
        declared(&ctx, &mut p);
        assert!(!p.confirmed);
        confirm(&ctx, &mut p);
        eval(&ctx, &mut p);
        let first = p.report.as_ref().unwrap().clone();
        let output = frame_output(&ctx, &mut p, vec![]);
        assert!(contains_text(&output, &format!("{}: {hash_a}", tr("Original CSV SHA-256"))));
        assert!(contains_text(&output, &format!("{}: {hash_a}", tr("Evaluated CSV SHA-256"))));
        assert!(contains_text(&output, tr("Evaluated units: declared measurements / mm, not instrument verified")));
        assert!(contains_text(
            &output,
            &format!(
                "{} · 1366 {} · 81 {} · 380–780 nm / 5 nm",
                tr("UTF-8 CSV, four reflectance fractions"),
                tr("original bytes"),
                tr("rows")
            )
        ));
        let first_copy = copy(&ctx, &mut p);
        assert!(first_copy.contains(&format!("Local drawdown readings: {name}")));
        assert!(first_copy.contains("Original CSV bytes: 1366"));
        assert!(first_copy.contains(&format!("Original CSV SHA-256: {hash_a}")));
        assert!(first_copy.contains(&format!("Original CSV header: {}", cond::CSV_HEADER)));
        assert!(first_copy.contains("Original/calculation grid: 380–780 nm / 5 nm, 81 rows"));
        assert!(first_copy.contains("Source format: UTF-8 CSV, four reflectance fractions"));
        assert!(first_copy.contains("declared mm⁻¹; thickness in mm; not instrument verified"));
        assert!(!first_copy.contains(hash_b));
        assert_eq!(first.study.bands.len(), mix::N);
        let (k, s) = first.study.bands[0].nominal.unwrap();
        assert!((k - 1.786305425150982).abs() < 1e-9);
        assert!((s - 0.5670810873495182).abs() < 1e-9);

        // Actual malformed replacement leaves the prior admitted source,
        // declarations, evaluated report, visible identity and Copy alone.
        let bad = a.replace("385,0,1,0.1,0.3", "380,0,1,0.1,0.3");
        let error = p.import(name, bad.as_bytes()).unwrap_err();
        p.status = Some(error); // same failure-result path as the native file picker
        let out = frame_output(&ctx, &mut p, vec![]);
        assert!(p.confirmed && !p.model_units);
        assert_eq!(p.report.as_ref(), Some(&first));
        assert_eq!(p.imported.as_ref().unwrap().receipt.sha256(), hash_a);
        assert!(contains_text(&out, &format!("{}: {hash_a}", tr("Evaluated CSV SHA-256"))));
        assert_eq!(copy(&ctx, &mut p), first_copy);

        // Different valid original bytes, same basename and all 81 equal
        // numeric rows: old report and confirmation must expire.
        p.import(name, b.as_bytes()).unwrap();
        let out = frame_output(&ctx, &mut p, vec![]);
        assert!(p.report.is_none() && p.copy_rect.is_none());
        assert!(!p.confirmed && p.model_units);
        assert!(contains_text(&out, &format!("{}: {hash_b}", tr("Original CSV SHA-256"))));
        assert!(!contains_text(&out, &format!("{}: {hash_a}", tr("Evaluated CSV SHA-256"))));
        eval(&ctx, &mut p);
        assert!(p.report.is_none());
        declared(&ctx, &mut p);
        confirm(&ctx, &mut p);
        eval(&ctx, &mut p);
        let second = p.report.as_ref().unwrap().clone();
        assert_eq!(second.study, first.study);
        assert_ne!(second, first);
        let second_copy = copy(&ctx, &mut p);
        assert!(second_copy.contains(&format!("Original CSV SHA-256: {hash_b}")));
        assert!(second_copy.contains("Original CSV bytes: 1610"));
        assert_eq!(first_copy.split_once("\nnm\t").unwrap().1, second_copy.split_once("\nnm\t").unwrap().1);
        assert_ne!(second_copy, first_copy);
        // The detached first report still owns its exact original identity.
        assert_eq!(ConditioningPanel::text(&first), first_copy);

        // Units-only change requires renewed confirmation and creates a new
        // evaluated declaration for the same data identity/numerical rows.
        frame(&ctx, &mut p, vec![]);
        let r = p.unit_rects[0].unwrap();
        click(&ctx, &mut p, r);
        assert!(p.model_units && !p.confirmed && p.report.is_none());
        frame(&ctx, &mut p, vec![]);
        assert!(p.copy_rect.is_none());
        confirm(&ctx, &mut p);
        eval(&ctx, &mut p);
        let model_copy = copy(&ctx, &mut p);
        assert_eq!(p.report.as_ref().unwrap().study, second.study);
        assert!(model_copy.contains(&format!("Original CSV SHA-256: {hash_b}")));
        assert!(model_copy.contains("virtual inverse length; thickness in virtual length"));
        assert_eq!(model_copy.split_once("\nnm\t").unwrap().1, second_copy.split_once("\nnm\t").unwrap().1);
        assert_eq!(ConditioningPanel::text(&second), second_copy);
    }

    #[test]
    fn actual_inverse_mixed_summary_is_owned_once_and_warm_native_draw_matches_former_four_scans() {
        let strong = Readings::virtual_uniform(0.8, 1.7, 0.37, 0.04, 0.91, 0.001).unwrap();
        let weak = Readings::virtual_uniform(0.8, 1.7, 0.37, 0.48, 0.52, 0.001).unwrap();
        let overlapping = Readings::virtual_uniform(0.8, 1.7, 0.37, 0.4999, 0.5001, 0.001).unwrap();
        let mut csv = format!("{}\n", cond::CSV_HEADER);
        for (i, nm) in mix::wavelengths().into_iter().enumerate() {
            let readings = if i < 40 {
                &strong
            } else if i < 60 {
                &weak
            } else {
                &overlapping
            };
            csv.push_str(&format!(
                "{nm},{},{},{},{}\n",
                readings.dark[i], readings.light[i], readings.film_over_dark[i], readings.film_over_light[i]
            ));
        }
        let ctxs = [Context::default(), Context::default()];
        for ctx in &ctxs {
            crate::look::install_fonts_now(ctx);
        }
        let mut panels = [ConditioningPanel::default(), ConditioningPanel::default()];
        for p in &mut panels {
            p.import("Mixed numerical drawdown", csv.as_bytes()).unwrap();
        }
        let source_receipt = panels[1].imported.as_ref().unwrap().receipt.clone();
        let mut time = 0.;
        let passes = [std::cell::Cell::new(0), std::cell::Cell::new(0)];
        let mut frame = |panels: &mut [ConditioningPanel; 2], events: Vec<Event>| {
            time += 1. / 60.;
            let mut outputs = Vec::new();
            for (i, (ctx, p)) in ctxs.iter().zip(panels.iter_mut()).enumerate() {
                let mut output = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 1400.))),
                        time: Some(time),
                        events: events.clone(),
                        ..Default::default()
                    },
                    |ui| {
                        passes[i].set(passes[i].get() + 1);
                        if i == 0 {
                            p.show_with_counts(ui, |report| ConditioningPanel::counts(&report.study));
                        } else {
                            p.show(ui);
                        }
                    },
                );
                output.textures_delta.clear();
                assert!(!output.shapes.is_empty());
                outputs.push(output);
            }
            let [old, actual]: [egui::FullOutput; 2] = outputs.try_into().ok().unwrap();
            assert_eq!(old.shapes, actual.shapes);
            assert_eq!(old.platform_output.commands, actual.platform_output.commands);
            actual
        };
        let click =
            |panels: &mut [ConditioningPanel; 2],
             rect: Rect,
             frame: &mut dyn FnMut(&mut [ConditioningPanel; 2], Vec<Event>) -> egui::FullOutput| {
                let pos = rect.center();
                let event = |pressed| {
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ]
                };
                frame(panels, event(true));
                let out = frame(panels, event(false));
                frame(panels, vec![]);
                out
            };
        COUNT_VISITS.with(|work| work.set(0));
        frame(&mut panels, vec![]);
        let rect = panels[1].confirm_rect.unwrap();
        click(&mut panels, rect, &mut frame);
        let rect = panels[1].evaluate_rect.unwrap();
        click(&mut panels, rect, &mut frame);
        assert_eq!(COUNT_VISITS.with(std::cell::Cell::get), 2 * mix::N); // one admitted evaluation per panel
        let evaluated = panels[1].report.as_ref().unwrap().clone();
        assert_eq!(evaluated.counts, (40, 41, 21, 60));
        assert_eq!(panels[0].report.as_ref(), Some(&evaluated));
        assert_eq!(evaluated.counts, ConditioningPanel::counts(&evaluated.study));
        assert!(matches!(&evaluated.source, EvaluatedSource::Imported { receipt, .. } if receipt == &source_receipt));
        let canonical = ConditioningPanel::text(&evaluated);

        // Compare the real shown UI against the former reductions, with
        // changing selected band. Both still format current localized
        // labels at render time rather than freezing label strings.
        COUNT_VISITS.with(|work| work.set(0));
        FORMER_COUNT_VISITS.with(|work| work.set(0));
        let baseline_passes = passes[0].get();
        for i in 0..120 {
            for p in &mut panels {
                p.band = i * 13 % mix::N;
            }
            frame(&mut panels, vec![]);
            assert_eq!(panels[1].report.as_ref(), Some(&evaluated));
        }
        assert_eq!(COUNT_VISITS.with(std::cell::Cell::get), 0);
        let old_visits = FORMER_COUNT_VISITS.with(std::cell::Cell::get);
        assert_eq!(old_visits, (passes[0].get() - baseline_passes) * 4 * mix::N);
        assert!(old_visits >= 120 * 4 * mix::N);
        let rect = panels[1].copy_rect.unwrap();
        let copied = click(&mut panels, rect, &mut frame);
        assert!(
            copied.platform_output.commands.iter().any(|c| matches!(c, OutputCommand::CopyText(s) if s == &canonical))
        );

        for p in &mut panels {
            let problem = p.import("Refused replacement", b"bad").unwrap_err();
            p.status = Some(problem);
        }
        frame(&mut panels, vec![]);
        assert_eq!(panels[1].report.as_ref(), Some(&evaluated));
        assert_eq!(COUNT_VISITS.with(std::cell::Cell::get), 0);
        let rect = panels[1].copy_rect.unwrap();
        let copied = click(&mut panels, rect, &mut frame);
        assert!(
            copied.platform_output.commands.iter().any(|c| matches!(c, OutputCommand::CopyText(s) if s == &canonical))
        );

        for p in &mut panels {
            p.d = 0.;
            p.evaluate();
            assert!(p.report.is_none() && p.status.is_some());
        }
        frame(&mut panels, vec![]);
        assert!(panels[1].copy_rect.is_none());
        assert_eq!(COUNT_VISITS.with(std::cell::Cell::get), 0);

        let mut authored = ConditioningPanel::default();
        authored.evaluate();
        let strong = authored.report.as_ref().unwrap();
        assert_eq!(strong.counts, (mix::N, 0, 0, mix::N));
        assert_eq!(strong.counts, ConditioningPanel::counts(&strong.study));
        assert_eq!(COUNT_VISITS.with(std::cell::Cell::get), mix::N);
    }

    #[test]
    fn actual_inverse_band_display_reveals_only_rounding_concealed_classifications() {
        fn report(g0: f64, g1: f64, y0: f64, y1: f64, thickness: f64) -> Evaluated {
            let mut csv = format!("{}\n", cond::CSV_HEADER);
            for nm in mix::wavelengths() {
                csv.push_str(&format!("{nm},{g0:.17e},{g1:.17e},{y0:.17e},{y1:.17e}\n"));
            }
            let mut p = ConditioningPanel::default();
            p.import("Exact local boundary fixture", csv.as_bytes()).unwrap();
            p.d = thickness;
            p.step = 0.;
            p.confirmed = true;
            p.evaluate();
            p.report.take().unwrap()
        }
        fn visible(report: &Evaluated) -> Vec<String> {
            fn collect(shape: &egui::Shape, texts: &mut Vec<String>) {
                match shape {
                    egui::Shape::Text(t) => texts.push(t.galley.text().to_owned()),
                    egui::Shape::Vec(s) => s.iter().for_each(|s| collect(s, texts)),
                    _ => {}
                }
            }
            let copy = ConditioningPanel::text(report);
            let ctx = Context::default();
            crate::look::install_fonts_now(&ctx);
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1300., 700.))),
                    ..Default::default()
                },
                |ui| ConditioningPanel::band_ui(ui, &report.study.bands[0]),
            );
            out.textures_delta.clear();
            let mut texts = vec![];
            for shape in &out.shapes {
                collect(&shape.shape, &mut texts);
            }
            assert_eq!(ConditioningPanel::text(report), copy);
            assert!(!texts.is_empty());
            texts
        }
        let guard = mix::MIN_BACKING_CONTRAST;
        for (contrast, reveal) in [(guard.next_down(), true), (guard, false), (guard.next_up(), false), (0.049, false)]
        {
            let source = Readings::virtual_uniform(0.8, 1.7, 0.37, 0., contrast, 0.).unwrap();
            let owner =
                report(source.dark[0], source.light[0], source.film_over_dark[0], source.film_over_light[0], 0.37);
            let b = &owner.study.bands[0];
            assert_eq!(b.contrast().to_bits(), contrast.to_bits());
            let shown = visible(&owner);
            let old = format!("{} {:.9}  /  {:.9}  ·  Δ {:.9}", tr("Backings:"), b.g0, b.g1, contrast);
            let full = format!("{} {:.9}  /  {:.9}  ·  Δ {:.17e}", tr("Backings:"), b.g0, b.g1, contrast);
            assert_eq!(shown.contains(&full), reveal);
            assert_eq!(shown.contains(&old), !reveal);
            assert_eq!(b.weak_backing(), contrast < guard);
        }

        for (a, reading_b, reveal) in
            [(0.25, 0.25000000001, true), (0.25000000001, 0.25, true), (0.25, 0.25, false), (0.25, 0.2501, false)]
        {
            let owner = report(0., 1., a, reading_b, 0.37);
            let b = &owner.study.bands[0];
            let shown = visible(&owner);
            let old = format!(
                "{} {} / {}",
                tr("Admitted reading intervals:"),
                ConditioningPanel::range(b.observed0),
                ConditioningPanel::range(b.observed1)
            );
            let full = format!(
                "{} {} / {}",
                tr("Admitted reading intervals:"),
                ConditioningPanel::exact_range(b.observed0),
                ConditioningPanel::exact_range(b.observed1)
            );
            assert_eq!(shown.contains(&full), reveal);
            assert_eq!(shown.contains(&old), !reveal);
            assert_eq!(b.overlap(), a == reading_b);
        }

        // A real positive lower-bound interval, widened by software
        // arithmetic around the existing threshold, can print as exactly
        // 1e-6 while the core correctly withholds finite K/S intervals.
        for (film_light, reveal) in [(1e-12, true), (0.99e-12, false)] {
            let owner = report(0., 1., 0., film_light, 0.37);
            let Bounds::TransmissionUnresolved { r, t } = owner.study.bands[0].bounds else {
                panic!("expected actual unresolved transmission");
            };
            assert!(t.lo < mix::MIN_FIT_TRANSMITTANCE);
            let shown = visible(&owner);
            let old = format!("R  {}\nT  {}", ConditioningPanel::range(r), ConditioningPanel::range(t));
            let full = format!("R  {}\nT  {}", ConditioningPanel::range(r), ConditioningPanel::exact_range(t));
            assert_eq!(shown.contains(&full), reveal);
            assert_eq!(shown.contains(&old), !reveal);
        }
        let owner = report(0., 1., 0., 1.000000001e-12, 0.37);
        let Bounds::Enclosure { r, t, k, s } = owner.study.bands[0].bounds else {
            panic!("expected admitted enclosure above threshold");
        };
        assert!(t.lo >= mix::MIN_FIT_TRANSMITTANCE);
        assert!(visible(&owner).contains(&format!(
            "R  {}\nT  {}\nK  {}\nS  {}",
            ConditioningPanel::range(r),
            ConditioningPanel::range(t),
            ConditioningPanel::range(k),
            ConditioningPanel::range(s)
        )));

        // Independently authored pure absorption or scattering numerical
        // boundary readings. They do not claim a valid point coefficient
        // above the model guard; the diagnostic may enclose such limits.
        for scattering in [false, true] {
            for (coefficient, reveal) in [
                (mix::MAX_COEFFICIENT + 0.0002, true),
                (mix::MAX_COEFFICIENT + 0.002, false),
                (mix::MAX_COEFFICIENT - 0.002, false),
            ] {
                let d = 1e-6;
                let (dark, light) = if scattering {
                    (coefficient * d / (1. + coefficient * d), 1.)
                } else {
                    (0., (-2. * coefficient * d).exp())
                };
                let owner = report(0., 1., dark, light, d);
                let Bounds::Enclosure { r, t, k, s } = owner.study.bands[0].bounds else {
                    panic!("expected actual coefficient enclosure");
                };
                let bounded = if scattering { s } else { k };
                assert_eq!(bounded.hi > mix::MAX_COEFFICIENT, coefficient > mix::MAX_COEFFICIENT);
                let shown = visible(&owner);
                let old = format!(
                    "R  {}\nT  {}\nK  {}\nS  {}",
                    ConditioningPanel::range(r),
                    ConditioningPanel::range(t),
                    ConditioningPanel::range(k),
                    ConditioningPanel::range(s)
                );
                let full = format!(
                    "R  {}\nT  {}\nK  {}\nS  {}",
                    ConditioningPanel::range(r),
                    ConditioningPanel::range(t),
                    ConditioningPanel::display_range(k, !scattering),
                    ConditioningPanel::display_range(s, scattering)
                );
                assert_eq!(shown.contains(&full), reveal);
                assert_eq!(shown.contains(&old), !reveal);
            }
        }
    }

    #[test]
    fn native_inverse_drawdown_actual_observation_difference_determines_nominal_fit() {
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let y0 = 0.75_f64;
        let mut csv = format!("{}\n", cond::CSV_HEADER);
        for (i, nm) in mix::wavelengths().into_iter().enumerate() {
            let y1 = f64::from_bits(y0.to_bits() + 1528 + (i % 3) as u64);
            csv.push_str(&format!("{nm},0.125,0.25,0.75,{y1:.17e}\n"));
        }
        let mut p = ConditioningPanel::default();
        p.import("Exact threshold synthetic drawdown", csv.as_bytes()).unwrap();
        p.d = 1.;
        p.step = 0.;
        for _ in 0..3 {
            frame(&ctx, &mut p, vec![]);
        }
        let at = p.confirm_rect.unwrap();
        click(&ctx, &mut p, at);
        assert!(p.confirmed);
        let at = p.evaluate_rect.unwrap();
        click(&ctx, &mut p, at);
        let report = p.report.as_ref().unwrap();
        let bands = &report.study.bands;
        assert_eq!(bands.len(), mix::N);
        assert_eq!(ConditioningPanel::counts(&report.study).0, 27);
        for (i, b) in bands.iter().enumerate() {
            assert_eq!(b.y1.to_bits(), y0.to_bits() + 1528 + (i % 3) as u64);
            if i % 3 == 2 {
                assert!(b.nominal.is_ok());
                let Bounds::Enclosure { t, .. } = b.bounds else {
                    panic!("not a determined bound: {:?}", b.bounds);
                };
                assert!(t.lo >= mix::MIN_FIT_TRANSMITTANCE);
            } else {
                assert_eq!(b.nominal, Err(mix::Error::DrawdownIndeterminate(b.nm)));
                let Bounds::TransmissionUnresolved { t, .. } = b.bounds else {
                    panic!("not unresolved: {:?}", b.bounds);
                };
                assert!(t.hi < mix::MIN_FIT_TRANSMITTANCE);
            }
        }
        let accepted = report.clone();
        let at = p.copy_rect.unwrap();
        let actual = click(&ctx, &mut p, at)
            .into_iter()
            .find_map(|cmd| match cmd {
                OutputCommand::CopyText(t) => Some(t),
                _ => None,
            })
            .expect("actual inverse diagnostic clipboard");
        let mut rows = actual.lines().skip_while(|line| !line.starts_with("nm\t"));
        let header = rows.next().unwrap().split('\t').collect::<Vec<_>>();
        let nominal = header.iter().position(|s| *s == "strict nominal K,S or refusal").unwrap();
        let mut count = 0;
        for (i, row) in rows.enumerate() {
            let fields = row.split('\t').collect::<Vec<_>>();
            let b = &accepted.study.bands[i];
            match b.nominal {
                Ok((k, s)) => {
                    let (kk, ss) = fields[nominal].split_once(',').unwrap();
                    assert_eq!(kk.parse::<f64>().unwrap().to_bits(), k.to_bits());
                    assert_eq!(ss.parse::<f64>().unwrap().to_bits(), s.to_bits());
                }
                Err(e) => assert_eq!(fields[nominal], e.to_string()),
            }
            count += 1;
        }
        assert_eq!(count, mix::N);
        assert_eq!(p.report.as_ref(), Some(&accepted));
        eprintln!("NATIVE INVERSE OBSERVATION DIFFERENCE THRESHOLD AND EXACT CLIPBOARD EXECUTED");
    }
    #[test]
    fn actual_inverse_diagnostic_native_evaluate_copy_import_and_refusals() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut p = ConditioningPanel::default();
        for _ in 0..3 {
            frame(&ctx, &mut p, vec![]);
        }
        let r = p.evaluate_rect.unwrap();
        assert!(p.report.is_none());
        click(&ctx, &mut p, r);
        let strong = p.report.as_ref().unwrap();
        assert_eq!(ConditioningPanel::counts(&strong.study), (mix::N, 0, 0, mix::N));
        let expected = ConditioningPanel::text(strong);
        let r = p.copy_rect.unwrap();
        assert!(click(&ctx, &mut p, r).iter().any(|c| matches!(c,OutputCommand::CopyText(s) if s==&expected)));
        p.preset(0.8, 1.7, 0.37, 0.4999, 0.5001);
        assert!(p.report.is_none());
        frame(&ctx, &mut p, vec![]);
        let r = p.evaluate_rect.unwrap();
        click(&ctx, &mut p, r);
        assert_eq!(ConditioningPanel::counts(&p.report.as_ref().unwrap().study), (0, mix::N, mix::N, 0));
        let mut csv = format!("{}\n", cond::CSV_HEADER);
        for nm in mix::wavelengths() {
            csv.push_str(&format!("{nm},0,1,0.1,0.3\n"));
        }
        p.import("Local numerical table", csv.as_bytes()).unwrap();
        assert!(p.report.is_none() && !p.authored);
        frame(&ctx, &mut p, vec![]);
        let r = p.evaluate_rect.unwrap();
        click(&ctx, &mut p, r);
        assert!(p.report.is_none(), "imported thickness and resolution assumptions require explicit confirmation");
        let r = p.confirm_rect.unwrap();
        click(&ctx, &mut p, r);
        assert!(p.confirmed);
        let r = p.evaluate_rect.unwrap();
        click(&ctx, &mut p, r);
        let previous = p.report.as_ref().unwrap().clone();
        assert_eq!(previous.study.bands[0].y0, 0.1);
        assert_eq!(previous.study.bands[0].y1, 0.3);
        assert!(p.import("Bad", b"rgb,1,2,3").is_err());
        assert_eq!(p.report.as_ref(), Some(&previous));
        assert_eq!(p.imported.as_ref().unwrap().label, "Local numerical table");
    }
}
