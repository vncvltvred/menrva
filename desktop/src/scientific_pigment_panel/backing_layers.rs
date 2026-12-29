//! Detached explicit two-layer optical comparison in Spectral Pigment Lab.
//! Exact sources and backing identity frozen in local report; never an
//! artwork layer, material palette, brush color, or ordinary mix operation.
use super::*;
use menrva_core::pigment_mixture::backing_layers::{self as layers, BandStudy, Shares, Study};
use std::fmt::Write as _;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Ground {
    Ideal(f64),
    Imported(Box<Reflectance>),
}
impl Ground {
    fn borrowed(&self) -> GroundRef<'_> {
        match self {
            Self::Ideal(v) => GroundRef::Ideal(*v),
            Self::Imported(r) => GroundRef::Imported(r.as_ref()),
        }
    }
    fn label(&self) -> String {
        self.borrowed().label()
    }
}

/// Frame-local view of the actual admitted support. The frozen report
/// still owns the full original receipt and all values independently.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum GroundRef<'a> {
    Ideal(f64),
    Imported(&'a Reflectance),
}

#[cfg(test)]
thread_local! {
    static FROZEN_IMPORTED_SUPPORTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // Report summary captures, logical bands visited by the three core reductions.
    static FROZEN_SUMMARY_WORK: std::cell::Cell<[usize; 2]> = const { std::cell::Cell::new([0; 2]) };
}

impl<'a> GroundRef<'a> {
    pub(super) fn current(mode: GroundMode, ideal: f64, imported: Option<&'a Reflectance>) -> Option<Self> {
        match mode {
            GroundMode::Ideal => Some(Self::Ideal(ideal)),
            GroundMode::Imported => imported.map(Self::Imported),
        }
    }
    fn values(self) -> Spectrum {
        match self {
            Self::Ideal(v) => [v; mix::N],
            Self::Imported(r) => *r.values(),
        }
    }
    fn label(self) -> String {
        match self {
            Self::Ideal(v) => format!("Ideal uniform opaque support fraction {v:.17e}"),
            Self::Imported(r) => r.description(),
        }
    }
    fn freeze(self) -> Ground {
        match self {
            Self::Ideal(v) => Ground::Ideal(v),
            Self::Imported(r) => {
                #[cfg(test)]
                FROZEN_IMPORTED_SUPPORTS.with(|n| n.set(n.get() + 1));
                Ground::Imported(Box::new(r.clone()))
            }
        }
    }
}

/// These are numeric properties of one complete frozen Study, not the
/// current draft or selected display band. Use the existing exact core
/// reductions once at successful report admission.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ReportSummary {
    max_support: f64,
    max_limit: Option<f64>,
    missing_limits: usize,
}
impl ReportSummary {
    fn capture(study: &Study) -> Self {
        // Same three independent reductions, including None for no
        // defined infinite-limit bands; never substitute zero.
        let max_limit = study.max_limit_difference();
        let max_support = study.max_support_difference();
        let missing_limits = study.missing_limit_bands();
        #[cfg(test)]
        FROZEN_SUMMARY_WORK.with(|work| {
            let [captures, bands] = work.get();
            work.set([captures + 1, bands + 3 * study.bands.len()]);
        });
        Self { max_support, max_limit, missing_limits }
    }
}

struct Report {
    top_index: usize,
    lower_index: usize,
    top: Slot,
    lower: Slot,
    ground: Ground,
    result: Study,
    summary: ReportSummary,
    // Exact receipt excerpts cached once from the evaluated source
    // snapshots. Rendering a frozen report never hashes CSVs each frame
    // or takes the visible support/condition from the current draft.
    evaluated_sources: [String; 2],
    evaluated_support: String,
}
impl Report {
    fn current(&self, admitted: bool, slots: &[Option<Slot>; SLOTS], ground: Option<GroundRef<'_>>) -> bool {
        admitted
            && slots.get(self.top_index).and_then(Option::as_ref) == Some(&self.top)
            && slots.get(self.lower_index).and_then(Option::as_ref) == Some(&self.lower)
            && ground == Some(self.ground.borrowed())
    }
    fn source(s: &Slot) -> String {
        let p = s.protocol();
        let route = match s.source() {
            palette::SlotSource::Csv(bytes) => format!(
                "Exact admitted coefficient CSV ({} bytes retained, SHA-256 {})",
                bytes.len(),
                layers::csv_source_sha256(s).unwrap_or_else(|| "unavailable".into())
            ),
            palette::SlotSource::VirtualSnapshotV1 { profile } => {
                format!("Original virtual snapshot V1, profile {profile}")
            }
        };
        format!(
            "{} · {} · {}\n{} · {}\n{}",
            s.name(),
            p.origin().label(),
            p.units().label(),
            p.medium_state(),
            p.method_id(),
            route
        )
    }
    fn show_evaluated_sources(&self, ui: &mut Ui) {
        ui.strong(tr("Evaluated inputs (frozen)"));
        for (title, index, depth, source) in [
            (tr("Evaluated upper slot"), self.top_index, self.result.upper_thickness, &self.evaluated_sources[0]),
            (tr("Evaluated lower slot"), self.lower_index, self.result.lower_thickness, &self.evaluated_sources[1]),
        ] {
            ui.small(format!("{} {} · {} {}", title, index + 1, tr("Thickness"), receipt_number(depth)));
            // These are verbatim scientific source-receipt data, including
            // the admitted user declarations, not regenerated UI defaults.
            ui.small(source.as_str());
        }
        ui.small(tr("Evaluated opaque support"));
        ui.small(self.evaluated_support.as_str());
    }
    fn numbers(f: Shares) -> String {
        format!("{:.17e}\t{:.17e}\t{:.17e}\t{:.17e}", f.reflected, f.upper_loss, f.lower_loss, f.support_loss)
    }
    fn text(&self) -> String {
        let mut text = format!(
            "Finite spectral backing comparison — detached diffuse model\nUpper slot {}: {}\nUpper thickness {:.17e}\nLower slot {}: {}\nLower thickness {:.17e}\nSelected opaque support: {}\nAll shares are per-band unit incident energy; not a colorimetric result. No pigment inference or artwork action.\nMaximum balance residual {:.17e}\n",
            self.top_index + 1,
            Self::source(&self.top),
            self.result.upper_thickness,
            self.lower_index + 1,
            Self::source(&self.lower),
            self.result.lower_thickness,
            self.ground.label(),
            self.result.max_balance_error
        );
        text.push_str("nm\tupper K\tupper S\tlower K\tlower S\tsupport rho\tupper R\tupper T\tlower R\tlower T\tlower on support\tlower on white\tlower R infinity\tfinite returned\tfinite upper loss\tfinite lower loss\tfinite support loss\twhite returned\twhite upper loss\twhite lower loss\twhite support loss\tupper-alone returned\tupper-alone upper loss\tupper-alone lower loss\tupper-alone support loss\tlimit returned\tlimit upper loss\tlimit lower loss\tlimit support loss\n");
        let upper = self.top.coefficients();
        let lower = self.lower.coefficients();
        for ((((b, ku), su), kl), sl) in self
            .result
            .bands
            .iter()
            .zip(upper.absorption())
            .zip(upper.scattering())
            .zip(lower.absorption())
            .zip(lower.scattering())
        {
            let limit = b.lower_infinite.map(|x| format!("{x:.17e}")).unwrap_or_else(|| "undefined: K=S=0".into());
            let inf =
                b.infinite.map(Self::numbers).unwrap_or_else(|| "undefined\tundefined\tundefined\tundefined".into());
            let _ = writeln!(
                text,
                "{}\t{ku:.17e}\t{su:.17e}\t{kl:.17e}\t{sl:.17e}\t{:.17e}\t{:.17e}\t{:.17e}\t{:.17e}\t{:.17e}\t{:.17e}\t{:.17e}\t{limit}\t{}\t{}\t{}\t{inf}",
                b.nm,
                b.support,
                b.upper.reflectance,
                b.upper.transmittance,
                b.lower.reflectance,
                b.lower.transmittance,
                b.lower_return,
                b.lower_on_white,
                Self::numbers(b.finite),
                Self::numbers(b.white),
                Self::numbers(b.upper_only)
            );
        }
        text
    }
}

