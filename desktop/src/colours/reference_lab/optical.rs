//! Non-destructive original optical studies. Every plate paints exact
//! opaque sRGB code swatches. The model never changes the brush,
//! document, palette, profile, blend mode or any pixel on the canvas.
use super::{label, tile};
use crate::colours::{of_hex, srgb};
use egui::{Rect, Sense, Ui, pos2, vec2};
#[cfg(test)]
use menrva_core::optical_study::{AreaAverage, Counts, PlaneOrder};
use menrva_core::{
    optical_study::{self as optics, Cell, Fraction, Pattern, Scale},
    tr,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Study {
    #[default]
    Context,
    Spatial,
    Planes,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Comparison {
    #[default]
    Distance,
    Arrangement,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Pinned,
    Current,
    Second,
    Canvas,
    Black,
    White,
    Gray,
}
impl Source {
    const ALL: [Self; 7] =
        [Self::Pinned, Self::Current, Self::Second, Self::Canvas, Self::Black, Self::White, Self::Gray];
    fn name(self) -> &'static str {
        match self {
            Self::Pinned => tr("Pinned"),
            Self::Current => tr("Current"),
            Self::Second => tr("Secondary"),
            Self::Canvas => tr("Canvas RGB"),
            Self::Black => tr("Black"),
            Self::White => tr("White"),
            Self::Gray => tr("Mid gray"),
        }
    }
    fn rgb(self, i: Inputs) -> Option<u32> {
        match self {
            Self::Pinned => Some(i.target),
            Self::Current => Some(i.current),
            Self::Second => i.secondary,
            Self::Canvas => i.canvas.map(|(c, _)| c),
            Self::Black => Some(0),
            Self::White => Some(0xffffff),
            Self::Gray => Some(0x808080),
        }
    }
}
#[derive(Clone, Copy)]
struct Inputs {
    target: u32,
    current: u32,
    canvas: Option<(u32, bool)>,
    secondary: Option<u32>,
}

#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Report {
    Context {
        target: u32,
        a: u32,
        b: u32,
        pattern: Pattern,
        fraction: Fraction,
        comparison: Comparison,
        left: Counts,
        right: Counts,
    },
    Spatial {
        target: u32,
        pattern: Pattern,
        scale: Scale,
        average: AreaAverage,
    },
    Planes {
        target: u32,
        result: PlaneOrder,
    },
}
#[cfg(test)]
#[derive(Default)]
pub(super) struct Hits {
    pub pin: Option<Rect>,
    pub spatial: Option<Rect>,
    pub planes: Option<Rect>,
    pub context: Option<Rect>,
    pub quarter: Option<Rect>,
    pub dots: Option<Rect>,
    pub coarse: Option<Rect>,
    pub arrangement: Option<Rect>,
    pub brush_pair: Option<Rect>,
    pub canvas_pair: Option<Rect>,
    pub neutral_pair: Option<Rect>,
    pub alpha_a_quarter: Option<Rect>,
    pub plates: Option<[Rect; 2]>,
}

