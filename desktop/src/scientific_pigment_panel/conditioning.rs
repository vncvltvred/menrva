//! Local diagnostic only; never returns an RGB, material slot or palette.
use super::*;
use menrva_core::pigment_mixture::conditioning::{self as cond, BandStudy, Bounds, Interval, Readings, Study};

struct Imported {
    label: String,
    readings: Readings,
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
    report: Option<Study>,
    status: Option<String>,
    #[cfg(test)]
    pub(super) evaluate_rect: Option<Rect>,
    #[cfg(test)]
    pub(super) copy_rect: Option<Rect>,
    #[cfg(test)]
    confirm_rect: Option<Rect>,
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
        let readings = Readings::from_csv(bytes).map_err(|e| e.to_string())?;
        self.imported = Some(Imported { label: source_label(name), readings });
        self.authored = false;
        self.model_units = true;
        self.confirmed = false;
        self.changed();
        Ok(())
    }
    fn evaluate(&mut self) {
        self.report = None;
        let result = (|| -> Result<Study, String> {
            if self.authored {
                let input = Readings::virtual_uniform(self.k, self.s, self.d, self.g0, self.g1, self.step)
                    .map_err(|e| e.to_string())?;
                cond::analyze(&input, self.d, self.step).map_err(|e| e.to_string())
            } else {
                if !self.confirmed {
                    return Err(tr("Confirm the local drawdown assumptions first").into());
                }
                let source = self.imported.as_ref().ok_or_else(|| tr("No admitted local drawdown table").to_owned())?;
                cond::analyze(&source.readings, self.d, self.step).map_err(|e| e.to_string())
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
    fn source_label(&self) -> String {
        if self.authored {
            format!(
                "Authored virtual uniform K={:.17e} S={:.17e}; film readings rounded only for a nonzero step",
                self.k, self.s
            )
        } else {
            self.imported.as_ref().map(|s| format!("Local drawdown readings: {}", s.label)).unwrap_or_default()
        }
    }
    fn units(&self) -> &'static str {
        if self.authored || self.model_units {
            "virtual inverse length; thickness in virtual length"
        } else {
            "declared mm⁻¹; thickness in mm; not instrument verified"
        }
    }
    fn counts(report: &Study) -> (usize, usize, usize, usize) {
        (
            report.bands.iter().filter(|b| b.nominal.is_ok()).count(),
            report.bands.iter().filter(|b| b.weak_backing()).count(),
            report.bands.iter().filter(|b| b.overlap()).count(),
            report.bands.iter().filter(|b| matches!(b.bounds, Bounds::Enclosure { .. })).count(),
        )
    }
    fn range(i: Interval) -> String {
        format!("[{:.9e}, {:.9e}]", i.lo, i.hi)
    }
    fn exact_range(i: Interval) -> String {
        format!("[{:.17e}, {:.17e}]", i.lo, i.hi)
    }
    fn text(&self, report: &Study) -> String {
        let mut text = format!(
            "Two-backing inverse resolution study — model only\n{}\n{}\nCommon exact thickness assumption: {:.17e}\nAbsolute reading step: {:.17e}, independent ±half-step clipped to 0–1\nBackings held exact; componentwise enclosures are not confidence intervals, jointly attainable ranges, or certified metrology.\n",
            self.source_label(),
            self.units(),
            report.thickness,
            report.step
        );
        text.push_str("nm\tdark backing\tlight backing\tfilm/dark\tfilm/light\tdark observed interval\tlight observed interval\tstrict nominal K,S or refusal\tresolution result\tR interval\tT interval\tK interval\tS interval\n");
        for b in &report.bands {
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
        self.report.as_ref()
    }
    fn band_ui(ui: &mut Ui, b: &BandStudy) {
        ui.strong(format!("{} nm", b.nm));
        ui.label(format!("{} {:.9}  /  {:.9}  ·  Δ {:.9}", tr("Backings:"), b.g0, b.g1, b.contrast()));
        ui.label(format!("{} {:.9}  /  {:.9}  ·  Δ {:.9}", tr("Film readings:"), b.y0, b.y1, b.film_separation()));
        ui.small(format!(
            "{} {} / {}",
            tr("Admitted reading intervals:"),
            Self::range(b.observed0),
            Self::range(b.observed1)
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
                    Self::range(k),
                    Self::range(s)
                ));
                if k.hi > mix::MAX_COEFFICIENT || s.hi > mix::MAX_COEFFICIENT {
                    ui.small(tr("Enclosure extends beyond the strict fit coefficient range; it is diagnostic only."));
                }
            }
            Bounds::TransmissionUnresolved { r, t } => {
                ui.label(format!("R  {}\nT  {}", Self::range(r), Self::range(t)));
                ui.small(tr("No reliable positive lower transmission bound at the strict inverse threshold (0.000001). Separate finite K and S ranges are not reported."));
            }
            _ => {}
        }
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        #[cfg(test)]
        {
            self.evaluate_rect = None;
            self.copy_rect = None;
            self.confirm_rect = None;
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
            }
            let before = self.model_units;
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.model_units, true, tr("Model / virtual length"));
                ui.selectable_value(&mut self.model_units, false, tr("Declared measurements / mm"));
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
        let (fit, weak, overlap, bounds) = Self::counts(report);
        ui.label(format!(
            "{} {fit}/{} · {} {weak} · {} {overlap} · {} {bounds}",
            tr("Strict point-fit bands"),
            mix::N,
            tr("weak backing"),
            tr("overlapping readings"),
            tr("conditional finite enclosures")
        ));
        ui.add(egui::Slider::new(&mut self.band, 0..=mix::N - 1).text(tr("5 nm band index (0 = 380 nm)")));
        if let Some(b) = report.bands.get(self.band) {
            Self::band_ui(ui, b);
        }
        ui.small(tr("Ranges are componentwise, not necessarily jointly attainable or tight. Floating-point model arithmetic is not certified interval metrology. No correction for surface reflection, nonuniform thickness, covariance or model discrepancy."));
        let copy = ui.button(tr("Copy full inverse diagnostic"));
        #[cfg(test)]
        {
            self.copy_rect = Some(copy.rect);
        }
        if copy.clicked() {
            ui.ctx().copy_text(self.text(report));
        }
        ui.small(tr("Study only. This cannot replace a pigment slot, create a palette, infer paint from RGB, or change the canvas."));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, OutputCommand, PointerButton, Pos2, RawInput};
    fn frame(ctx: &Context, p: &mut ConditioningPanel, events: Vec<Event>) -> Vec<OutputCommand> {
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
        output.platform_output.commands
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
        assert_eq!(ConditioningPanel::counts(strong), (mix::N, 0, 0, mix::N));
        let expected = p.text(strong);
        let r = p.copy_rect.unwrap();
        assert!(click(&ctx, &mut p, r).iter().any(|c| matches!(c,OutputCommand::CopyText(s) if s==&expected)));
        p.preset(0.8, 1.7, 0.37, 0.4999, 0.5001);
        assert!(p.report.is_none());
        frame(&ctx, &mut p, vec![]);
        let r = p.evaluate_rect.unwrap();
        click(&ctx, &mut p, r);
        assert_eq!(ConditioningPanel::counts(p.report.as_ref().unwrap()), (0, mix::N, mix::N, 0));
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
        assert_eq!(previous.bands[0].y0, 0.1);
        assert_eq!(previous.bands[0].y1, 0.3);
        assert!(p.import("Bad", b"rgb,1,2,3").is_err());
        assert_eq!(p.report.as_ref(), Some(&previous));
        assert_eq!(p.imported.as_ref().unwrap().label, "Local numerical table");
    }
}