pub(super) struct LayerPanel {
    top: usize,
    lower: usize,
    top_d: f64,
    lower_d: f64,
    band: usize,
    report: Option<Report>,
    status: Option<String>,
    #[cfg(test)]
    pub(super) evaluate_rect: Option<Rect>,
    #[cfg(test)]
    swap_rect: Option<Rect>,
    #[cfg(test)]
    copy_rect: Option<Rect>,
}
impl Default for LayerPanel {
    fn default() -> Self {
        Self {
            top: 0,
            lower: 1,
            top_d: 0.25,
            lower_d: 0.6,
            band: 0,
            report: None,
            status: None,
            #[cfg(test)]
            evaluate_rect: None,
            #[cfg(test)]
            swap_rect: None,
            #[cfg(test)]
            copy_rect: None,
        }
    }
}
impl LayerPanel {
    fn changed(&mut self) {
        self.report = None;
        self.status = None;
    }
    fn select(ui: &mut Ui, which: &str, slots: &[Option<Slot>; SLOTS], index: &mut usize) -> bool {
        let before = *index;
        let label = |i: usize| {
            format!(
                "{} · {}",
                i + 1,
                slots.get(i).and_then(Option::as_ref).map(Slot::name).unwrap_or(tr("No admitted source"))
            )
        };
        ui.label(which);
        ComboBox::from_id_salt(which).selected_text(label(*index)).show_ui(ui, |ui| {
            for (i, slot) in slots.iter().enumerate() {
                ui.add_enabled_ui(slot.is_some(), |ui| {
                    ui.selectable_value(index, i, label(i));
                });
            }
        });
        before != *index
    }
    fn admitted<'a>(&self, current: bool, slots: &'a [Option<Slot>; SLOTS]) -> Option<(&'a Slot, &'a Slot)> {
        if !current {
            return None;
        }
        Some((slots.get(self.top)?.as_ref()?, slots.get(self.lower)?.as_ref()?))
    }
    fn evaluate(&mut self, current: bool, slots: &[Option<Slot>; SLOTS], ground: Option<GroundRef<'_>>) {
        self.report = None;
        let outcome = (|| -> Result<Report, String> {
            let (top, lower) = self
                .admitted(current, slots)
                .ok_or_else(|| tr("Choose two admitted source slots under the applied protocol").to_owned())?;
            let ground = ground.ok_or_else(|| tr("No admitted opaque support").to_owned())?;
            let result = layers::compare(top.pigment(), self.top_d, lower.pigment(), self.lower_d, &ground.values())
                .map_err(|e| e.to_string())?;
            let summary = ReportSummary::capture(&result);
            let top_source = Report::source(top);
            let lower_source = if self.top == self.lower { top_source.clone() } else { Report::source(lower) };
            Ok(Report {
                top_index: self.top,
                lower_index: self.lower,
                top: top.clone(),
                lower: lower.clone(),
                ground: ground.freeze(),
                result,
                summary,
                evaluated_sources: [top_source, lower_source],
                evaluated_support: ground.label(),
            })
        })();
        match outcome {
            Ok(r) => {
                self.report = Some(r);
                self.status = None;
            }
            Err(e) => self.status = Some(e),
        }
    }
    #[cfg(test)]
    pub(super) fn fixture_study(&self) -> Option<&Study> {
        self.report.as_ref().map(|r| &r.result)
    }
    #[cfg(test)]
    pub(super) fn fixture_current(
        &self,
        current: bool,
        slots: &[Option<Slot>; SLOTS],
        ground: Option<GroundRef<'_>>,
    ) -> bool {
        self.report.as_ref().is_some_and(|r| r.current(current, slots, ground))
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        current: bool,
        slots: &[Option<Slot>; SLOTS],
        ground: Option<GroundRef<'_>>,
    ) {
        self.show_with_summary(ui, current, slots, ground, |report| report.summary);
    }

    fn show_with_summary(
        &mut self,
        ui: &mut Ui,
        current: bool,
        slots: &[Option<Slot>; SLOTS],
        ground: Option<GroundRef<'_>>,
        summary: impl FnOnce(&Report) -> ReportSummary,
    ) {
        #[cfg(test)]
        {
            self.evaluate_rect = None;
            self.swap_rect = None;
            self.copy_rect = None;
        }
        ui.label(tr("Glaze or upper coat over a separate finite lower film and an opaque support. Compare to the upper coat on support alone, the same two films on ideal white, and the analytical infinitely thick lower film. Separate source spectra; never volume-mixed."));
        ui.small(tr("Select two independently admitted K/S slots above (the same slot is also valid for a split-layer comparison). Both are homogeneous passive diffuse films under common length units and declared origin. Select or import the opaque support in the backing controls above."));
        ui.strong(tr("Current inputs for the next comparison"));
        let mut dirty = false;
        ui.horizontal_wrapped(|ui| {
            dirty |= Self::select(ui, tr("Upper source"), slots, &mut self.top);
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut self.top_d)
                        .range(0.0..=mix::MAX_THICKNESS)
                        .speed(0.001)
                        .prefix(tr("Upper thickness ")),
                )
                .changed();
        });
        ui.horizontal_wrapped(|ui| {
            dirty |= Self::select(ui, tr("Lower source"), slots, &mut self.lower);
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut self.lower_d)
                        .range(0.0..=mix::MAX_THICKNESS)
                        .speed(0.001)
                        .prefix(tr("Lower thickness ")),
                )
                .changed();
        });
        let swap = ui.button(tr("Reverse layer order (including thicknesses)"));
        #[cfg(test)]
        {
            self.swap_rect = Some(swap.rect);
        }
        if swap.clicked() {
            std::mem::swap(&mut self.top, &mut self.lower);
            std::mem::swap(&mut self.top_d, &mut self.lower_d);
            dirty = true;
        }
        if dirty {
            self.changed();
        }
        if let Some((top, lower)) = self.admitted(current, slots) {
            ui.small(format!(
                "{} {} / {}",
                tr("Thickness units:"),
                top.protocol().units().label(),
                lower.protocol().units().label()
            ));
        }
        ui.small(tr("Current opaque support for the next comparison"));
        if let Some(g) = ground {
            ui.small(g.label());
        } else {
            ui.small(tr("No admitted opaque support."));
        }
        let evaluate = ui.add_enabled(
            self.admitted(current, slots).is_some() && ground.is_some(),
            egui::Button::new(tr("Compare finite backing layers")),
        );
        #[cfg(test)]
        {
            self.evaluate_rect = Some(evaluate.rect);
        }
        if evaluate.clicked() {
            self.evaluate(current, slots, ground);
        }
        if let Some(error) = &self.status {
            ui.label(error);
        }
        let Some(r) = self.report.as_ref() else {
            return;
        };
        if !r.current(current, slots, ground) {
            ui.colored_label(ui.visuals().warn_fg_color,tr("Frozen prior result: current selected sources, applied protocol or support changed. Recalculate explicitly for the new inputs."));
        } else {
            ui.small(tr("Result matches current admitted source/support identities; still a detached study."));
        }
        r.show_evaluated_sources(ui);
        let summary = summary(r);
        let limit_difference =
            summary.max_limit.map(|x| format!("{x:.6e}")).unwrap_or_else(|| tr("Undefined").to_owned());
        ui.small(format!(
            "{} {:.6e}; {} {}; {} {}/{}",
            tr("Max |white − selected support|"),
            summary.max_support,
            tr("Max |finite − infinite lower| on defined bands"),
            limit_difference,
            tr("Undefined infinite bands"),
            summary.missing_limits,
            mix::N
        ));
        self::plot(ui, &r.result);
        ui.add(egui::Slider::new(&mut self.band, 0..=mix::N - 1).text(tr("5 nm band index (0 = 380 nm)")));
        if let Some(b) = r.result.bands.get(self.band) {
            band_ui(ui, b);
        }
        ui.small(format!(
            "{} {:.3e}",
            tr("Maximum unit incident energy closure residual:"),
            r.result.max_balance_error
        ));
        let copy = ui.button(tr("Copy exact finite-backing report"));
        #[cfg(test)]
        {
            self.copy_rect = Some(copy.rect);
        }
        if copy.clicked() {
            ui.ctx().copy_text(r.text());
        }
        ui.small(tr("Analytical infinite lower reflectance is undefined for K=S=0; zero thickness, actual finite thickness and infinite optical thickness are separate concepts. No spectral inference from RGB, interface Fresnel/gloss, wet/dry conversion, calibration, CIE swatch or painting action."));
        ui.small(tr("Analytical lower loss is evaluated directly. Rounded returned fraction can be one while the independently represented loss is positive; this is not measurement precision."));
    }
}