pub(super) struct OpticalState {
    study: Study,
    target: Option<u32>,
    a: Source,
    b: Source,
    backing: Source,
    fraction: Fraction,
    pattern: Pattern,
    scale: Scale,
    comparison: Comparison,
    alpha_a: u8,
    alpha_b: u8,
    #[cfg(test)]
    pub(super) hits: Hits,
    #[cfg(test)]
    pub(super) last: Option<Report>,
}
impl Default for OpticalState {
    fn default() -> Self {
        Self {
            study: Study::Context,
            target: None,
            a: Source::Black,
            b: Source::White,
            backing: Source::White,
            fraction: Fraction::Half,
            pattern: Pattern::Checker,
            scale: Scale::Fine,
            comparison: Comparison::Distance,
            alpha_a: 50,
            alpha_b: 50,
            #[cfg(test)]
            hits: Hits::default(),
            #[cfg(test)]
            last: None,
        }
    }
}
fn name(p: Pattern) -> &'static str {
    match p {
        Pattern::Stripes => tr("Stripes"),
        Pattern::Checker => tr("Checker"),
        Pattern::Dots => tr("Dots"),
    }
}
fn scale_name(s: Scale) -> &'static str {
    match s {
        Scale::Fine => tr("Fine"),
        Scale::Medium => tr("Medium"),
        Scale::Coarse => tr("Coarse"),
    }
}
fn source(ui: &mut Ui, salt: &'static str, value: &mut Source, i: Inputs) {
    egui::ComboBox::from_id_salt(salt).width(76.0).selected_text(value.name()).show_ui(ui, |ui| {
        for s in Source::ALL {
            let response = ui.add_enabled_ui(s.rgb(i).is_some(), |ui| ui.selectable_label(*value == s, s.name())).inner;
            if response.clicked() {
                *value = s;
            }
        }
    });
}
fn field_rgb(c: Cell, target: u32, a: u32, b: u32) -> u32 {
    match c {
        Cell::A => a,
        Cell::B => b,
        Cell::Target => target,
        Cell::NeutralGap => 0x808080,
    }
}
/// Equal-size native egui rectangles use the exact plate's cell colors.
/// Adjacent equal-color cells are merged only into geometric runs, not
/// interpolated, alpha-blended or replaced by an average texture.
fn paint_cells(ui: &Ui, r: Rect, cells: &[Cell; optics::CELLS], target: u32, a: u32, b: u32) {
    let step = r.size() / optics::SIDE as f32;
    for (y, row) in cells.chunks_exact(optics::SIDE).enumerate() {
        let mut x = 0;
        while let Some(&cell) = row.get(x) {
            let rgb = field_rgb(cell, target, a, b);
            let mut end = x + 1;
            while row.get(end).is_some_and(|&next| field_rgb(next, target, a, b) == rgb) {
                end += 1;
            }
            let a = pos2(r.left() + step.x * x as f32, r.top() + step.y * y as f32);
            let b = pos2(
                if end == optics::SIDE { r.right() } else { r.left() + step.x * end as f32 },
                if y + 1 == optics::SIDE { r.bottom() } else { r.top() + step.y * (y + 1) as f32 },
            );
            ui.painter().rect_filled(Rect::from_min_max(a, b), 0, srgb(of_hex(rgb)));
            x = end;
        }
    }
}
fn two_plates(ui: &mut Ui) -> [Rect; 2] {
    let total = ui.available_width().max(1.).min(420.);
    let gap = 4.0_f32.min(total * 0.1);
    let side = (total - gap) * 0.5;
    let (r, _) = ui.allocate_exact_size(vec2(total, side), Sense::hover());
    [
        Rect::from_min_size(r.min, vec2(side, side)),
        Rect::from_min_size(pos2(r.right() - side, r.top()), vec2(side, side)),
    ]
}
fn color_pair(ui: &mut Ui, a: u32, b: u32, first: &str, second: &str) {
    // Separate column allocations avoid a narrow popup's default
    // horizontal widget spacing clipping the second swatch.
    let full = ui.available_width().min(420.).max(1.);
    let gap = 4.0_f32.min(full * 0.1);
    let w = (full - gap) / 2.;
    let (r, _) = ui.allocate_exact_size(vec2(full, 32.), Sense::hover());
    let a_rect = Rect::from_min_size(r.min, vec2(w, 32.));
    let b_rect = Rect::from_min_size(pos2(r.right() - w, r.top()), vec2(w, 32.));
    ui.painter().rect_filled(a_rect, 2, srgb(of_hex(a)));
    ui.painter().rect_filled(b_rect, 2, srgb(of_hex(b)));
    label(ui, format!("{first} #{a:06X} · {second} #{b:06X}"));
}
impl OpticalState {
    pub(super) fn show(&mut self, ui: &mut Ui, current: u32, canvas: Option<(u32, bool)>, secondary: Option<u32>) {
        #[cfg(test)]
        {
            self.hits = Hits::default();
            self.last = None;
        }
        let mut target = *self.target.get_or_insert(current);
        ui.horizontal_wrapped(|ui| {
            for (study, n) in
                [(Study::Context, tr("Context")), (Study::Spatial, tr("Spatial mix")), (Study::Planes, tr("Planes"))]
            {
                let response = ui.selectable_label(self.study == study, n);
                #[cfg(test)]
                match study {
                    Study::Context => self.hits.context = Some(response.rect),
                    Study::Spatial => self.hits.spatial = Some(response.rect),
                    Study::Planes => self.hits.planes = Some(response.rect),
                }
                if response.clicked() {
                    self.study = study;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            let response = ui.button(tr("Pin current"));
            #[cfg(test)]
            {
                self.hits.pin = Some(response.rect);
            }
            if response.clicked() {
                self.target = Some(current);
                target = current;
            }
            tile(ui, vec2(24., 20.), Some(target), false);
            label(ui, format!("{} #{target:06X}", tr("Pinned")));
        });
        let inputs = Inputs { target, current, canvas, secondary };
        ui.horizontal_wrapped(|ui| {
            label(ui, "A");
            source(ui, "optics-a", &mut self.a, inputs);
            label(ui, "B");
            source(ui, "optics-b", &mut self.b, inputs);
        });
        self.quick_pair(ui, inputs);
        let (Some(a), Some(b)) = (self.a.rgb(inputs), self.b.rgb(inputs)) else {
            label(ui, tr("Selected source is unavailable. Choose an explicit study color."));
            return;
        };
        if matches!(self.a, Source::Canvas) || matches!(self.b, Source::Canvas) {
            if canvas.is_some_and(|(_, visible)| !visible) {
                label(ui, tr("Stored canvas background is hidden; study only."));
            }
        }
        color_pair(ui, a, b, "A", "B");
        match self.study {
            Study::Context => self.context(ui, target, a, b),
            Study::Spatial => self.spatial(ui, target, a, b),
            Study::Planes => self.planes(ui, inputs, a, b),
        }
        label(ui, tr("RGB code study assumes sRGB; canvas ICC profiles can interpret the stored numbers differently."));
        label(
            ui,
            tr("Nominal geometry and light math, not measured perception, a calibrated screen, or a pigment recipe."),
        );
    }
    fn quick_pair(&mut self, ui: &mut Ui, i: Inputs) {
        ui.horizontal_wrapped(|ui| {
            let r =
                ui.button(tr("Black/white")).on_hover_text(tr("Use fixed black and white as the two study colors."));
            #[cfg(test)]
            {
                self.hits.neutral_pair = Some(r.rect);
            }
            if r.clicked() {
                self.a = Source::Black;
                self.b = Source::White;
            }
            let r = ui
                .add_enabled(i.secondary.is_some(), egui::Button::new(tr("Brush pair")))
                .on_hover_text(tr("Study the actual current and secondary stored RGB codes."));
            #[cfg(test)]
            {
                self.hits.brush_pair = Some(r.rect);
            }
            if r.clicked() {
                self.a = Source::Current;
                self.b = Source::Second;
            }
            let r = ui
                .add_enabled(i.canvas.is_some(), egui::Button::new(tr("Pin/canvas")))
                .on_hover_text(tr("Study the pinned target and the stored canvas background RGB code."));
            #[cfg(test)]
            {
                self.hits.canvas_pair = Some(r.rect);
            }
            if r.clicked() {
                self.a = Source::Pinned;
                self.b = Source::Canvas;
            }
        });
    }
    fn pattern_fraction(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for pattern in Pattern::ALL {
                let r = ui.selectable_label(self.pattern == pattern, name(pattern));
                #[cfg(test)]
                if pattern == Pattern::Dots {
                    self.hits.dots = Some(r.rect);
                }
                if r.clicked() {
                    self.pattern = pattern;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for f in Fraction::ALL {
                let r = ui.selectable_label(self.fraction == f, format!("{}%", f.percent()));
                #[cfg(test)]
                if f == Fraction::Quarter {
                    self.hits.quarter = Some(r.rect);
                }
                if r.clicked() {
                    self.fraction = f;
                }
            }
        });
    }
    fn context(&mut self, ui: &mut Ui, target: u32, a: u32, b: u32) {
        ui.horizontal_wrapped(|ui| {
            if ui.selectable_label(self.comparison == Comparison::Distance, tr("Contact / gap")).clicked() {
                self.comparison = Comparison::Distance;
            }
            let r = ui.selectable_label(self.comparison == Comparison::Arrangement, tr("Arrangement"));
            #[cfg(test)]
            {
                self.hits.arrangement = Some(r.rect);
            }
            if r.clicked() {
                self.comparison = Comparison::Arrangement;
            }
        });
        self.pattern_fraction(ui);
        let other = if self.comparison == Comparison::Distance { self.pattern } else { self.pattern.next() };
        let remote = self.comparison == Comparison::Distance;
        let left = optics::context_cells(self.pattern, self.fraction, false);
        let right = optics::context_cells(other, self.fraction, remote);
        let plates = two_plates(ui);
        let [left_rect, right_rect] = plates;
        paint_cells(ui, left_rect, &left, target, a, b);
        paint_cells(ui, right_rect, &right, target, a, b);
        let (l, r) = (optics::counts(&left), optics::counts(&right));
        #[cfg(test)]
        {
            self.hits.plates = Some(plates);
            self.last = Some(Report::Context {
                target,
                a,
                b,
                pattern: self.pattern,
                fraction: self.fraction,
                comparison: self.comparison,
                left: l,
                right: r,
            });
        }
        label(
            ui,
            format!(
                "{}: {} · {}: {}",
                tr("Left"),
                name(self.pattern),
                tr("Right"),
                if remote { tr("Same pattern, neutral gap") } else { name(other) }
            ),
        );
        label(ui, format!("{} A/B: {}/{} · {} A/B: {}/{}", tr("Left"), l.a, l.b, tr("Right"), r.a, r.b));
        label(
            ui,
            format!(
                "{}: {}% · {} {} × {} {}",
                tr("A share of colored field"),
                self.fraction.percent(),
                tr("Same target"),
                4,
                4,
                tr("cells")
            ),
        );
        if remote {
            label(
                ui,
                tr(
                    "The gap replaces 48 neighboring cells with #808080, changing distance and colored area while preserving the A/B fraction and pinned center.",
                ),
            );
        } else {
            label(ui, tr("Equal color proportions and identical target; only the surrounding arrangement changes."));
        }
        label(ui, tr("Look at the identical centers, then compare. No algorithm predicts the illusion."));
    }
    fn spatial(&mut self, ui: &mut Ui, target: u32, a: u32, b: u32) {
        self.pattern_fraction(ui);
        ui.horizontal_wrapped(|ui| {
            for scale in Scale::ALL {
                let r = ui.selectable_label(self.scale == scale, scale_name(scale));
                #[cfg(test)]
                if scale == Scale::Coarse {
                    self.hits.coarse = Some(r.rect);
                }
                if r.clicked() {
                    self.scale = scale;
                }
            }
        });
        let Some(average) = optics::area_average(a, b, self.fraction) else {
            return;
        };
        let cells = optics::spatial_cells(self.pattern, self.scale, self.fraction);
        let n = optics::counts(&cells);
        let w = ui.available_width().min(180.).max(1.);
        let (r, _) = ui.allocate_exact_size(vec2(w, w), Sense::hover());
        paint_cells(ui, r, &cells, target, a, b);
        #[cfg(test)]
        {
            self.last = Some(Report::Spatial { target, pattern: self.pattern, scale: self.scale, average });
        }
        label(ui, format!("{}: {}/{} A · {}/{} B", tr("Equal-area cells"), n.a, optics::CELLS, n.b, optics::CELLS));
        color_pair(ui, average.mean.encoded, average.mean.linear, tr("Encoded average"), tr("Linear-light average"));
        label(
            ui,
            tr(
                "The two mean color codes depend on area, not pattern or scale. Look from a distance to study the spatial field; perceived fusion is not predicted.",
            ),
        );
    }
    fn planes(&mut self, ui: &mut Ui, i: Inputs, a: u32, b: u32) {
        ui.horizontal_wrapped(|ui| {
            label(ui, tr("Opaque backing"));
            source(ui, "optics-backing", &mut self.backing, i);
        });
        let Some(back) = self.backing.rgb(i) else {
            label(ui, tr("Selected backing unavailable."));
            return;
        };
        if self.backing == Source::Canvas && i.canvas.is_some_and(|(_, visible)| !visible) {
            label(ui, tr("Stored canvas background is hidden; study only."));
        }
        ui.horizontal_wrapped(|ui| {
            tile(ui, vec2(30., 24.), Some(back), false);
            label(ui, format!("{} #{back:06X}", tr("Backing")));
        });
        label(ui, format!("A {} {}%", tr("opacity"), self.alpha_a));
        ui.horizontal_wrapped(|ui| {
            for n in [0, 25, 50, 75, 100] {
                let r = ui.selectable_label(self.alpha_a == n, format!("{n}%"));
                #[cfg(test)]
                if n == 25 {
                    self.hits.alpha_a_quarter = Some(r.rect);
                }
                if r.clicked() {
                    self.alpha_a = n;
                }
            }
        });
        ui.add(egui::Slider::new(&mut self.alpha_a, 0..=100).show_value(false));
        label(ui, format!("B {} {}%", tr("opacity"), self.alpha_b));
        ui.add(egui::Slider::new(&mut self.alpha_b, 0..=100).show_value(false));
        let Some(order) = optics::plane_order(a, b, back, self.alpha_a, self.alpha_b) else {
            return;
        };
        #[cfg(test)]
        {
            self.last = Some(Report::Planes { target: i.target, result: order });
        }
        label(ui, tr("Encoded RGB · A on top / B on top"));
        color_pair(ui, order.a_over_b.encoded, order.b_over_a.encoded, "A > B", "B > A");
        label(ui, tr("Linear light · A on top / B on top"));
        color_pair(ui, order.a_over_b.linear, order.b_over_a.linear, "A > B", "B > A");
        label(
            ui,
            tr(
                "Both have an opaque backing; final alpha is 100%. Two true source-over operations, rounded only at the final color code.",
            ),
        );
    }
}
