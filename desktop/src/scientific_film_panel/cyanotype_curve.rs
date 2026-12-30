//! Detached sensitometric comparison. Only local text and a synthetic example
//! enter it; no painting, instrument, light source, pigment, or file is owned.
use std::borrow::Cow;

use egui::{Color32, Rect, Sense, Stroke, TextEdit, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::cyanotype_curve::{self as lab, Curve, Evaluation, Interval, Trace},
    tr,
};
const MAX_METADATA_CHARS: usize = 256;
const SOURCE_URL: &str = "https://resources.culturalheritage.org/pmgtopics/2003-volume-ten/10_02_Ware.html";

#[cfg(test)]
std::thread_local! {
    static ROLLBACK_TEXT_WORK: std::cell::Cell<[usize; 2]> = const { std::cell::Cell::new([0; 2]) };
}

// egui's native Cow TextBuffer borrows without copying through layout and
// idle/read-only input. Mutating operations own the edited text on demand;
// the original remains intact until the same whole-edit admission as before.
fn staged_text_edit(
    text: &mut String,
    too_long: impl FnOnce(&str) -> bool,
    edit: impl FnOnce(&mut dyn egui::TextBuffer) -> egui::Response,
) -> (egui::Response, bool) {
    let mut staged = Cow::Borrowed(text.as_str());
    let response = edit(&mut staged);
    let refused = response.changed() && too_long(staged.as_ref());
    #[cfg(test)]
    ROLLBACK_TEXT_WORK.with(|work| {
        let mut counts = work.get();
        counts[usize::from(matches!(&staged, Cow::Owned(_)))] += 1;
        work.set(counts);
    });
    if !refused && let Cow::Owned(value) = staged {
        *text = value;
    }
    (response, refused)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Origin {
    #[default]
    Entered,
    SyntheticDerived,
}
impl Origin {
    fn label(self) -> &'static str {
        match self {
            Self::Entered => tr("User-declared source pairs · not independently verified"),
            Self::SyntheticDerived => tr("Synthetic example or edited synthetic derivative · NOT measured"),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Forward,
    InverseA,
    InverseB,
}
impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Forward => tr("Density from relative exposure"),
            Self::InverseA => tr("All relative exposures for density · A"),
            Self::InverseB => tr("All relative exposures for density · B"),
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Draft {
    data: String,
    exposure_reference: String,
    density_context: String,
    forward_query: String,
    inverse_query: String,
    mode: Mode,
    origin: Origin,
}
impl Draft {
    fn synthetic() -> Self {
        Self {
            data: "0.01\t0.10\t0.10\n0.1\t0.15\t0.14\n1\t0.80\t0.65\n10\t1.40\t1.13\n100\t1.40\t1.20\n1000\t0.90\t0.75"
                .to_owned(), // i18n: literal
            exposure_reference: tr("Invented relative-exposure axis, not a light setting").to_owned(),
            density_context: tr("Invented channel A/B comparison, not red-channel measurement").to_owned(),
            forward_query: "1".to_owned(),
            inverse_query: "1.4".to_owned(),
            mode: Mode::Forward,
            origin: Origin::SyntheticDerived,
        }
    }
    fn query(&self) -> &str {
        if self.mode == Mode::Forward { &self.forward_query } else { &self.inverse_query }
    }
    fn query_mut(&mut self) -> &mut String {
        if self.mode == Mode::Forward { &mut self.forward_query } else { &mut self.inverse_query }
    }
    fn report(&self) -> Result<Report, Problem> {
        let curve = Curve::parse(&self.data).map_err(Problem::Curve)?;
        for (value, problem) in
            [(&self.exposure_reference, Problem::ExposureReference), (&self.density_context, Problem::DensityContext)]
        {
            if value.trim().is_empty()
                || value.chars().count() > MAX_METADATA_CHARS
                || value.chars().any(char::is_control)
            {
                return Err(problem);
            }
        }
        let query = lab::query_number(self.query()).map_err(Problem::Curve)?;
        let result = match self.mode {
            Mode::Forward => ResultData::Forward(curve.evaluate(query).map_err(Problem::Curve)?),
            Mode::InverseA => ResultData::Inverse(curve.inverse(Trace::A, query).map_err(Problem::Curve)?),
            Mode::InverseB => ResultData::Inverse(curve.inverse(Trace::B, query).map_err(Problem::Curve)?),
        };
        Ok(Report { draft: self.clone(), curve, query, result })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Problem {
    Curve(lab::Error),
    ExposureReference,
    DensityContext,
    SourceEditTooLong,
    MetadataEditTooLong,
    QueryEditTooLong,
}
impl Problem {
    fn text(self) -> String {
        use lab::Error as E;
        let line = |message: &str, n: usize| format!("{}: {} ({})", tr("Source line"), n, message);
        match self {
            Self::ExposureReference => tr("Declare the exposure reference in a single line of at most 256 characters, without control characters.").to_owned(),
            Self::SourceEditTooLong => tr("Oversized source edit refused. Previous text retained, without truncation. Calculate explicitly to use that previous source.").to_owned(),
            Self::MetadataEditTooLong => tr("Oversized reference/context edit refused. Previous text retained; no result carried forward.").to_owned(),
            Self::QueryEditTooLong => tr("Oversized query edit refused. Previous text retained; no result carried forward.").to_owned(),
            Self::DensityContext => tr("Declare the density channel, signal reference and measurement or synthetic context in a single line of at most 256 characters, without control characters.").to_owned(),
            Self::Curve(e) => match e {
                E::TextTooLong => tr("Source exceeds 16,384 bytes; no truncated data was calculated.").to_owned(),
                E::RowCount => tr("Enter 2–64 complete source rows.").to_owned(),
                E::Columns(n) => line(tr("Each row must have the same two or three whitespace-separated decimal fields."), n),
                E::Number(n) => line(tr("Invalid, nonfinite or underflowed number."), n),
                E::Exposure(n) => line(tr("Relative exposure ratio outside 1e−12 to 1e12."), n),
                E::Density(n) => line(tr("Reflectance density outside the application range 0–6."), n),
                E::Order(n) => line(tr("Relative exposure must be strictly increasing. Rows were not reordered or averaged."), n),
                E::Spacing(n) => line(tr("Adjacent log10 exposure coordinates are less than 1e−9 apart."), n),
                E::QueryNumber => tr("Enter a finite decimal query; nonzero underflow is not zero.").to_owned(),
                E::QueryExposure => tr("Query relative exposure ratio outside 1e−12 to 1e12.").to_owned(),
                E::QueryDensity => tr("Query reflectance density outside the application range 0–6.").to_owned(),
                E::OutsideExposure => tr("Query outside the entered exposure range. No extrapolation or clipping.").to_owned(),
                E::NoSecondTrace => tr("Trace B was not supplied; do not infer a second trace.").to_owned(),
            },
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
enum ResultData {
    Forward(Evaluation),
    Inverse(Vec<Interval>),
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Report {
    draft: Draft,
    curve: Curve,
    query: f64,
    result: ResultData,
}
fn origin_text(origin: lab::Origin) -> &'static str {
    match origin {
        lab::Origin::EnteredKnot => tr("Exact supplied source knot"),
        lab::Origin::Interpolated => tr("Modeled log-linear interpolation, not measured"),
    }
}
fn exact_value(value: f64) -> String {
    format!("{value:.17e}")
}
fn option_text(value: Option<f64>) -> String {
    value.map_or_else(|| tr("Not supplied").to_owned(), exact_value)
}
fn interval_text(i: &Interval) -> String {
    if i.start == i.end {
        format!("{} {:.17e} · log₁₀ {:.17e}", tr("Modeled point"), i.start.exposure_ratio, i.start.log10_ratio)
    } else {
        format!(
            "{} [{:.17e}, {:.17e}] · log₁₀ [{:.17e}, {:.17e}]",
            tr("Modeled plateau interval"),
            i.start.exposure_ratio,
            i.end.exposure_ratio,
            i.start.log10_ratio,
            i.end.log10_ratio
        )
    }
}
fn limit_notice() -> &'static str {
    tr(
        "Signal ratio is 10^(-D) relative to the declared measurement reference, not sRGB, spectral reflectance or perceived lightness. No absolute exposure, reciprocity, instrument calibration, chemistry, recipe, conservation advice or artwork change is inferred.",
    )
}
impl Report {
    fn text(&self) -> String {
        let mut out = format!(
            "{}\n{}\n{}\n{}\n{}: {}\n{}: {}\n{}: {}\n{}: {:.17e}\n{}:\n{}\n",
            tr("Cyanotype tonal response · local characteristic curve"),
            self.draft.origin.label(),
            tr("Ware (2003), Figure 1 and characteristic-curve experiment; no source measurements are embedded."),
            SOURCE_URL,
            tr("Declared relative exposure reference"),
            self.draft.exposure_reference,
            tr("Declared density channel/reference and context"),
            self.draft.density_context,
            tr("Query mode"),
            self.draft.mode.name(),
            tr("Query"),
            self.query,
            tr("Exact entered source rows, relative H then D_A and optional D_B"),
            self.draft.data,
        );
        match &self.result {
            ResultData::Forward(e) => {
                let p = e.point;
                out.push_str(&format!(
                    "{}\n{}: {:.17e}\n{}: {:.17e}\n{}: {}\n{}: {}\n{}: {}\n{}: {}\n",
                    origin_text(e.origin),
                    tr("log₁₀(relative H)"),
                    p.at.log10_ratio,
                    tr("Density A"),
                    p.density_a,
                    tr("Density B"),
                    option_text(p.density_b),
                    tr("Density change B − A"),
                    option_text(p.delta_density()),
                    tr("Signal ratio A"),
                    option_text(p.signal(Trace::A)),
                    tr("Signal ratio B"),
                    option_text(p.signal(Trace::B)),
                ));
            }
            ResultData::Inverse(ranges) => {
                out.push_str(&format!("{}: {}\n", tr("Connected modeled solutions"), ranges.len()));
                for interval in ranges {
                    out.push_str(&interval_text(interval));
                    out.push('\n');
                }
            }
        }
        out.push_str(tr("Between knots: linear interpolation in log10(relative H). All reversals and plateaus are retained; no extrapolation, smoothing or automatic alternate solution selection. Display precision is not measurement uncertainty."));
        out.push('\n');
        out.push_str(limit_notice());
        out
    }
}
#[derive(Default)]
pub(super) struct CyanotypeCurvePanel {
    draft: Draft,
    report: Option<Report>,
    error: Option<Problem>,
    #[cfg(test)]
    fields: [Option<Rect>; 4],
    #[cfg(test)]
    buttons: [Option<Rect>; 4],
    #[cfg(test)]
    modes: [Option<Rect>; 3],
}
impl CyanotypeCurvePanel {
    #[cfg(test)]
    pub(super) fn evidence(&self) -> (Draft, Option<Report>, Option<Problem>) {
        (self.draft.clone(), self.current_report().cloned(), self.error)
    }
    #[cfg(test)]
    pub(super) fn button_rect(&self, i: usize) -> Option<Rect> {
        self.buttons[i]
    }
    fn current_report(&self) -> Option<&Report> {
        self.report.as_ref().filter(|r| r.draft == self.draft)
    }
    fn invalidate(&mut self) {
        self.report = None;
        self.error = None;
    }
    fn calculate(&mut self) {
        self.invalidate();
        match self.draft.report() {
            Ok(r) => self.report = Some(r),
            Err(e) => self.error = Some(e),
        }
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.heading(tr("Cyanotype · measured-pair tonal study"));
        ui.small(tr("Ware's characteristic curves compared reflectance-channel density with logarithmic relative exposure. This detached comparison preserves your actual source pairs, including reversals and plateaus. It is not a digital cyanotype colour filter or a printing recipe."));
        ui.hyperlink_to(tr("Ware (2003) · experimental characteristic curve, Figure 1"), SOURCE_URL);
        ui.strong(self.draft.origin.label());
        let mut edited = false;
        let mut refused = None;
        ui.horizontal_wrapped(|ui| {
            let load = ui.button(tr("Load synthetic tonal example"));
            let clear = ui.button(tr("Clear local tonal study"));
            #[cfg(test)]
            {
                self.buttons[0] = Some(load.rect);
                self.buttons[1] = Some(clear.rect);
            }
            if load.clicked() {
                self.draft = Draft::synthetic();
                edited = true;
            }
            if clear.clicked() {
                self.draft = Draft::default();
                edited = true;
            }
        });
        ui.label(tr("Source rows: relative H then D_A, optionally D_B on every row"));
        ui.small(tr("Use increasing positive ratios to a declared common exposure reference and decimal points. Use spaces or tabs; 2–64 rows. Density D is dimensionless, 0–6 in this study. Both traces must use the same declared density channel and reference."));
        // Reject an oversized edit atomically instead of truncating a paste
        // into what might appear to be a valid but incomplete measurement table.
        let (source, oversized) = staged_text_edit(
            &mut self.draft.data,
            |text| text.len() > lab::MAX_TEXT_BYTES,
            |text| ui.add(TextEdit::multiline(text).desired_width(f32::INFINITY).desired_rows(6)),
        );
        edited |= source.changed();
        if oversized {
            refused = Some(Problem::SourceEditTooLong);
        }
        ui.label(tr("Declared relative exposure reference"));
        let (reference, oversized) = staged_text_edit(
            &mut self.draft.exposure_reference,
            |text| text.chars().count() > MAX_METADATA_CHARS,
            |text| ui.add(TextEdit::singleline(text).desired_width(f32::INFINITY)),
        );
        edited |= reference.changed();
        if oversized {
            refused = Some(Problem::MetadataEditTooLong);
        }
        ui.label(tr("Declared density channel/reference and context"));
        let (context, oversized) = staged_text_edit(
            &mut self.draft.density_context,
            |text| text.chars().count() > MAX_METADATA_CHARS,
            |text| ui.add(TextEdit::singleline(text).desired_width(f32::INFINITY)),
        );
        edited |= context.changed();
        if oversized {
            refused = Some(Problem::MetadataEditTooLong);
        }
        ui.horizontal_wrapped(|ui| {
            for (i, mode) in [Mode::Forward, Mode::InverseA, Mode::InverseB].into_iter().enumerate() {
                let control = ui.selectable_label(self.draft.mode == mode, mode.name());
                #[cfg(test)]
                {
                    self.modes[i] = Some(control.rect);
                }
                #[cfg(not(test))]
                let _ = i;
                if control.clicked() && self.draft.mode != mode {
                    self.draft.mode = mode;
                    edited = true;
                }
            }
        });
        ui.label(if self.draft.mode == Mode::Forward { tr("Query relative H") } else { tr("Query density") });
        let (query, oversized) = staged_text_edit(
            self.draft.query_mut(),
            |text| text.len() > lab::MAX_NUMBER_BYTES,
            |text| ui.add(TextEdit::singleline(text).desired_width(170.)),
        );
        edited |= query.changed();
        if oversized {
            refused = Some(Problem::QueryEditTooLong);
        }
        #[cfg(test)]
        {
            self.fields = [Some(source.rect), Some(reference.rect), Some(context.rect), Some(query.rect)];
        }
        if edited {
            self.invalidate();
            self.error = refused;
        }
        let calculate = ui.button(tr("Calculate tonal response"));
        #[cfg(test)]
        {
            self.buttons[2] = Some(calculate.rect);
        }
        if calculate.clicked() && refused.is_none() {
            self.calculate();
        }
        if let Some(e) = self.error {
            ui.colored_label(ui.visuals().error_fg_color, e.text());
        }
        let mut copy_rect: Option<Rect> = None;
        if let Some(report) = self.current_report() {
            ui.separator();
            ui.strong(tr("Local characteristic curve · calculated from exact supplied input"));
            ui.small(report.draft.origin.label());
            draw_curve(ui, report);
            match &report.result {
                ResultData::Forward(e) => {
                    let p = e.point;
                    ui.label(origin_text(e.origin));
                    if let Some(signal_a) = p.signal(Trace::A) {
                        ui.monospace(format!(
                            "{} {:.9e} · {} {:.9e}",
                            tr("Density A"),
                            p.density_a,
                            tr("Signal ratio A"),
                            signal_a
                        ));
                    }
                    if let (Some(b), Some(signal_b), Some(delta)) = (p.density_b, p.signal(Trace::B), p.delta_density())
                    {
                        ui.monospace(format!(
                            "{} {:.9e} · {} {:.9e}",
                            tr("Density B"),
                            b,
                            tr("Signal ratio B"),
                            signal_b
                        ));
                        ui.strong(format!("{} {:+.9e}", tr("Density change B − A"), delta));
                    }
                }
                ResultData::Inverse(ranges) => {
                    ui.label(format!("{}: {}", tr("Connected modeled solutions"), ranges.len()));
                    if ranges.is_empty() {
                        ui.small(tr("No crossing or plateau in these entered intervals. No conclusion outside the supplied range."));
                    } else {
                        for i in ranges {
                            ui.monospace(interval_text(i));
                        }
                    }
                }
            }
            ui.collapsing(tr("Source interval slopes · density per log₁₀ exposure"), |ui| {
                for (i, [left, right]) in report.curve.points().array_windows().enumerate() {
                    let Some(slope_a) = report.curve.interval_slope(i, Trace::A) else { continue };
                    ui.monospace(format!(
                        "[{:.6e}, {:.6e}] · A {:+.6e} · B {}",
                        left.at.exposure_ratio,
                        right.at.exposure_ratio,
                        slope_a,
                        option_text(report.curve.interval_slope(i, Trace::B))
                    )); // i18n: literal
                }
            });
            let copy = ui.button(tr("Copy tonal study receipt"));
            copy_rect = Some(copy.rect);
            if copy.clicked() {
                ui.ctx().copy_text(report.text());
            }
        } else {
            ui.small(tr("No current result. Complete the source rows, references and active query, then calculate."));
        }
        #[cfg(test)]
        {
            self.buttons[3] = copy_rect;
        }
        #[cfg(not(test))]
        let _ = copy_rect;
        ui.small(limit_notice());
    }
}
fn draw_curve(ui: &mut Ui, report: &Report) {
    let points = report.curve.points();
    let [first, .., last] = points else { return };
    let x0 = first.at.log10_ratio;
    let x1 = last.at.log10_ratio;
    let dmax = points.iter().fold(0.1f64, |m, p| m.max(p.density_a).max(p.density_b.unwrap_or(0.)));
    let a_color = Color32::from_rgb(75, 157, 217);
    let b_color = Color32::from_rgb(221, 155, 78);
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(a_color, tr("A · circular source knots"));
        if report.curve.paired() {
            ui.colored_label(b_color, tr("B · square source knots"));
        }
        ui.small(tr("Connecting segments are model only; chart colours are identifiers."));
    });
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(1., 640.), 150.), Sense::hover());
    if rect.width() < 20. {
        return;
    }
    let plot = rect.shrink(6.);
    let at = |x: f64, d: f64| {
        pos2(
            plot.left() + plot.width() * ((x - x0) / (x1 - x0)) as f32,
            plot.bottom() - plot.height() * (d / dmax) as f32,
        )
    };
    let axis = Stroke::new(1., ui.visuals().text_color());
    let painter = ui.painter();
    painter.line_segment([plot.left_top(), plot.left_bottom()], axis);
    painter.line_segment([plot.left_bottom(), plot.right_bottom()], axis);
    for (trace, color) in [(Trace::A, a_color), (Trace::B, b_color)] {
        for [left, right] in points.array_windows() {
            if let (Some(da), Some(db)) = (left.density(trace), right.density(trace)) {
                painter
                    .line_segment([at(left.at.log10_ratio, da), at(right.at.log10_ratio, db)], Stroke::new(1.5, color));
            }
        }
        for p in points {
            if let Some(d) = p.density(trace) {
                let pos = at(p.at.log10_ratio, d);
                if trace == Trace::A {
                    painter.circle_filled(pos, 3., color);
                } else {
                    painter.rect_filled(Rect::from_center_size(pos, vec2(5., 5.)), 0., color);
                }
            }
        }
    }
    let query_color = ui.visuals().text_color();
    match &report.result {
        ResultData::Forward(e) => {
            let x = e.point.at.log10_ratio;
            painter.line_segment([at(x, 0.), at(x, dmax)], Stroke::new(0.75, query_color));
        }
        ResultData::Inverse(ranges) => {
            // Empty result may be outside the plotted density range;
            // never draw a clipped query suggesting a source intersection.
            if report.query <= dmax {
                let d = report.query;
                painter.line_segment([at(x0, d), at(x1, d)], Stroke::new(0.75, query_color));
                for i in ranges {
                    let a = at(i.start.log10_ratio, d);
                    let b = at(i.end.log10_ratio, d);
                    painter.line_segment([a, b], Stroke::new(3., query_color));
                    painter.circle_stroke(a, 4., Stroke::new(1.5, query_color));
                    painter.circle_stroke(b, 4., Stroke::new(1.5, query_color));
                }
            }
        }
    }
    ui.small(format!("{} [{x0:.6}, {x1:.6}] · {} [0, {dmax:.6}]", tr("log₁₀(relative H)"), tr("Density")));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, OutputCommand, PointerButton, Pos2, RawInput};
    #[test]
    fn native_tonal_idle_panel_borrows_all_four_maximum_fields_and_keeps_frozen_receipt() {
        let mut p = CyanotypeCurvePanel::default();
        for i in 1..=lab::MAX_ROWS {
            let row = format!("{i} 0.1");
            p.draft.data.push_str(&row);
            p.draft.data.push_str(&" ".repeat(lab::MAX_TEXT_BYTES / lab::MAX_ROWS - row.len() - 1));
            p.draft.data.push('\n');
        }
        p.draft.exposure_reference = "𝄞".repeat(MAX_METADATA_CHARS);
        p.draft.density_context = "🌱".repeat(MAX_METADATA_CHARS);
        p.draft.forward_query = format!("{}1", " ".repeat(lab::MAX_NUMBER_BYTES - 1));
        assert_eq!(p.draft.data.len(), lab::MAX_TEXT_BYTES);
        assert_eq!(p.draft.exposure_reference.len(), MAX_METADATA_CHARS * 4);
        assert_eq!(p.draft.density_context.len(), MAX_METADATA_CHARS * 4);
        assert_eq!(p.draft.forward_query.len(), lab::MAX_NUMBER_BYTES);
        p.calculate();
        let first = p.current_report().unwrap().text();
        let pointers = |p: &CyanotypeCurvePanel| {
            [
                p.draft.data.as_ptr(),
                p.draft.exposure_reference.as_ptr(),
                p.draft.density_context.as_ptr(),
                p.draft.forward_query.as_ptr(),
            ]
        };
        let original = pointers(&p);
        let ctx = egui::Context::default();
        crate::look::install_fonts(&ctx);
        let passes = std::cell::Cell::new(0);
        ROLLBACK_TEXT_WORK.with(|work| work.set([0; 2]));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 1600.));
        for i in 0..4 {
            let mut out = ctx.run_ui(
                RawInput { screen_rect: Some(screen), time: Some(i as f64 / 60.), ..Default::default() },
                |ui| {
                    passes.set(passes.get() + 1);
                    p.show(ui);
                },
            );
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
            assert_eq!(pointers(&p), original);
            assert_eq!(p.current_report().unwrap().text(), first);
            assert!(p.error.is_none());
        }
        assert!(passes.get() >= 4);
        assert_eq!(ROLLBACK_TEXT_WORK.with(std::cell::Cell::get), [passes.get() * 4, 0]);
    }

    #[test]
    fn native_tonal_staged_text_preserves_former_native_edits_selection_history_and_whole_refusal() {
        use egui::{Id, ImeEvent, text::CCursorRange};

        #[derive(Debug, PartialEq)]
        struct Observed {
            rect: Rect,
            changed: bool,
            refused: bool,
            focused: bool,
            selection: Option<CCursorRange>,
            commands: Vec<OutputCommand>,
            shapes: Vec<egui::epaint::ClippedShape>,
        }
        struct Editor {
            ctx: egui::Context,
            text: String,
            time: f64,
        }
        impl Editor {
            fn new() -> Self {
                let ctx = egui::Context::default();
                crate::look::install_fonts(&ctx);
                Self { ctx, text: "éλ".to_owned(), time: 0. }
            }
            fn frame(&mut self, former: bool, multiline: bool, characters: bool, events: Vec<Event>) -> Observed {
                self.time += 1. / 60.;
                let id = Id::unique("tonal-text-admission-native");
                let limit = |value: &str| {
                    if characters { value.chars().count() > 8 } else { value.len() > 16 }
                };
                let mut observed = None;
                let mut out = self.ctx.run_ui(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 400.))),
                        time: Some(self.time),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let mut widget = |text: &mut dyn egui::TextBuffer| {
                            let control = if multiline {
                                TextEdit::multiline(text).desired_rows(3)
                            } else {
                                TextEdit::singleline(text)
                            };
                            ui.add(control.id(id).desired_width(300.))
                        };
                        let (response, refused) = if former {
                            // Literal eager rollback behavior from the old
                            // panel, before the new staged Cow helper.
                            let old = self.text.clone();
                            let response = widget(&mut self.text);
                            let refused = response.changed() && limit(&self.text);
                            if refused {
                                self.text = old;
                            }
                            (response, refused)
                        } else {
                            staged_text_edit(&mut self.text, limit, widget)
                        };
                        observed = Some((response.rect, response.changed(), refused, response.has_focus()));
                    },
                );
                out.textures_delta.clear();
                let (rect, changed, refused, focused) = observed.unwrap();
                Observed {
                    rect,
                    changed,
                    refused,
                    focused,
                    selection: TextEdit::load_state(&self.ctx, id).and_then(|s| s.cursor.char_range()),
                    commands: out.platform_output.commands,
                    shapes: out.shapes,
                }
            }
        }
        let key = |key: Key, modifiers: Modifiers| {
            [true, false].map(|pressed| Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers })
        };
        let command = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        let select = || key(Key::A, command).to_vec();
        for (multiline, characters) in [(true, false), (false, false), (false, true)] {
            let mut old = Editor::new();
            let mut new = Editor::new();
            let mut pair = |events: Vec<Event>| {
                let a = old.frame(true, multiline, characters, events.clone());
                let b = new.frame(false, multiline, characters, events);
                assert_eq!(a, b);
                assert_eq!(old.text, new.text);
                (b.rect, b.changed, b.refused, b.focused, new.text.clone())
            };
            let (rect, _, _, _, _) = pair(vec![]);
            let pos = rect.center();
            for pressed in [true, false] {
                pair(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
                ]);
            }
            assert!(pair(vec![]).3);

            let mut events = select();
            events.push(Event::Paste("é".repeat(8)));
            let (_, changed, refused, _, exact) = pair(events);
            assert!(changed && !refused);
            assert_eq!(exact, "é".repeat(8));
            let mut events = select();
            events.push(Event::Paste("é".repeat(9)));
            let (_, changed, refused, _, retained) = pair(events);
            assert!(changed && refused);
            assert_eq!(retained, exact);

            let mut events = select();
            events.push(Event::Paste("漢a".to_owned()));
            assert_eq!(pair(events).4, "漢a");
            pair(vec![Event::Text("λ".to_owned())]);
            pair(key(Key::Backspace, Modifiers::NONE).to_vec());
            pair(vec![Event::Ime(ImeEvent::Preedit { text: "字".to_owned(), active_range_chars: Some(0..1) })]);
            pair(vec![Event::Ime(ImeEvent::Commit("字".to_owned()))]);
            pair(vec![Event::Ime(ImeEvent::Preedit { text: "語".to_owned(), active_range_chars: None })]);
            pair(vec![Event::Ime(ImeEvent::Preedit { text: String::new(), active_range_chars: None })]);
            pair(key(Key::Z, command).to_vec());
            pair(key(Key::Y, command).to_vec());
            let mut events = select();
            events.push(Event::Copy);
            pair(events);
            pair(vec![Event::Cut]);
            pair(vec![Event::Paste("Aζ".to_owned())]);
        }
    }

    #[test]
    fn metadata_and_paired_context_are_explicit() {
        let mut p = CyanotypeCurvePanel::default();
        p.draft.data = "1 0.1\n10 0.2".to_owned();
        p.calculate();
        assert_eq!(p.error, Some(Problem::ExposureReference));
        p.draft.exposure_reference = "Declared H reference".to_owned();
        p.calculate();
        assert_eq!(p.error, Some(Problem::DensityContext));
        p.draft.density_context = "Declared single channel and reference".to_owned();
        p.draft.forward_query = "10".to_owned();
        p.calculate();
        let Some(Report { result: ResultData::Forward(e), .. }) = p.current_report() else {
            panic!("missing local report")
        };
        assert_eq!(e.origin, lab::Origin::EnteredKnot);
        assert_eq!(e.point.density_b, None);
        p.draft.mode = Mode::InverseB;
        p.draft.inverse_query = "0.2".to_owned();
        p.calculate();
        assert_eq!(p.error, Some(Problem::Curve(lab::Error::NoSecondTrace)));
        assert!(p.current_report().is_none());
    }
    #[test]
    fn native_tonal_source_queries_receipt_custody_reversal_and_refusal() {
        let mut p = CyanotypeCurvePanel::default();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 1700.));
        let mut time = 0.;
        let mut frame = |p: &mut CyanotypeCurvePanel, events: Vec<Event>| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
            out
        };
        let at = |p: &mut CyanotypeCurvePanel,
                  r: Rect,
                  frame: &mut dyn FnMut(&mut CyanotypeCurvePanel, Vec<Event>) -> egui::FullOutput| {
            let pos = r.center();
            assert!(screen.contains(pos));
            let pointer = |pressed| {
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
                ]
            };
            frame(p, pointer(true));
            let out = frame(p, pointer(false));
            frame(p, vec![]);
            out
        };
        let button =
            |p: &mut CyanotypeCurvePanel,
             i: usize,
             frame: &mut dyn FnMut(&mut CyanotypeCurvePanel, Vec<Event>) -> egui::FullOutput| {
                frame(p, vec![]);
                let r = p.buttons[i].unwrap();
                at(p, r, frame)
            };
        let edit =
            |p: &mut CyanotypeCurvePanel,
             i: usize,
             value: &str,
             frame: &mut dyn FnMut(&mut CyanotypeCurvePanel, Vec<Event>) -> egui::FullOutput| {
                frame(p, vec![]);
                let r = p.fields[i].unwrap();
                at(p, r, frame);
                let mods = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
                frame(
                    p,
                    vec![
                        Event::Key {
                            key: Key::A,
                            physical_key: Some(Key::A),
                            pressed: true,
                            repeat: false,
                            modifiers: mods,
                        },
                        Event::Key {
                            key: Key::A,
                            physical_key: Some(Key::A),
                            pressed: false,
                            repeat: false,
                            modifiers: mods,
                        },
                        Event::Paste(value.to_owned()),
                    ],
                );
            };
        frame(&mut p, vec![]);
        assert!(p.draft.data.is_empty());
        button(&mut p, 2, &mut frame);
        assert_eq!(p.error, Some(Problem::Curve(lab::Error::RowCount)));
        button(&mut p, 0, &mut frame);
        assert!(p.current_report().is_none());
        button(&mut p, 2, &mut frame);
        let first = p.current_report().unwrap().clone();
        let ResultData::Forward(e) = &first.result else { panic!("forward result") };
        assert_eq!(e.point.density_a, 0.8);
        assert_eq!(e.origin, lab::Origin::EnteredKnot);
        let copy = button(&mut p, 3, &mut frame);
        assert!(
            copy.platform_output.commands.iter().any(|c| matches!(c, OutputCommand::CopyText(t) if t == &first.text()))
        );
        edit(&mut p, 3, "3.1622776601683795", &mut frame);
        assert_eq!(p.draft.forward_query, "3.1622776601683795");
        assert!(p.current_report().is_none() && p.buttons[3].is_none());
        button(&mut p, 2, &mut frame);
        let Some(Report { result: ResultData::Forward(e), .. }) = p.current_report() else {
            panic!("missing local report")
        };
        assert_eq!(e.origin, lab::Origin::Interpolated);
        assert!((e.point.density_a - 1.1).abs() < 1e-12);
        assert!((e.point.delta_density().unwrap() + 0.21).abs() < 1e-12);
        let r = p.modes[1].unwrap();
        at(&mut p, r, &mut frame);
        assert!(p.current_report().is_none());
        button(&mut p, 2, &mut frame);
        let Some(Report { result: ResultData::Inverse(v), .. }) = p.current_report() else { panic!("inverse result") };
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].start.exposure_ratio, v[0].end.exposure_ratio), (10., 100.));
        edit(&mut p, 3, "1", &mut frame);
        button(&mut p, 2, &mut frame);
        let Some(Report { result: ResultData::Inverse(v), .. }) = p.current_report() else { panic!("two crossings") };
        assert_eq!(v.len(), 2);
        edit(&mut p, 0, "1 0.1\n2 1e-999", &mut frame);
        assert_eq!(p.draft.data, "1 0.1\n2 1e-999");
        button(&mut p, 2, &mut frame);
        assert_eq!(p.error, Some(Problem::Curve(lab::Error::Number(2))));
        assert!(p.current_report().is_none());
        assert_eq!(p.draft.origin, Origin::SyntheticDerived);
        button(&mut p, 1, &mut frame);
        assert_eq!(p.draft, Draft::default());
        assert!(p.current_report().is_none());
        edit(&mut p, 0, "1 0.1\n10 0.2", &mut frame);
        edit(&mut p, 1, "Entered H reference", &mut frame);
        edit(&mut p, 2, "Entered channel/reference", &mut frame);
        edit(&mut p, 3, "10", &mut frame);
        button(&mut p, 2, &mut frame);
        let r = p.current_report().unwrap();
        assert_eq!(r.draft.origin, Origin::Entered);
        assert!(matches!(&r.result, ResultData::Forward(e) if e.point.density_b.is_none()));
        let source = p.draft.data.clone();
        edit(&mut p, 0, &" ".repeat(lab::MAX_TEXT_BYTES + 1), &mut frame);
        assert_eq!(p.draft.data, source);
        assert_eq!(p.error, Some(Problem::SourceEditTooLong));
        assert!(p.current_report().is_none() && p.buttons[3].is_none());
        button(&mut p, 2, &mut frame);
        assert!(p.current_report().is_some());
        edit(&mut p, 1, "Changed H reference", &mut frame);
        assert!(p.current_report().is_none() && p.buttons[3].is_none());
    }
}