fn share_number(value: f64) -> String {
    let normal = format!("{value:.7}");
    // Keep distinct represented zero and unit return boundaries.
    // Ordinary values retain the seven-place readout.
    if value > 0. && normal == "0.0000000" {
        format!("{value:.6e}")
    } else if value < 1. && normal == "1.0000000" {
        value.to_string()
    } else {
        normal
    }
}
fn shares_ui(ui: &mut Ui, label: &str, v: Shares) {
    ui.label(label);
    ui.monospace(share_number(v.reflected));
    ui.monospace(share_number(v.upper_loss));
    ui.monospace(share_number(v.lower_loss));
    ui.monospace(share_number(v.support_loss));
    ui.end_row();
}
fn band_ui(ui: &mut Ui, b: &BandStudy) {
    ui.strong(format!("{} nm", b.nm));
    ui.small(format!(
        "{} {:.7} / {:.7}    {} {:.7} / {:.7}",
        tr("Upper R/T"),
        b.upper.reflectance,
        b.upper.transmittance,
        tr("Lower R/T"),
        b.lower.reflectance,
        b.lower.transmittance
    ));
    let inf = b.lower_infinite.map(|x| format!("{x:.7}")).unwrap_or_else(|| tr("Undefined (K=S=0)").to_owned());
    ui.small(format!(
        "{} {:.7}    {} {:.7}    {} {}",
        tr("Lower-layer return on selected support"),
        b.lower_return,
        tr("on ideal white"),
        b.lower_on_white,
        tr("infinite"),
        inf
    ));
    egui::Grid::new("finite backing band shares").striped(true).show(ui, |ui| {
        for heading in [tr("Comparison"), tr("Returned"), tr("Upper loss"), tr("Lower loss"), tr("Support loss")] {
            ui.strong(heading);
        }
        ui.end_row();
        shares_ui(ui, tr("Finite pair · support"), b.finite);
        shares_ui(ui, tr("Finite pair · white"), b.white);
        shares_ui(ui, tr("Upper alone · support"), b.upper_only);
        if let Some(inf) = b.infinite {
            shares_ui(ui, tr("Infinite lower"), inf);
        } else {
            ui.label(tr("Infinite lower: undefined"));
            ui.end_row();
        }
    });
}
fn plot(ui: &mut Ui, study: &Study) {
    let (frame, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(40., 780.), 156.), Sense::hover());
    let r = Rect::from_min_max(frame.min + vec2(24., 10.), frame.max - vec2(8., 24.));
    let painter = ui.painter().with_clip_rect(frame.intersect(ui.clip_rect()));
    let ink = ui.visuals().text_color();
    for v in [0., 0.5, 1.] {
        let y = r.bottom() - v * r.height();
        painter.line_segment([pos2(r.left(), y), pos2(r.right(), y)], Stroke::new(0.8, ink.gamma_multiply(0.3)));
        painter.text(
            pos2(r.left() - 3., y),
            egui::Align2::RIGHT_CENTER,
            format!("{v:.1}"),
            egui::FontId::proportional(9.),
            ink,
        );
    }
    let x = |i: usize| r.left() + r.width() * i as f32 / (mix::N - 1) as f32;
    for (i, label) in [(0, "380"), (40, "580"), (80, "780 nm")] {
        painter.text(
            pos2(x(i), r.bottom() + 4.),
            egui::Align2::CENTER_TOP,
            label,
            egui::FontId::proportional(10.),
            ink,
        );
    }
    let finite = Color32::from_rgb(76, 159, 224);
    let white = ink.gamma_multiply(0.65);
    let alone = Color32::from_rgb(201, 142, 73);
    let limit = Color32::from_rgb(164, 120, 213);
    let draw = |get: fn(&BandStudy) -> Option<f64>, colour: Color32, kind: u8| {
        for (i, (a, b)) in study.bands.iter().zip(study.bands.iter().skip(1)).enumerate() {
            if kind == 1 && i % 2 == 1 || kind == 2 && i % 3 == 2 {
                continue;
            }
            if let (Some(a), Some(b)) = (get(a), get(b)) {
                let a = pos2(x(i), r.bottom() - r.height() * a as f32);
                let b = pos2(x(i + 1), r.bottom() - r.height() * b as f32);
                painter.line_segment([a, b], Stroke::new(if kind == 0 { 2. } else { 1.5 }, colour));
            }
        }
    };
    draw(|b| Some(b.white.reflected), white, 1);
    draw(|b| Some(b.upper_only.reflected), alone, 2);
    draw(|b| b.infinite.map(|f| f.reflected), limit, 1);
    draw(|b| Some(b.finite.reflected), finite, 0);
    ui.horizontal_wrapped(|ui| {
        for (colour, label) in [
            (finite, tr("Solid · finite pair")),
            (white, tr("Dashed · ideal white")),
            (alone, tr("Dashed · upper alone")),
            (limit, tr("Dashed · infinite lower")),
        ] {
            ui.colored_label(colour, label);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, OutputCommand, PointerButton, Pos2, RawInput};
    use std::fmt::Write as _;
    fn frame(
        ctx: &Context,
        p: &mut LayerPanel,
        slots: &[Option<Slot>; SLOTS],
        g: Ground,
        events: Vec<Event>,
    ) -> Vec<OutputCommand> {
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 1600.))),
                events,
                ..Default::default()
            },
            |ui| p.show(ui, true, slots, Some(g.borrowed())),
        );
        let drew = !out.shapes.is_empty();
        out.textures_delta.clear();
        assert!(drew);
        out.platform_output.commands
    }
    fn click(
        ctx: &Context,
        p: &mut LayerPanel,
        slots: &[Option<Slot>; SLOTS],
        g: Ground,
        r: Rect,
    ) -> Vec<OutputCommand> {
        let at = r.center();
        let events = |pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        frame(ctx, p, slots, g.clone(), events(true));
        let out = frame(ctx, p, slots, g.clone(), events(false));
        frame(ctx, p, slots, g, vec![]);
        out
    }
    #[test]
    fn native_finite_backing_frozen_summary_is_computed_once_and_matches_former_visible_reductions() {
        // Literal former per-visible-report reductions, on actual
        // independently admitted coefficient CSVs (synthetic fixtures).
        let protocol =
            Protocol::new(Units::VirtualInverseLength, Origin::Model, "Fixture virtual medium", "Fixture model")
                .unwrap();
        let slot = |name: &str, only: Option<usize>, empty: bool| {
            let mut csv = format!("{}\n", Units::VirtualInverseLength.csv_header());
            for (i, nm) in mix::wavelengths().into_iter().enumerate() {
                let values = if empty || only.is_some_and(|only| i != only) { "0,0" } else { "0.2,0.9" };
                let _ = writeln!(csv, "{nm},{values}");
            }
            Slot::csv(name, protocol.clone(), csv.as_bytes()).unwrap()
        };
        let top = slot("Original upper", None, false);
        let full = slot("All bands defined", None, false);
        let mixed = slot("One band defined", Some(2), false);
        let empty = slot("No bands defined", None, true);
        let prepare = |lower: &Slot| [Some(top.clone()), Some(lower.clone()), None, None];
        let full_slots = prepare(&full);
        let mixed_slots = prepare(&mixed);
        let empty_slots = prepare(&empty);
        let g = Ground::Ideal(0.22);
        let different = Ground::Ideal(0.79);
        let (former_ctx, current_ctx) = (Context::default(), Context::default());
        crate::look::install_fonts_now(&former_ctx);
        crate::look::install_fonts_now(&current_ctx);
        let (mut former, mut current) = (LayerPanel::default(), LayerPanel::default());

        let literal = |study: &Study| ReportSummary {
            max_limit: study.max_limit_difference(),
            max_support: study.max_support_difference(),
            missing_limits: study.missing_limit_bands(),
        };
        let assert_exact = |report: &Report| {
            let old = literal(&report.result);
            assert_eq!(report.summary.max_limit.map(f64::to_bits), old.max_limit.map(f64::to_bits));
            assert_eq!(report.summary.max_support.to_bits(), old.max_support.to_bits());
            assert_eq!(report.summary.missing_limits, old.missing_limits);
        };
        let former_work = std::cell::Cell::new([0, 0]);
        let draw = |ctx: &Context,
                    panel: &mut LayerPanel,
                    slots: &[Option<Slot>; SLOTS],
                    ground: Option<GroundRef<'_>>,
                    old: bool,
                    time,
                    events| {
            ctx.clone().run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1250.5, 2100.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    if old {
                        panel.show_with_summary(ui, true, slots, ground, |report| {
                            let [calls, visits] = former_work.get();
                            former_work.set([calls + 1, visits + 3 * report.result.bands.len()]);
                            literal(&report.result)
                        });
                    } else {
                        panel.show(ui, true, slots, ground);
                    }
                },
            )
        };
        let mut time = 0.;
        let mut pair = |former: &mut LayerPanel,
                        current: &mut LayerPanel,
                        slots: &[Option<Slot>; SLOTS],
                        ground: Option<GroundRef<'_>>,
                        events: Vec<Event>| {
            time += 1. / 60.;
            former_work.set([0, 0]);
            FROZEN_SUMMARY_WORK.with(|work| work.set([0, 0]));
            let a = draw(&former_ctx, former, slots, ground, true, time, events.clone());
            let b = draw(&current_ctx, current, slots, ground, false, time, events);
            assert_eq!(a.shapes, b.shapes, "exact real native controls, summary text, chart, stale notices");
            assert_eq!(former.evaluate_rect, current.evaluate_rect);
            assert_eq!(former.copy_rect, current.copy_rect);
            assert_eq!(former.swap_rect, current.swap_rect);
            let old = former_work.get();
            let cached = FROZEN_SUMMARY_WORK.with(std::cell::Cell::get);
            if let Some(report) = &current.report {
                assert_exact(report);
                assert_eq!(former.report.as_ref().unwrap().result, report.result);
                assert_eq!(former.report.as_ref().unwrap().summary, report.summary);
                assert!(old[0] > 0);
                assert_eq!(old[1], old[0] * 3 * mix::N);
            } else {
                assert_eq!(old, [0, 0]);
                assert!(former.report.is_none());
            }
            (a, b, cached)
        };
        let pointer = |at: Pos2, pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        for _ in 0..3 {
            let (_, _, work) = pair(&mut former, &mut current, &full_slots, Some(g.borrowed()), vec![]);
            assert_eq!(work, [0, 0]);
        }
        let evaluate = current.evaluate_rect.unwrap().center();
        let (_, _, work) = pair(&mut former, &mut current, &full_slots, Some(g.borrowed()), pointer(evaluate, true));
        assert_eq!(work, [0, 0]);
        let (_, _, work) = pair(&mut former, &mut current, &full_slots, Some(g.borrowed()), pointer(evaluate, false));
        assert_eq!(work, [2, 6 * mix::N], "one cached summary for each actual successful comparison");
        let original = current.report.as_ref().unwrap().summary;
        assert_eq!(original.missing_limits, 0);
        assert!(original.max_limit.is_some());
        let original_text = current.report.as_ref().unwrap().text();
        for _ in 0..4 {
            let (a, b, work) = pair(&mut former, &mut current, &full_slots, Some(g.borrowed()), vec![]);
            assert_eq!(work, [0, 0], "unchanged report performs no summary reductions");
            let a_jobs = former_ctx.tessellate(a.shapes, a.pixels_per_point);
            let b_jobs = current_ctx.tessellate(b.shapes, b.pixels_per_point);
            assert!(!a_jobs.is_empty());
            assert_eq!(a_jobs.len(), b_jobs.len());
            for (a, b) in a_jobs.iter().zip(&b_jobs) {
                assert_eq!(a.clip_rect, b.clip_rect);
                let (egui::epaint::Primitive::Mesh(a), egui::epaint::Primitive::Mesh(b)) = (&a.primitive, &b.primitive)
                else {
                    panic!("finite backing chart and text meshes");
                };
                assert_eq!(a.texture_id, b.texture_id);
                assert_eq!(a.indices, b.indices);
                assert_eq!(a.vertices, b.vertices);
            }
        }
        // New draft source/support must NOT replace the cached summary of
        // the actual frozen prior report. A visible disabled evaluate cannot
        // replace it; exact native Copy remains the original receipt.
        let (_, _, work) = pair(&mut former, &mut current, &mixed_slots, Some(different.borrowed()), vec![]);
        assert_eq!(work, [0, 0]);
        assert_eq!(current.report.as_ref().unwrap().summary, original);
        assert!(!current.report.as_ref().unwrap().current(true, &mixed_slots, Some(different.borrowed())));
        let copy = current.copy_rect.unwrap().center();
        pair(&mut former, &mut current, &mixed_slots, Some(different.borrowed()), pointer(copy, true));
        let (a, b, work) =
            pair(&mut former, &mut current, &mixed_slots, Some(different.borrowed()), pointer(copy, false));
        assert_eq!(work, [0, 0]);
        for output in [a, b] {
            assert!(
                output
                    .platform_output
                    .commands
                    .iter()
                    .any(|cmd| matches!(cmd, OutputCommand::CopyText(s) if s==&original_text))
            );
        }
        pair(&mut former, &mut current, &mixed_slots, None, vec![]);
        let disabled = current.evaluate_rect.unwrap().center();
        pair(&mut former, &mut current, &mixed_slots, None, pointer(disabled, true));
        let (_, _, work) = pair(&mut former, &mut current, &mixed_slots, None, pointer(disabled, false));
        assert_eq!(work, [0, 0]);
        assert_eq!(current.report.as_ref().unwrap().summary, original);

        // Successful re-evaluation captures real mixed and all-undefined
        // infinite-band reports. A defined zero and an absent limit never
        // substitute for one another in the cached summary.
        for (slots, missing) in [(&mixed_slots, mix::N - 1), (&empty_slots, mix::N)] {
            pair(&mut former, &mut current, slots, Some(different.borrowed()), vec![]);
            let at = current.evaluate_rect.unwrap().center();
            pair(&mut former, &mut current, slots, Some(different.borrowed()), pointer(at, true));
            let (_, _, work) = pair(&mut former, &mut current, slots, Some(different.borrowed()), pointer(at, false));
            assert_eq!(work, [2, 6 * mix::N]);
            let report = current.report.as_ref().unwrap();
            assert_eq!(report.summary.missing_limits, missing);
            assert_eq!(report.summary.max_limit.is_none(), missing == mix::N);
            assert_exact(report);
            assert!(report.current(true, slots, Some(different.borrowed())));
            let (_, _, work) = pair(&mut former, &mut current, slots, Some(different.borrowed()), vec![]);
            assert_eq!(work, [0, 0]);
        }
        let swap = current.swap_rect.unwrap().center();
        pair(&mut former, &mut current, &empty_slots, Some(different.borrowed()), pointer(swap, true));
        let (_, _, work) =
            pair(&mut former, &mut current, &empty_slots, Some(different.borrowed()), pointer(swap, false));
        assert_eq!(work, [0, 0]);
        assert!(current.report.is_none() && former.report.is_none());

        // Genuine defined zero: two zero-thickness films, on support
        // exactly equal to the uniform lower's analytical infinite return.
        // Both transparent traces return that same value, not None.
        let rho = full.coefficients().infinite_reflectance()[0].unwrap();
        let exact_ground = Ground::Ideal(rho);
        for panel in [&mut former, &mut current] {
            panel.top = 0;
            panel.lower = 1;
            panel.top_d = 0.;
            panel.lower_d = 0.;
        }
        pair(&mut former, &mut current, &full_slots, Some(exact_ground.borrowed()), vec![]);
        let at = current.evaluate_rect.unwrap().center();
        pair(&mut former, &mut current, &full_slots, Some(exact_ground.borrowed()), pointer(at, true));
        let (_, _, work) =
            pair(&mut former, &mut current, &full_slots, Some(exact_ground.borrowed()), pointer(at, false));
        assert_eq!(work, [2, 6 * mix::N]);
        let report = current.report.as_ref().unwrap();
        assert_eq!(report.summary.max_limit.map(f64::to_bits), Some(0_f64.to_bits()));
        assert_eq!(report.summary.missing_limits, 0);
        assert_exact(report);
    }

    #[test]
    fn native_finite_backing_equal_ratio_subnormal_sources_preserve_opaque_limit_only() {
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let protocol =
            Protocol::new(Units::VirtualInverseLength, Origin::Model, "Original synthetic medium", "Equal ratio study")
                .unwrap();
        let make = |name: &str, clear: bool| {
            let mut csv = format!("{}\n", Units::VirtualInverseLength.csv_header());
            for (i, nm) in mix::wavelengths().into_iter().enumerate() {
                let values = if clear {
                    "0,0"
                } else {
                    match i % 4 {
                        0 => "5e-324,5e-324",
                        1 => "1,1",
                        2 => "5e-324,1e-323",
                        _ => "1,2",
                    }
                };
                let _ = writeln!(csv, "{nm},{values}");
            }
            Slot::csv(name, protocol.clone(), csv.as_bytes()).unwrap()
        };
        let slots = [
            Some(make("Transparent upper", true)),
            Some(make("Equal ratio, very different depth scales", false)),
            None,
            None,
        ];
        let original = slots.clone();
        let lower = slots[1].as_ref().unwrap().coefficients();
        assert_eq!(lower.absorption()[0].to_bits(), 1);
        assert_eq!(lower.scattering()[2].to_bits(), 2);
        let g = Ground::Ideal(0.37);
        let mut p = LayerPanel::default();
        for _ in 0..3 {
            frame(&ctx, &mut p, &slots, g.clone(), vec![]);
        }
        let at = p.evaluate_rect.unwrap();
        click(&ctx, &mut p, &slots, g.clone(), at);
        let report = p.report.as_ref().unwrap();
        for chunk in report.result.bands.chunks_exact(4) {
            for (a, b) in [(&chunk[0], &chunk[1]), (&chunk[2], &chunk[3])] {
                assert_eq!(a.lower_infinite, b.lower_infinite);
                assert_eq!(a.infinite, b.infinite);
                assert!((a.finite.reflected - b.finite.reflected).abs() > 1e-3);
            }
        }
        let first = report.result.bands[0].infinite.unwrap();
        let second = report.result.bands[2].infinite.unwrap();
        assert_eq!(report.result.bands[80].infinite, Some(first));
        assert!((first.reflected - 0.2679491924311227).abs() <= f64::EPSILON);
        assert!((first.lower_loss - 0.7320508075688773).abs() <= f64::EPSILON);
        assert!((second.reflected - 0.38196601125010515).abs() <= f64::EPSILON);
        assert!((second.lower_loss - 0.6180339887498949).abs() <= f64::EPSILON);
        let at = p.copy_rect.unwrap();
        let receipt = click(&ctx, &mut p, &slots, g.clone(), at)
            .into_iter()
            .find_map(|cmd| match cmd {
                OutputCommand::CopyText(text) => Some(text),
                _ => None,
            })
            .expect("actual ratio study clipboard");
        let mut rows = receipt.lines().skip_while(|line| !line.starts_with("nm\t"));
        let header = rows.next().unwrap().split('\t').collect::<Vec<_>>();
        let rr = header.iter().position(|c| *c == "lower R infinity").unwrap();
        let ll = header.iter().position(|c| *c == "limit lower loss").unwrap();
        let values = rows
            .take(4)
            .map(|line| {
                let f = line.split('\t').collect::<Vec<_>>();
                (f[rr].parse::<f64>().unwrap(), f[ll].parse::<f64>().unwrap())
            })
            .collect::<Vec<_>>();
        assert_eq!(
            values,
            vec![(first.reflected, first.lower_loss); 2]
                .into_iter()
                .chain([(second.reflected, second.lower_loss); 2])
                .collect::<Vec<_>>()
        );
        assert_eq!(slots, original);
        assert_eq!(p.report.as_ref().unwrap().ground, g);
        eprintln!("NATIVE SEMI-INFINITE EQUAL-RATIO SUBNORMAL COEFFICIENTS AND FINITE CONTROL CLIPBOARD EXECUTED");
    }

    #[test]
    fn native_finite_backing_semi_infinite_loss_distinct_from_rounded_white_copy() {
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let protocol = Protocol::new(
            Units::VirtualInverseLength,
            Origin::Model,
            "Original model medium",
            "Original diffuse protocol",
        )
        .unwrap();
        let slot = |name: &str, top: bool| {
            let mut csv = format!("{}\n", Units::VirtualInverseLength.csv_header());
            for (i, nm) in mix::wavelengths().into_iter().enumerate() {
                let coefficients = if top {
                    "0,0"
                } else {
                    match i % 5 {
                        0 => "1e-40,1",
                        1 => "0,1",
                        2 => "1,0",
                        3 => "0,0",
                        _ => "0.25,1",
                    }
                };
                let _ = writeln!(csv, "{nm},{coefficients}");
            }
            Slot::csv(name, protocol.clone(), csv.as_bytes()).unwrap()
        };
        let slots = [Some(slot("Transparent upper", true)), Some(slot("Distinct lower limits", false)), None, None];
        let original = slots.clone();
        let g = Ground::Ideal(0.37);
        let mut p = LayerPanel::default();
        for _ in 0..3 {
            frame(&ctx, &mut p, &slots, g.clone(), vec![]);
        }
        let at = p.evaluate_rect.unwrap();
        click(&ctx, &mut p, &slots, g.clone(), at);
        let r = p.report.as_ref().unwrap();
        let expected = 1.414213562373095e-20_f64;
        let band = &r.result.bands[0];
        assert_eq!(band.lower_infinite, Some(1.));
        let shares = band.infinite.unwrap();
        assert_eq!(shares.reflected, 1.);
        assert!((shares.lower_loss - expected).abs() < 4e-36);
        assert_eq!(shares.upper_loss, 0.);
        assert_eq!(shares.support_loss, 0.);
        assert_eq!(r.result.bands[1].infinite.unwrap().lower_loss, 0.);
        assert_eq!(r.result.bands[2].infinite.unwrap().lower_loss, 1.);
        assert!(r.result.bands[3].infinite.is_none());
        assert_eq!(r.result.bands[4].infinite.unwrap().lower_loss, 0.5);

        // Real native row must not conceal the independently positive
        // loss as 0.0000000 when rounded reflected fraction remains 1.
        fn contains(shape: &egui::Shape, wanted: &str) -> bool {
            match shape {
                egui::Shape::Text(t) => t.galley.text() == wanted,
                egui::Shape::Vec(v) => v.iter().any(|s| contains(s, wanted)),
                _ => false,
            }
        }
        let visible = share_number(shares.lower_loss);
        assert_eq!(visible, "1.414214e-20");
        assert_eq!(share_number(0.), "0.0000000");
        assert_eq!(share_number(0.5), "0.5000000");
        let mut output = ctx.run_ui(
            RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 1600.))), ..Default::default() },
            |ui| p.show(ui, true, &slots, Some(g.borrowed())),
        );
        assert!(output.shapes.iter().any(|s| contains(&s.shape, &visible)));
        output.textures_delta.clear();

        let at = p.copy_rect.unwrap();
        let copy = click(&ctx, &mut p, &slots, g.clone(), at)
            .into_iter()
            .find_map(|c| match c {
                OutputCommand::CopyText(s) => Some(s),
                _ => None,
            })
            .expect("actual finite-backing report clipboard");
        let mut rows = copy.lines().skip_while(|line| !line.starts_with("nm\t"));
        let headers = rows.next().unwrap().split('\t').collect::<Vec<_>>();
        let lower_r = headers.iter().position(|c| *c == "lower R infinity").unwrap();
        let limit_loss = headers.iter().position(|c| *c == "limit lower loss").unwrap();
        for (i, line) in rows.enumerate() {
            let fields = line.split('\t').collect::<Vec<_>>();
            match i % 5 {
                0 => {
                    assert_eq!(fields[lower_r].parse::<f64>().unwrap(), 1.);
                    assert_eq!(fields[limit_loss].parse::<f64>().unwrap().to_bits(), shares.lower_loss.to_bits());
                }
                1 => assert_eq!(fields[limit_loss].parse::<f64>().unwrap().to_bits(), 0_f64.to_bits()),
                2 => assert_eq!(fields[limit_loss].parse::<f64>().unwrap(), 1.),
                3 => assert_eq!(fields[limit_loss], "undefined"),
                _ => assert_eq!(fields[limit_loss].parse::<f64>().unwrap(), 0.5),
            }
        }
        assert_eq!(
            copy.lines().filter(|row| row.split('\t').next().is_some_and(|x| x.parse::<u16>().is_ok())).count(),
            mix::N
        );
        assert_eq!(slots, original);
        assert_eq!(p.report.as_ref().unwrap().ground, g);
        eprintln!("NATIVE SEMI-INFINITE LOWER DIRECT LOSS VISIBLE AND EXACT CLIPBOARD EXECUTED");
    }

    #[test]
    fn native_finite_backing_recursive_near_unit_return_visible_and_exact_copy() {
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let protocol = Protocol::new(
            Units::VirtualInverseLength,
            Origin::Model,
            "Original synthetic absorber",
            "Exact mirror split",
        )
        .unwrap();
        let k = 2_f64.powi(-55);
        let mut csv = format!("{}\n", Units::VirtualInverseLength.csv_header());
        for (i, nm) in mix::wavelengths().into_iter().enumerate() {
            let (k, s) = if i % 2 == 0 { (k, 0.) } else { (0., 0.1) };
            let _ = writeln!(csv, "{nm},{k:.17e},{s:.17e}");
        }
        let slot = Slot::csv("Two identical finite films", protocol, csv.as_bytes()).unwrap();
        let slots = [Some(slot.clone()), Some(slot), None, None];
        let saved = slots.clone();
        let g = Ground::Ideal(1.);
        let mut p = LayerPanel { top_d: 1., lower_d: 1., ..LayerPanel::default() };
        for _ in 0..3 {
            frame(&ctx, &mut p, &slots, g.clone(), vec![]);
        }
        let at = p.evaluate_rect.unwrap();
        click(&ctx, &mut p, &slots, g.clone(), at);
        let report = p.report.as_ref().unwrap();
        let expected_r = 1_f64.next_down();
        for (i, row) in report.result.bands.iter().enumerate() {
            assert_eq!(row.lower_on_white, 1.);
            assert_eq!(row.upper_only.reflected, 1.);
            assert_eq!(row.finite, row.white);
            assert_eq!(row.finite.support_loss, 0.);
            if i % 2 == 0 {
                assert_eq!(row.upper.transmittance, 1.);
                assert_eq!(row.lower.transmittance, 1.);
                assert_eq!(row.finite.reflected, expected_r);
                assert_eq!(row.finite.upper_loss, 2_f64.powi(-54));
                assert_eq!(row.finite.lower_loss, 2_f64.powi(-54));
            } else {
                assert_eq!((row.finite.reflected, row.finite.upper_loss, row.finite.lower_loss), (1., 0., 0.));
            }
            assert!(row.finite.balance_error <= 2e-12);
        }
        // Exact distinction in real drawn numerical text, rather than
        // showing the positive deficit as the same formatted unit return.
        fn contains(shape: &egui::Shape, wanted: &str) -> bool {
            match shape {
                egui::Shape::Text(t) => t.galley.text() == wanted,
                egui::Shape::Vec(v) => v.iter().any(|s| contains(s, wanted)),
                _ => false,
            }
        }
        let shown = share_number(expected_r);
        assert_eq!(shown, "0.9999999999999999");
        assert_eq!(share_number(1.), "1.0000000");
        assert_eq!(share_number(0.75), "0.7500000");
        let mut output = ctx.run_ui(
            RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 1800.))), ..Default::default() },
            |ui| p.show(ui, true, &slots, Some(g.borrowed())),
        );
        assert!(output.shapes.iter().any(|s| contains(&s.shape, &shown)));
        output.textures_delta.clear();
        let at = p.copy_rect.unwrap();
        let copy = click(&ctx, &mut p, &slots, g.clone(), at)
            .into_iter()
            .find_map(|c| match c {
                OutputCommand::CopyText(s) => Some(s),
                _ => None,
            })
            .expect("actual finite recursive backing clipboard");
        let mut rows = copy.lines().skip_while(|line| !line.starts_with("nm\t"));
        let header = rows.next().unwrap().split('\t').collect::<Vec<_>>();
        let cols = ["finite returned", "finite upper loss", "finite lower loss", "finite support loss"]
            .map(|name| header.iter().position(|c| *c == name).unwrap());
        let copied = rows
            .map(|line| {
                let fields = line.split('\t').collect::<Vec<_>>();
                cols.map(|column| fields[column].parse::<f64>().unwrap())
            })
            .collect::<Vec<_>>();
        assert_eq!(copied.len(), mix::N);
        for (i, row) in copied.into_iter().enumerate() {
            assert_eq!(
                row,
                if i % 2 == 0 { [expected_r, 2_f64.powi(-54), 2_f64.powi(-54), 0.] } else { [1., 0., 0., 0.] }
            );
        }
        assert_eq!(slots, saved);
        assert_eq!(p.report.as_ref().unwrap().ground, g);
        eprintln!("NATIVE FINITE BACKING RECURSIVE NEAR UNIT RETURN VISIBLE AND EXACT CLIPBOARD EXECUTED");
    }

    #[test]
    fn native_finite_backing_layer_controls_exact_slots_order_stale_and_copy() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut p = LayerPanel::default();
        let parent = PigmentPanel::default();
        let slots = parent.pigments.clone();
        let original = slots.clone();
        let g = Ground::Ideal(0.22);
        for _ in 0..3 {
            frame(&ctx, &mut p, &slots, g.clone(), vec![]);
        }
        let r = p.evaluate_rect.unwrap();
        click(&ctx, &mut p, &slots, g.clone(), r);
        let report = p.report.as_ref().unwrap();
        let prior = report.result.clone();
        let text = report.text();
        assert_eq!(report.top, slots[0].clone().unwrap());
        assert_eq!(report.lower, slots[1].clone().unwrap());
        assert_eq!(report.evaluated_support, g.label());
        assert_eq!(report.evaluated_sources[0], Report::source(slots[0].as_ref().unwrap()));
        assert_eq!(slots, original);
        assert!(report.current(true, &slots, Some(g.borrowed())));
        let different_g = Ground::Ideal(0.6);
        frame(&ctx, &mut p, &slots, different_g.clone(), vec![]);
        assert!(!p.report.as_ref().unwrap().current(true, &slots, Some(different_g.borrowed())));
        assert_eq!(p.report.as_ref().unwrap().evaluated_support, g.label());
        let r = p.copy_rect.unwrap();
        assert!(
            click(&ctx, &mut p, &slots, different_g.clone(), r)
                .iter()
                .any(|c| matches!(c,OutputCommand::CopyText(s) if s==&text))
        );
        assert_eq!(p.report.as_ref().unwrap().result, prior);
        frame(&ctx, &mut p, &slots, g.clone(), vec![]);
        let r = p.swap_rect.unwrap();
        click(&ctx, &mut p, &slots, g.clone(), r);
        assert_eq!((p.top, p.lower, p.top_d, p.lower_d), (1, 0, 0.6, 0.25));
        assert!(p.report.is_none());
        let r = p.evaluate_rect.unwrap();
        click(&ctx, &mut p, &slots, g.clone(), r);
        let reversed = p.report.as_ref().unwrap();
        assert!(
            reversed
                .result
                .bands
                .iter()
                .zip(&prior.bands)
                .any(|(a, b)| (a.finite.reflected - b.finite.reflected).abs() > 1e-5)
        );
        let mut removed = slots.clone();
        removed[1] = None;
        frame(&ctx, &mut p, &removed, g.clone(), vec![]);
        assert!(!p.report.as_ref().unwrap().current(true, &removed, Some(g.borrowed())));
        let r = p.evaluate_rect.unwrap();
        click(&ctx, &mut p, &removed, g, r);
        assert_eq!(
            p.report.as_ref().unwrap().top,
            slots[1].clone().unwrap(),
            "disabled stale source cannot recalculate or replace frozen report"
        );
    }

    #[test]
    fn native_finite_backing_visible_frozen_support_and_source_receipts_after_replacement_and_refusal() {
        fn positions(shape: &egui::Shape, clip: Rect, token: &str, ys: &mut Vec<f32>) {
            match shape {
                egui::Shape::Text(t)
                    if t.galley.text().contains(token) && clip.contains(t.pos + t.galley.size() / 2.) =>
                {
                    ys.push(t.pos.y);
                }
                egui::Shape::Vec(v) => {
                    for s in v {
                        positions(s, clip, token, ys);
                    }
                }
                _ => {}
            }
        }
        let ys = |out: &egui::FullOutput, token: &str| {
            let mut result = Vec::new();
            for s in &out.shapes {
                positions(&s.shape, s.clip_rect, token, &mut result);
            }
            result.sort_by(f32::total_cmp);
            result
        };
        let one_y = |out: &egui::FullOutput, token: &str| {
            let a = ys(out, token);
            assert_eq!(a.len(), 1, "actual visible label: {token}");
            a[0]
        };
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1250., 2100.));
        let mut time = 0.;
        let mut parent = PigmentPanel::default();
        let mut frame = |parent: &mut PigmentPanel, events: Vec<Event>| {
            time += 1. / 60.;
            let mut out = ctx.run_ui(
                RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() },
                |ui| {
                    // Same source extraction and actual child view as the
                    // parent Pigment Lab's finite-backing collapsing section.
                    let current = parent.protocol_current();
                    let support = GroundRef::current(parent.ground_mode, parent.ideal_ground, parent.ground.as_ref());
                    parent.finite_backing_panel.show(ui, current, &parent.pigments, support);
                },
            );
            out.textures_delta.clear();
            out
        };
        let click_parent =
            |p: &mut PigmentPanel,
             which: fn(&LayerPanel) -> Option<Rect>,
             frame: &mut dyn FnMut(&mut PigmentPanel, Vec<Event>) -> egui::FullOutput| {
                frame(p, vec![]);
                let at = which(&p.finite_backing_panel).expect("actual finite-backing widget").center();
                assert!(screen.contains(at));
                let events = |pressed| {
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
                frame(p, events(true));
                frame(p, events(false))
            };
        let copy = |p: &mut PigmentPanel, frame: &mut dyn FnMut(&mut PigmentPanel, Vec<Event>) -> egui::FullOutput| {
            let out = click_parent(p, |p| p.copy_rect, frame);
            let texts: Vec<_> = out
                .platform_output
                .commands
                .into_iter()
                .filter_map(|cmd| match cmd {
                    OutputCommand::CopyText(text) => Some(text),
                    _ => None,
                })
                .collect();
            assert_eq!(texts.len(), 1, "actual native Copy of frozen result");
            texts.into_iter().next().unwrap()
        };
        let csv = |header: &str, tail: &str| {
            let mut s = format!("{header}\n");
            for nm in mix::wavelengths() {
                let _ = writeln!(s, "{nm},{tail}");
            }
            s.into_bytes()
        };
        let old_upper = csv(Units::VirtualInverseLength.csv_header(), "0.2,0.9");
        let new_upper = csv(Units::VirtualInverseLength.csv_header(), ".2,.9");
        let lower = csv(Units::VirtualInverseLength.csv_header(), "0.8,1.7");
        let old_ground = csv("wavelength_nm,reflectance_fraction", "0.25");
        let new_ground = csv("wavelength_nm,reflectance_percent", "25");
        let old_upper_sha = "a0fc43882182671ddeb48fb046376ca69b8c95b02cd7883846bd2182406460dc";
        let new_upper_sha = "4feb11fcd8e1b6c6096eee713d0e476cbbc9ed39ed655bf1265f0cc27c7368f9";
        let old_ground_sha = "dd2340c08cfefceda93c32efc50c0a75758ffbef3fbaccd06f25c65668e89a09";
        let new_ground_sha = "8dc6fcadc79bd6d30e11a233098643b48f522d7e52f0aed45d105e903ab1c178";
        // Original synthetic numerical fixtures, not measured paint.
        // Use actual parent import owners called after file selection.
        parent.import_coefficients(0, "Same upper.csv", &old_upper).unwrap();
        parent.import_coefficients(1, "Lower.csv", &lower).unwrap();
        parent.ground_geometry = Geometry::FortyFive0;
        parent.ground_uv = Uv::Controlled;
        parent.ground_setup = "Old opaque support setup".into();
        parent.ground_origin = MeasureOrigin::Synthetic;
        parent.stage_ground_choice(Some(Ok(("Same support.csv".into(), old_ground.clone())))).unwrap().unwrap();
        parent.confirm_ground().unwrap();
        parent.import_ground().unwrap();
        let first_slots = parent.pigments.clone();
        let first_ground = parent.ground.clone().unwrap();
        assert_eq!(first_ground.receipt().sha256(), old_ground_sha);
        for _ in 0..3 {
            frame(&mut parent, vec![]);
        }
        click_parent(&mut parent, |p| p.evaluate_rect, &mut frame);
        let report = parent.finite_backing_panel.report.as_ref().unwrap();
        let first = report.result.clone();
        let old_text = report.text();
        assert_eq!(report.evaluated_sources[0], Report::source(first_slots[0].as_ref().unwrap()));
        assert_eq!(report.evaluated_support, first_ground.description());
        assert!((first.bands[0].finite.reflected - 0.41870829755390715).abs() < 1e-10);
        let out = frame(&mut parent, vec![]);
        let current_support = tr("Current opaque support for the next comparison");
        let evaluated = tr("Evaluated inputs (frozen)");
        let evaluated_support = tr("Evaluated opaque support");
        let stale = tr(
            "Frozen prior result: current selected sources, applied protocol or support changed. Recalculate explicitly for the new inputs.",
        );
        let initial_ground_ys = ys(&out, old_ground_sha);
        assert_eq!(initial_ground_ys.len(), 2, "live and evaluated support each identify admitted old bytes");
        assert!(initial_ground_ys[0] > one_y(&out, current_support));
        assert!(initial_ground_ys[1] > one_y(&out, evaluated_support));
        assert!(one_y(&out, old_upper_sha) > one_y(&out, evaluated));
        assert!(
            one_y(&out, &format!("{} 1 · {} 0.25", tr("Evaluated upper slot"), tr("Thickness")))
                > one_y(&out, evaluated)
        );
        assert!(ys(&out, stale).is_empty());
        assert_eq!(copy(&mut parent, &mut frame), old_text);

        // An edited import declaration alone is not the admitted support.
        // Unconfirmed and then malformed replacements both refuse through
        // the actual parent import owner, so current and evaluated remain old.
        parent.ground_geometry = Geometry::D8Sce;
        parent.ground_uv = Uv::Excluded;
        parent.ground_setup = "New opaque support setup".into();
        parent.stage_ground_choice(Some(Ok(("Same support.csv".into(), new_ground.clone())))).unwrap().unwrap();
        let refusal = parent.import_ground();
        assert!(refusal.is_err());
        parent.notice(refusal);
        parent
            .stage_ground_choice(Some(Ok((
                "Same support.csv".into(),
                b"wavelength_nm,reflectance_percent\n380,25\n".to_vec(),
            ))))
            .unwrap()
            .unwrap();
        parent.confirm_ground().unwrap();
        let refusal = parent.import_ground();
        assert!(refusal.is_err());
        parent.notice(refusal);
        assert_eq!(parent.ground.as_ref(), Some(&first_ground));
        let out = frame(&mut parent, vec![]);
        assert_eq!(ys(&out, old_ground_sha).len(), 2);
        assert!(ys(&out, new_ground_sha).is_empty());
        assert!(ys(&out, "New opaque support setup").is_empty());
        assert!(ys(&out, stale).is_empty());
        assert_eq!(copy(&mut parent, &mut frame), old_text);

        // Same names and exact same numerical coefficients/reflectance,
        // different original bytes, support units and declared condition.
        parent.stage_ground_choice(Some(Ok(("Same support.csv".into(), new_ground.clone())))).unwrap().unwrap();
        parent.confirm_ground().unwrap();
        parent.import_ground().unwrap();
        parent.import_coefficients(0, "Same upper.csv", &new_upper).unwrap();
        assert_eq!(parent.ground.as_ref().unwrap().values(), first_ground.values());
        assert_eq!(
            parent.pigments[0].as_ref().unwrap().coefficients(),
            first_slots[0].as_ref().unwrap().coefficients()
        );
        let out = frame(&mut parent, vec![]);
        let warning_y = one_y(&out, stale);
        let current_new_y = one_y(&out, new_ground_sha);
        let old_evaluated_y = one_y(&out, old_ground_sha);
        let old_upper_y = one_y(&out, old_upper_sha);
        assert!(one_y(&out, current_support) < current_new_y && current_new_y < warning_y);
        assert!(warning_y < one_y(&out, evaluated));
        assert!(one_y(&out, evaluated_support) < old_evaluated_y);
        assert!(one_y(&out, evaluated) < old_upper_y && old_upper_y < one_y(&out, evaluated_support));
        assert!(one_y(&out, "New opaque support setup") < warning_y);
        assert!(one_y(&out, "Old opaque support setup") > warning_y);
        assert!(ys(&out, new_upper_sha).is_empty(), "new same-name slot is not attributed to the old result");
        assert_eq!(parent.finite_backing_panel.report.as_ref().unwrap().result, first);
        assert_eq!(copy(&mut parent, &mut frame), old_text);

        // Refuse the next comparison when the active parent protocol is
        // unconfirmed. Old data and its visible provenance remain copyable.
        parent.confirmed = false;
        click_parent(&mut parent, |p| p.evaluate_rect, &mut frame);
        let out = frame(&mut parent, vec![]);
        assert!(one_y(&out, old_ground_sha) > one_y(&out, stale));
        assert_eq!(copy(&mut parent, &mut frame), old_text);
        parent.confirmed = true;
        click_parent(&mut parent, |p| p.evaluate_rect, &mut frame);
        let next = parent.finite_backing_panel.report.as_ref().unwrap();
        assert_eq!(next.result, first);
        let new_text = next.text();
        assert_ne!(new_text, old_text);
        assert_eq!(old_text.split_once("\nnm\t").unwrap().1, new_text.split_once("\nnm\t").unwrap().1);
        let out = frame(&mut parent, vec![]);
        assert!(ys(&out, stale).is_empty());
        assert!(ys(&out, old_ground_sha).is_empty() && ys(&out, old_upper_sha).is_empty());
        assert!(one_y(&out, new_upper_sha) > one_y(&out, evaluated));
        let new_ground_ys = ys(&out, new_ground_sha);
        assert_eq!(new_ground_ys.len(), 2);
        assert!(new_ground_ys[1] > one_y(&out, evaluated_support));
        assert_eq!(copy(&mut parent, &mut frame), new_text);
        assert!(parent.prepared_palette().is_none());
    }

    #[test]
    fn native_finite_backing_warm_imported_support_is_borrowed_and_frozen_only_on_evaluate() {
        let parent = PigmentPanel::default();
        let slots = parent.pigments.clone();
        let method =
            Method::new(Geometry::FortyFive0, MeasuredBacking::Opaque, Uv::Controlled, "Same admitted setup").unwrap();
        let support = |spelling: &str| {
            let mut csv = String::from("wavelength_nm,reflectance_fraction\n");
            for nm in mix::wavelengths() {
                let _ = writeln!(csv, "{nm},{spelling}");
            }
            Reflectance::from_csv(
                "Same admitted source",
                csv.as_bytes(),
                method.clone(),
                MeasureOrigin::Synthetic,
                true,
            )
            .unwrap()
        };
        let source = support("0.25");
        let replacement = support(".25");
        assert_eq!(source.values(), replacement.values());
        assert_ne!(source.receipt().sha256(), replacement.receipt().sha256());
        assert_eq!(source.method(), replacement.method());

        let (former_ctx, current_ctx) = (Context::default(), Context::default());
        crate::look::install_fonts_now(&former_ctx);
        crate::look::install_fonts_now(&current_ctx);
        let (mut former, mut current) = (LayerPanel::default(), LayerPanel::default());
        let former_copies = std::cell::Cell::new(0);
        let borrowed_passes = std::cell::Cell::new(0);
        let draw = |ctx: &Context,
                    panel: &mut LayerPanel,
                    ground: Option<&Reflectance>,
                    old: bool,
                    time: f64,
                    events: Vec<Event>| {
            ctx.clone().run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1250., 2100.))),
                    events,
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    if old {
                        // Literal former Ground::current imported route, at the same rendered pass.
                        let owned = ground.map(|r| {
                            former_copies.set(former_copies.get() + 1);
                            Ground::Imported(Box::new(r.clone()))
                        });
                        panel.show(ui, true, &slots, owned.as_ref().map(Ground::borrowed));
                    } else {
                        let borrowed = GroundRef::current(GroundMode::Imported, 0.5, ground);
                        if let Some(GroundRef::Imported(r)) = borrowed {
                            assert!(
                                std::ptr::eq(r, ground.unwrap()),
                                "the actual admitted source, not a translated or cloned record"
                            );
                            borrowed_passes.set(borrowed_passes.get() + 1);
                        } else {
                            assert!(ground.is_none());
                        }
                        panel.show(ui, true, &slots, borrowed);
                    }
                },
            )
        };
        let mut time = 0.;
        let mut pair =
            |former: &mut LayerPanel, current: &mut LayerPanel, ground: Option<&Reflectance>, events: Vec<Event>| {
                time += 1. / 60.;
                let a = draw(&former_ctx, former, ground, true, time, events.clone());
                let b = draw(&current_ctx, current, ground, false, time, events);
                assert_eq!(a.shapes, b.shapes, "exact actual native source label, chart, status and control shapes");
                assert_eq!(former.evaluate_rect, current.evaluate_rect);
                assert_eq!(former.copy_rect, current.copy_rect);
                (a, b)
            };
        let pointer = |at: Pos2, pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        FROZEN_IMPORTED_SUPPORTS.with(|n| n.set(0));
        for _ in 0..3 {
            pair(&mut former, &mut current, Some(&source), vec![]);
        }
        assert_eq!(FROZEN_IMPORTED_SUPPORTS.with(|n| n.get()), 0);
        assert!(former.report.is_none() && current.report.is_none());
        let at = current.evaluate_rect.unwrap().center();
        pair(&mut former, &mut current, Some(&source), pointer(at, true));
        pair(&mut former, &mut current, Some(&source), pointer(at, false));
        assert_eq!(FROZEN_IMPORTED_SUPPORTS.with(|n| n.get()), 2, "one freeze for each explicit successful comparison");
        let report = current.report.as_ref().unwrap();
        let GroundRef::Imported(frozen) = report.ground.borrowed() else {
            panic!("owned imported report");
        };
        assert_eq!(frozen, &source);
        assert!(!std::ptr::eq(frozen, &source));
        assert_eq!(report.result, former.report.as_ref().unwrap().result);
        let old_text = report.text();
        let frozen_sources = report.evaluated_sources.clone();
        assert_eq!(report.evaluated_support, source.description());
        assert_eq!(old_text, former.report.as_ref().unwrap().text());

        let before_copies = former_copies.get();
        let before_borrows = borrowed_passes.get();
        for _ in 0..8 {
            let (a, b) = pair(&mut former, &mut current, Some(&source), vec![]);
            let a_jobs = former_ctx.tessellate(a.shapes, a.pixels_per_point);
            let b_jobs = current_ctx.tessellate(b.shapes, b.pixels_per_point);
            assert!(!a_jobs.is_empty());
            assert_eq!(a_jobs.len(), b_jobs.len());
            for (a, b) in a_jobs.iter().zip(&b_jobs) {
                assert_eq!(a.clip_rect, b.clip_rect);
                let (egui::epaint::Primitive::Mesh(a), egui::epaint::Primitive::Mesh(b)) = (&a.primitive, &b.primitive)
                else {
                    panic!("native ordinary scientific chart and text meshes");
                };
                assert_eq!(a.texture_id, b.texture_id);
                assert_eq!(a.indices, b.indices);
                assert_eq!(a.vertices, b.vertices);
            }
        }
        assert!(former_copies.get() - before_copies >= 8);
        assert_eq!(former_copies.get() - before_copies, borrowed_passes.get() - before_borrows);
        assert_eq!(
            FROZEN_IMPORTED_SUPPORTS.with(|n| n.get()),
            2,
            "no idle imported support or report copy on current path"
        );

        // Same numeric grid, distinct exact admitted receipt: keep the
        // previous frozen result stale, and copy its original unchanged report.
        pair(&mut former, &mut current, Some(&replacement), vec![]);
        assert!(!current.report.as_ref().unwrap().current(true, &slots, Some(GroundRef::Imported(&replacement))));
        assert_eq!(current.report.as_ref().unwrap().text(), old_text);
        assert_eq!(current.report.as_ref().unwrap().evaluated_support, source.description());
        assert_eq!(current.report.as_ref().unwrap().evaluated_sources, frozen_sources);
        let at = current.copy_rect.unwrap().center();
        pair(&mut former, &mut current, Some(&replacement), pointer(at, true));
        let (a, b) = pair(&mut former, &mut current, Some(&replacement), pointer(at, false));
        for output in [a, b] {
            assert!(
                output
                    .platform_output
                    .commands
                    .iter()
                    .any(|command| matches!(command, OutputCommand::CopyText(text) if text == &old_text))
            );
        }
        assert_eq!(FROZEN_IMPORTED_SUPPORTS.with(|n| n.get()), 2);
        // Missing support cannot replace a frozen report or clone anything.
        let before_copies = former_copies.get();
        pair(&mut former, &mut current, None, vec![]);
        let at = current.evaluate_rect.unwrap().center();
        pair(&mut former, &mut current, None, pointer(at, true));
        pair(&mut former, &mut current, None, pointer(at, false));
        assert_eq!(current.report.as_ref().unwrap().text(), old_text);
        assert_eq!(former_copies.get(), before_copies);
        assert_eq!(FROZEN_IMPORTED_SUPPORTS.with(|n| n.get()), 2);
        // Explicit successful recalculation is the only new owner copy.
        pair(&mut former, &mut current, Some(&replacement), vec![]);
        let at = current.evaluate_rect.unwrap().center();
        pair(&mut former, &mut current, Some(&replacement), pointer(at, true));
        pair(&mut former, &mut current, Some(&replacement), pointer(at, false));
        assert_eq!(FROZEN_IMPORTED_SUPPORTS.with(|n| n.get()), 4);
        let report = current.report.as_ref().unwrap();
        assert!(report.current(true, &slots, Some(GroundRef::Imported(&replacement))));
        assert!(report.text().contains(replacement.receipt().sha256()));
        assert_eq!(report.evaluated_support, replacement.description());
        assert_eq!(report.evaluated_sources, frozen_sources);
        assert_ne!(report.text(), old_text);
        assert_eq!(report.text(), former.report.as_ref().unwrap().text());
    }

    #[test]
    fn native_finite_backing_admitted_csv_and_spectral_support_exact_custody() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let protocol = Protocol::new(
            Units::PerMillimeter,
            Origin::DeclaredMeasured,
            "Fixture medium",
            "Fixture shared diffuse measurements",
        )
        .unwrap();
        let csv = |k: &str, s: &str| {
            let mut text = format!("{}\n", Units::PerMillimeter.csv_header());
            for nm in mix::wavelengths() {
                let _ = writeln!(text, "{nm},{k},{s}");
            }
            text.into_bytes()
        };
        // Original synthetic fixture rows test only the declared-data route;
        // they are not actual measured paint samples.
        let a = csv("0.2", "0.9");
        let b = csv("0.8", "1.7");
        let top = Slot::csv("Upper fixture", protocol.clone(), &a).unwrap();
        let lower = Slot::csv("Lower fixture", protocol.clone(), &b).unwrap();
        let slots = [Some(top.clone()), Some(lower.clone()), None, None];
        let mut support = String::from("wavelength_nm,reflectance_fraction\n");
        for (i, nm) in mix::wavelengths().into_iter().enumerate() {
            let _ = writeln!(support, "{nm},{}", 0.1 + 0.8 * i as f64 / (mix::N - 1) as f64);
        }
        let method =
            Method::new(Geometry::FortyFive0, MeasuredBacking::Opaque, Uv::Controlled, "Fixture backing setup")
                .unwrap();
        let actual = Reflectance::from_csv(
            "Original synthetic support fixture",
            support.as_bytes(),
            method,
            MeasureOrigin::Synthetic,
            true,
        )
        .unwrap();
        let g = Ground::Imported(Box::new(actual.clone()));
        let mut p = LayerPanel::default();
        for _ in 0..3 {
            frame(&ctx, &mut p, &slots, g.clone(), vec![]);
        }
        let r = p.evaluate_rect.unwrap();
        click(&ctx, &mut p, &slots, g.clone(), r);
        let report = p.report.as_ref().unwrap();
        assert_eq!((report.top.clone(), report.lower.clone()), (top, lower));
        assert_eq!(report.ground, g);
        assert_eq!(report.result.bands.iter().map(|b| b.support).collect::<Vec<_>>(), actual.values().to_vec());
        assert!(report.current(true, &slots, Some(g.borrowed())));
        assert!(report.text().contains(&layers::csv_source_sha256(&report.top).unwrap()));
        // Same name and coefficients, different original CSV bytes: not
        // interchangeable with the frozen exact source identity.
        let new = Slot::csv("Upper fixture", protocol, &csv(".2", "0.9")).unwrap();
        let old = report.top.coefficients().clone();
        assert_eq!(new.coefficients(), &old);
        let replaced = [Some(new), slots[1].clone(), None, None];
        assert!(!report.current(true, &replaced, Some(g.borrowed())));
        assert!(!report.current(false, &slots, Some(g.borrowed())));
    }
}
