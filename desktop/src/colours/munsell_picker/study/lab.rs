//! Original controlled display studies. Context fields show unmodified
//! sRGB colors; CAM16 predicts appearance under shared hypothetical
//! conditions, not the spatial induction of those context fields.
use egui::{Id, Rect, Ui, pos2, vec2};
use menrva_core::{
    NativeAtlasStudyReference,
    munsell::{MunsellChip, Reference, SourceMetrics, chips, notation, reference_indices},
    tr,
    viewing_conditions::{
        Appearance, Surround, ViewingConditions, appearance, compact_correlate, display_adopted_white_xyz,
    },
};

use super::{MunsellPicker, control, current_receipt, label, line, row};
use crate::colours::{of_hex, srgb};
use crate::look::Weight;

mod circles;
mod memory;
mod plate_grid;
mod weave;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Centers {
    #[default]
    Candidate,
    Pair,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Fields {
    #[default]
    Split,
    Common,
    Neutral,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Side {
    #[default]
    A,
    B,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum CenterSize {
    Small,
    #[default]
    Medium,
    Large,
}
impl CenterSize {
    fn ratio(self) -> f32 {
        match self {
            Self::Small => 0.25,
            Self::Medium => 0.44,
            Self::Large => 0.65,
        }
    }
}
#[derive(Clone, Copy)]
struct ContextField {
    center: u32,
    ground: usize,
}

#[derive(Default)]
pub(super) struct ContextState {
    a: Option<usize>,
    b: Option<usize>,
    centers: Centers,
    fields: Fields,
    side: Side,
    size: CenterSize,
    steps: Option<(usize, [Option<usize>; 6])>,
    weave: weave::State,
    memory: memory::State,
    #[cfg(test)]
    hits: ContextHits,
}
#[cfg(test)]
#[derive(Default)]
struct ContextHits {
    pair: Option<Rect>,
    common: Option<Rect>,
    neutral: Option<Rect>,
    assign_a: Option<Rect>,
    circles: Option<circles::Pair>,
}

fn admitted(index: usize) -> bool {
    chips().get(index).is_some_and(|c| c.in_gamut)
}
fn neutral_index(value: u8) -> Option<usize> {
    static NEUTRALS: std::sync::OnceLock<[Option<usize>; 11]> = std::sync::OnceLock::new();
    if !value.is_multiple_of(10) {
        return None;
    }
    NEUTRALS
        .get_or_init(|| {
            let mut table = [None; 11];
            for (i, c) in chips().iter().enumerate() {
                if c.hue.is_none()
                    && c.in_gamut
                    && c.value_tenths % 10 == 0
                    && let Some(slot) = table.get_mut(usize::from(c.value_tenths / 10))
                {
                    *slot = Some(i);
                }
            }
            table
        })
        .get(usize::from(value / 10))
        .copied()
        .flatten()
}

impl ContextState {
    fn ensure(&mut self) {
        if self.a.is_none() {
            self.a = neutral_index(30);
        }
        if self.b.is_none() {
            self.b = neutral_index(80);
        }
    }
    fn selected(&self) -> Option<usize> {
        match self.side {
            Side::A => self.a,
            Side::B => self.b,
        }
    }
    fn assign(&mut self, id: usize) -> bool {
        if !admitted(id) {
            return false;
        }
        match self.side {
            Side::A => self.a = Some(id),
            Side::B => self.b = Some(id),
        }
        true
    }
    fn reset_grounds(&mut self) {
        self.a = None;
        self.b = None;
        self.ensure();
    }
    fn swap(&mut self) {
        std::mem::swap(&mut self.a, &mut self.b);
    }
    fn samples(&self, current: u32, candidate: u32) -> Option<[ContextField; 2]> {
        let (a, b) = match self.fields {
            Fields::Split => (self.a?, self.b?),
            Fields::Common => (self.a?, self.a?),
            Fields::Neutral => {
                let mid = neutral_index(50)?;
                (mid, mid)
            }
        };
        let left = if self.centers == Centers::Candidate { candidate } else { current };
        Some([ContextField { center: left, ground: a }, ContextField { center: candidate, ground: b }])
    }
    fn neighbors(&mut self, index: usize) -> [Option<usize>; 6] {
        if let Some((i, steps)) = self.steps
            && i == index
        {
            return steps;
        }
        let ordered = |kind: Reference, higher: bool| -> Option<usize> {
            let chip = chips().get(index)?;
            let refs = reference_indices(index, kind);
            let v = |i: usize| -> Option<u8> {
                let sample = chips().get(i)?;
                Some(match kind {
                    Reference::Value => sample.value_tenths,
                    Reference::Chroma => sample.chroma,
                    _ => return None,
                })
            };
            let base = match kind {
                Reference::Value => chip.value_tenths,
                Reference::Chroma => chip.chroma,
                _ => return None,
            };
            refs.into_iter()
                .filter(|&i| admitted(i))
                .filter_map(|i| {
                    let next = v(i)?;
                    ((higher && next > base) || (!higher && next < base)).then_some((i, next.abs_diff(base)))
                })
                .min_by_key(|&(i, distance)| (distance, i))
                .map(|(i, _)| i)
        };
        let adjacent = |kind| reference_indices(index, kind).into_iter().find(|&i| admitted(i));
        let steps = [
            ordered(Reference::Value, false),
            ordered(Reference::Value, true),
            ordered(Reference::Chroma, false),
            ordered(Reference::Chroma, true),
            adjacent(Reference::AdjacentHueLower),
            adjacent(Reference::AdjacentHueHigher),
        ];
        self.steps = Some((index, steps));
        steps
    }
}

#[derive(Default)]
pub(super) struct AppearanceState {
    conditions: ViewingConditions,
    cache: Option<(u32, u32, ViewingConditions, [Option<Appearance>; 2])>,
    #[cfg(test)]
    dark_rect: Option<Rect>,
    #[cfg(test)]
    condition_ids: [Option<Id>; 2],
    #[cfg(test)]
    appearance_copy_rect: Option<Rect>,
    #[cfg(test)]
    source_copy_rect: Option<Rect>,
}
// Keep the original source coordinates as provenance. Add a separate
// sample xy rather than silently replacing the source columns at black.
fn source_data_tsv(chip: &MunsellChip, m: SourceMetrics) -> String {
    let [x, y] = m.illuminant_c_xy;
    let [dx, dy, dz] = m.d65_xyz;
    let [l, a, b] = m.d65_lab;
    let raw = m.raw_y_percent_mgo.map_or_else(|| "n/a".to_owned(), |v| v.to_string());
    let [sx, sy] = m
        .illuminant_c_sample_xy()
        .map_or_else(|| ["undefined (black)".to_owned(), "undefined (black)".to_owned()], |v| v.map(|n| n.to_string()));
    let source_basis = if m.raw_y_percent_mgo.is_some() {
        "renotation sample" // i18n: literal — canonical scientific TSV value.
    } else {
        "ideal neutral reference white" // i18n: literal — canonical scientific TSV value.
    };
    format!(
        "Munsell\tC source x\tC source y\tMgO Y percent\tNormalized Y percent\tD65 X (Yw=100)\tD65 Y\tD65 Z\tD65 L*\tD65 a*\tD65 b*\tC sample x\tC sample y\tC source basis\n{}\t{x}\t{y}\t{raw}\t{}\t{dx}\t{dy}\t{dz}\t{l}\t{a}\t{b}\t{sx}\t{sy}\t{source_basis}\n", // i18n: literal — canonical scientific TSV headings/values.
        notation(chip),
        m.normalized_y_percent
    )
}
fn appearance_receipt(
    index: usize,
    chip: &MunsellChip,
    current: u32,
    managed: Option<&NativeAtlasStudyReference>,
    conditions: ViewingConditions,
    a: Appearance,
    b: Appearance,
) -> String {
    let source = managed.map_or_else(
        || {
            format!(
                "Encoded current RGB: #{current:06X}\nNominal sRGB reference: #{current:06X}\nCurrent input basis: encoded numbers as sRGB, no canvas ICC conversion.", // i18n: literal — canonical receipt.
            )
        },
        current_receipt,
    );
    let [x, y, z] = display_adopted_white_xyz();
    let surround = match conditions.surround {
        Surround::Average => "Average", // i18n: literal — canonical condition identity.
        Surround::Dim => "Dim",         // i18n: literal — canonical condition identity.
        Surround::Dark => "Dark",       // i18n: literal — canonical condition identity.
    };
    let status = if chip.in_gamut {
        "nominal sRGB" // i18n: literal — canonical receipt.
    } else {
        "clipped preview RGB" // i18n: literal — canonical receipt.
    };
    let mut receipt = format!(
        "CAM16 display-code comparison (hypothetical)\n{source}\nModel adopted white: sRGB D65\nModel adopted white XYZ (nominal Yw=100): {x} {y} {z}\nAdapting LA (cd/m²): {}\nBackground Yb (Yw=100): {}\nSurround: {surround}\nDiscount illuminant: {}\nCandidate atlas notation: {}\nCandidate CAM16 input sRGB: #{:06X}\nCandidate input status: {status}\nOperates on quantized sRGB codes, not ICC PCS XYZ or the atlas source XYZ. No monitor, press, pigment or observer measurement.\nSample\tJ\tC\th (degrees)\tQ\tM\ts\n", // i18n: literal — canonical receipt.
        conditions.adapting_luminance,
        conditions.background_luminance,
        conditions.discount_illuminant,
        notation(chip),
        chip.rgb,
    );
    let rows = [("Current", a), ("Candidate", b)]; // i18n: literal — canonical data row identities.
    for (name, p) in rows {
        let hue = p.h.map_or_else(|| "undefined".to_owned(), |v| v.to_string());
        receipt.push_str(&format!("{name}\t{}\t{}\t{hue}\t{}\t{}\t{}\n", p.j, p.c, p.q, p.m, p.s)); // i18n: literal — canonical receipt.
    }
    if let Some(m) = menrva_core::munsell::source_metrics(index) {
        receipt
            .push_str("\nAtlas tabulated source (Illuminant C / Bradford-adapted D65, separate from CAM16 inputs):\n"); // i18n: literal — canonical receipt.
        receipt.push_str(&source_data_tsv(chip, m));
    }
    receipt
}

fn white_row(ui: &mut Ui, width: f32, id: Id, title: &str, xyz: [f64; 3]) {
    let [x, y, z] = xyz;
    let r = row(ui, width, 17.);
    label(ui, r, &format!("{title}: {x:.6}, {y:.6}, {z:.6}"), 10.5, Weight::Regular); // i18n: literal — numeric label.
    ui.interact(r, id, egui::Sense::hover()).on_hover_text(format!("{title}: {x} {y} {z}")); // i18n: literal — exact numeric tooltip.
}

impl AppearanceState {
    fn preset(&mut self, surround: Surround) {
        self.conditions = match surround {
            Surround::Average => ViewingConditions::default(),
            Surround::Dim => ViewingConditions {
                adapting_luminance: 20.0,
                background_luminance: 20.0,
                surround,
                discount_illuminant: false,
            },
            Surround::Dark => ViewingConditions {
                adapting_luminance: 5.0,
                background_luminance: 10.0,
                surround,
                discount_illuminant: false,
            },
        };
    }
    fn predictions(&mut self, current: u32, candidate: u32) -> [Option<Appearance>; 2] {
        if let Some((a, b, c, result)) = self.cache
            && (a, b, c) == (current, candidate, self.conditions)
        {
            return result;
        }
        let result = [appearance(current, self.conditions), appearance(candidate, self.conditions)];
        self.cache = Some((current, candidate, self.conditions, result));
        result
    }
}

/// CAM16 hue is a circular angle in [0, 360). Keep the model's
/// exact Option<f64> and the ordinary two-decimal rounding; only
/// canonicalize a displayed 360.00 back to the equivalent 0.00.
fn appearance_hue_label(h: Option<f64>) -> String {
    h.map_or_else(
        || "—".to_owned(),
        |h| {
            let shown = format!("{h:.2}");
            if shown == "360.00" { "0.00".to_owned() } else { shown }
        },
    )
}

fn halves(r: Rect) -> [Rect; 2] {
    let w = (r.width() - 2.0) / 2.0;
    [
        Rect::from_min_size(r.min, vec2(w, r.height())),
        Rect::from_min_size(pos2(r.right() - w, r.top()), vec2(w, r.height())),
    ]
}
fn choices<const N: usize>(r: Rect) -> [Rect; N] {
    let w = r.width() / N as f32;
    std::array::from_fn(|i| Rect::from_min_size(pos2(r.left() + w * i as f32, r.top()), vec2(w - 1.0, r.height())))
}
fn sample_label(ui: &mut Ui, width: f32, name: &str, index: usize) {
    if let Some(c) = chips().get(index) {
        line(ui, width, 17.0, &format!("{name}: {} · #{:06X}", notation(c), c.rgb), 11.0, Weight::Regular);
    }
}

impl MunsellPicker {
    pub(super) fn context_lab(&mut self, ui: &mut Ui, width: f32, base: Id, index: usize, current: u32) {
        let Some(chip) = chips().get(index) else {
            return;
        };
        let s = &mut self.study.context;
        #[cfg(test)]
        {
            s.hits.circles = None;
        }
        s.ensure();
        let base = base.with("context lab");
        let [a, b] = halves(row(ui, width, 26.0));
        #[cfg(test)]
        {
            s.hits.pair = Some(b);
        }
        if control(ui, a, base.with("same center"), tr("Same candidate"), s.centers == Centers::Candidate, true)
            .clicked()
        {
            s.centers = Centers::Candidate;
        }
        if control(ui, b, base.with("pair center"), tr("Current / candidate"), s.centers == Centers::Pair, true)
            .clicked()
        {
            s.centers = Centers::Pair;
        }
        let [a, b, c] = choices(row(ui, width, 26.0));
        #[cfg(test)]
        {
            s.hits.common = Some(b);
            s.hits.neutral = Some(c);
        }
        for (i, (r, mode, label)) in [
            (a, Fields::Split, tr("Split grounds")),
            (b, Fields::Common, tr("Same ground A")),
            (c, Fields::Neutral, tr("Isolate N 5/")),
        ]
        .into_iter()
        .enumerate()
        {
            if control(ui, r, base.with(("grounds", i)), label, s.fields == mode, true).clicked() {
                s.fields = mode;
            }
        }
        let [a, b] = halves(row(ui, width, 26.0));
        #[cfg(test)]
        {
            s.hits.assign_a = Some(a);
        }
        for (r, side, name) in [(a, Side::A, tr("Candidate → ground A")), (b, Side::B, tr("Candidate → ground B"))]
        {
            let response = control(ui, r, base.with(("assign", side == Side::B)), name, false, chip.in_gamut);
            if response.clicked() {
                s.side = side;
                s.assign(index);
            }
            response.on_hover_text(tr("Find or choose a displayable atlas chip first. Only sets the ground."));
        }
        let Some(samples) = s.samples(current, chip.rgb) else {
            line(ui, width, 24.0, tr("Context references unavailable."), 11.0, Weight::Medium);
            return;
        };
        // Original antialiased circular fields, exact nominal source
        // codes and one continuous radius ratio. The physical centers
        // share the same sample phase; incomplete fields stay hidden.
        if let Some(pair) = circles::paired(ui, width) {
            #[cfg(test)]
            {
                s.hits.circles = Some(pair);
            }
            for (at, f) in pair.centers.into_iter().zip(samples) {
                if let Some(ground) = chips().get(f.ground) {
                    ui.painter().circle_filled(at, pair.radius, srgb(of_hex(ground.rgb)));
                    ui.painter().circle_filled(at, pair.radius * s.size.ratio(), srgb(of_hex(f.center)));
                }
            }
        }
        let [left, right] = samples;
        let [a, b] = halves(row(ui, width, 17.0));
        label(ui, a, &format!("{} #{:06X}", tr("A center"), left.center), 11.0, Weight::Medium);
        label(ui, b, &format!("{} #{:06X}", tr("B center"), right.center), 11.0, Weight::Medium);
        sample_label(ui, width, tr("A ground"), left.ground);
        sample_label(ui, width, tr("B ground"), right.ground);
        if !chip.in_gamut {
            line(ui, width, 17.0, tr("Candidate center is a clipped sRGB preview."), 10.5, Weight::Medium);
        }
        line(ui, width, 17.0, tr("Center RGB is unchanged; observe its surroundings."), 10.5, Weight::Regular);
        line(ui, width, 15.0, tr("Center size (both fields)"), 10.5, Weight::Regular);
        for (i, (r, size, name)) in choices::<3>(row(ui, width, 25.0))
            .into_iter()
            .zip([
                (CenterSize::Small, tr("Small")),
                (CenterSize::Medium, tr("Medium")),
                (CenterSize::Large, tr("Large")),
            ])
            .map(|(r, (s, n))| (r, s, n))
            .enumerate()
        {
            if control(ui, r, base.with(("size", i)), name, s.size == size, true).clicked() {
                s.size = size;
            }
        }
        let [a, b] = halves(row(ui, width, 26.0));
        for (r, side, name) in [(a, Side::A, tr("Edit ground A")), (b, Side::B, tr("Edit ground B"))] {
            if control(ui, r, base.with(("ground side", side == Side::B)), name, s.side == side, true).clicked() {
                s.side = side;
            }
        }
        if let Some(id) = s.selected() {
            sample_label(ui, width, tr("Stored ground"), id);
            // Real same-axis coordinates only. Missing or outside-sRGB
            // neighbors are never synthesized. Hue is an exact adjacent
            // leaf; V/C take the nearest visible reference in direction.
            let steps = s.neighbors(id);
            for (r, (name, next)) in choices::<6>(row(ui, width, 26.0))
                .into_iter()
                .zip(["−V", "+V", "−C", "+C", "−H", "+H"].into_iter().zip(steps))
            {
                let button = control(ui, r, base.with(("step ground", name)), name, false, next.is_some());
                if button.clicked()
                    && let Some(i) = next
                {
                    s.assign(i);
                }
                button.on_hover_text(
                    next.and_then(|i| chips().get(i))
                        .map_or_else(|| tr("No displayable matching reference in this direction").to_owned(), notation),
                );
            }
            line(ui, width, 17.0, tr("V/C next available · H exact neighboring leaf"), 10.5, Weight::Regular);
        }
        let [swap, reset] = halves(row(ui, width, 26.0));
        if control(ui, swap, base.with("swap"), tr("Swap A/B grounds"), false, true).clicked() {
            s.swap();
        }
        if control(ui, reset, base.with("reset grounds"), tr("Reset grounds"), false, true).clicked() {
            s.reset_grounds();
        }
        line(ui, width, 17.0, tr("Compare without changing paint or predicting an illusion."), 10.5, Weight::Regular);
        if let (Some(a), Some(b)) = (s.a, s.b) {
            s.weave.show(ui, width, base.with("patterned surround"), [a, b, index]); // i18n: literal — stable widget identity.
        }
        s.memory.show(ui, width, base.with("familiar shape")); // i18n: literal — stable widget identity.
    }

    pub(super) fn appearance_lab(
        &mut self,
        ui: &mut Ui,
        width: f32,
        base: Id,
        index: usize,
        current: u32,
        managed: Option<&NativeAtlasStudyReference>,
    ) {
        let Some(chip) = chips().get(index) else {
            return;
        };
        let s = &mut self.study.appearance;
        #[cfg(test)]
        {
            s.appearance_copy_rect = None;
            s.source_copy_rect = None;
        }
        let base = base.with("appearance lab");
        line(ui, width, 17.0, tr("CAM16 model adopted white: sRGB D65"), 11.5, Weight::Medium);
        let model_white_id = base.with("model adopted white"); // i18n: literal — stable widget identity.
        white_row(ui, width, model_white_id, tr("D65 model XYZ (Yw=100)"), display_adopted_white_xyz());
        if let Some(reference) = managed {
            if let Some((pcs, media)) = reference.icc_whites() {
                white_row(ui, width, base.with("ICC PCS white"), tr("ICC PCS white XYZ (D50, Y=1)"), pcs); // i18n: literal — stable widget identity.
                if let Some(media) = media {
                    white_row(ui, width, base.with("ICC media white"), tr("ICC media-white XYZ tag (raw)"), media); // i18n: literal — stable widget identity.
                } else {
                    line(ui, width, 17., tr("ICC media-white XYZ tag unavailable."), 10.5, Weight::Regular);
                }
                line(ui, width, 17., tr("ICC whites are not the model adopted white."), 10.5, Weight::Regular);
                if reference.uses_white_override() {
                    let r = row(ui, width, 17.);
                    let note = tr("Encoded white uses the nominal display-white rule, not the converted PCS value.");
                    label(ui, r, note, 10.5, Weight::Regular);
                    ui.interact(r, base.with("display white override"), egui::Sense::hover()).on_hover_text(note); // i18n: literal — stable widget identity.
                }
            } else {
                line(ui, width, 17., tr("Current: D65 RGB matrix, no ICC PCS."), 10.5, Weight::Regular);
            }
        } else {
            line(ui, width, 17., tr("Current: encoded sRGB, no ICC conversion."), 10.5, Weight::Regular);
        }
        line(ui, width, 17.0, tr("Hypothetical viewing conditions; no screen calibration."), 10.5, Weight::Regular);
        line(ui, width, 15.0, tr("Example condition presets"), 10.5, Weight::Medium);
        let modes = [(Surround::Average, tr("Average")), (Surround::Dim, tr("Dim")), (Surround::Dark, tr("Dark"))];
        for (i, (r, (mode, name))) in choices::<3>(row(ui, width, 26.0)).into_iter().zip(modes).enumerate() {
            #[cfg(test)]
            if mode == Surround::Dark {
                s.dark_rect = Some(r);
            }
            if control(ui, r, base.with(("preset", i)), name, false, true).clicked() {
                s.preset(mode);
            }
        }
        line(ui, width, 15.0, tr("Surround category (independent)"), 10.5, Weight::Medium);
        for (i, (r, (mode, name))) in choices::<3>(row(ui, width, 26.0)).into_iter().zip(modes).enumerate() {
            if control(ui, r, base.with(("surround", i)), name, s.conditions.surround == mode, true).clicked() {
                s.conditions.surround = mode;
            }
        }
        let numeric = |ui: &mut Ui, label_text: &str, value: &mut f64, max: f64| {
            let r = row(ui, width, 26.0);
            let w = 86.0_f32.min(r.width() * 0.4);
            label(
                ui,
                Rect::from_min_max(r.min, pos2(r.right() - w - 3.0, r.bottom())),
                label_text,
                11.0,
                Weight::Regular,
            );
            let entry = Rect::from_min_size(pos2(r.right() - w, r.top()), vec2(w, r.height()));
            ui.put(entry, egui::DragValue::new(value).range(1.0..=max).speed(1.0).max_decimals(1)).id
        };
        let _la = numeric(ui, tr("Adapting LA (cd/m²)"), &mut s.conditions.adapting_luminance, 1000.0);
        let _yb = numeric(ui, tr("Background Yb (white = 100)"), &mut s.conditions.background_luminance, 100.0);
        #[cfg(test)]
        {
            s.condition_ids = [Some(_la), Some(_yb)];
        }
        let discount = row(ui, width, 26.0);
        let name = if s.conditions.discount_illuminant {
            tr("Discount illuminant: on")
        } else {
            tr("Discount illuminant: off")
        };
        if control(ui, discount, base.with("discount"), name, s.conditions.discount_illuminant, true).clicked() {
            s.conditions.discount_illuminant = !s.conditions.discount_illuminant;
        }
        let [a, b] = halves(row(ui, width, 22.0));
        ui.painter().rect_filled(a, 3, srgb(of_hex(current)));
        ui.painter().rect_filled(b, 3, srgb(of_hex(chip.rgb)));
        let [a, b] = halves(row(ui, width, 17.0));
        label(ui, a, &format!("{} #{current:06X}", tr("Current")), 11.0, Weight::Medium);
        label(ui, b, &format!("{} #{:06X}", tr("Candidate"), chip.rgb), 11.0, Weight::Medium);
        if !chip.in_gamut {
            line(ui, width, 17.0, tr("Candidate prediction uses clipped preview RGB."), 10.5, Weight::Medium);
        }
        let [a, b] = s.predictions(current, chip.rgb);
        if let (Some(a), Some(b)) = (a, b) {
            let fields = [
                (tr("J · Lightness"), compact_correlate(a.j), compact_correlate(b.j)),
                (tr("C · Chroma"), compact_correlate(a.c), compact_correlate(b.c)),
                (tr("h · Hue angle (°)"), appearance_hue_label(a.h), appearance_hue_label(b.h)),
                (tr("Q · Brightness"), compact_correlate(a.q), compact_correlate(b.q)),
                (tr("M · Colorfulness"), compact_correlate(a.m), compact_correlate(b.m)),
                (tr("s · Saturation"), compact_correlate(a.s), compact_correlate(b.s)),
            ];
            let table_row = |ui: &mut Ui, title: &str, a: &str, b: &str| {
                let r = row(ui, width, 19.0);
                let split = r.left() + r.width() * 0.46;
                let mid = split + (r.right() - split) * 0.5;
                label(ui, Rect::from_min_max(r.min, pos2(split, r.bottom())), title, 11.0, Weight::Regular);
                label(ui, Rect::from_min_max(pos2(split, r.top()), pos2(mid, r.bottom())), a, 11.5, Weight::Medium);
                label(ui, Rect::from_min_max(pos2(mid, r.top()), r.max), b, 11.5, Weight::Medium);
            };
            table_row(ui, "", tr("Current"), tr("Candidate"));
            for (name, av, bv) in fields {
                table_row(ui, name, &av, &bv);
            }
            let copy = row(ui, width, 26.);
            #[cfg(test)]
            {
                s.appearance_copy_rect = Some(copy);
            }
            let copy_id = base.with("copy appearance report"); // i18n: literal — stable widget identity.
            if control(ui, copy, copy_id, tr("Copy appearance report"), false, true).clicked() {
                ui.ctx().copy_text(appearance_receipt(index, chip, current, managed, s.conditions, a, b));
            }
        } else {
            line(ui, width, 22.0, tr("Appearance prediction is unavailable."), 11.0, Weight::Medium);
        }
        if let Some(m) = menrva_core::munsell::source_metrics(index) {
            let [x, y] = m.illuminant_c_xy;
            let [dx, dy, dz] = m.d65_xyz;
            let [l, a, b] = m.d65_lab;
            let raw = m.raw_y_percent_mgo.map_or_else(|| tr("n/a").to_owned(), |v| format!("{v:.5}"));
            line(ui, width, 19.0, tr("Reference source · separate from CAM16"), 11.5, Weight::Medium);
            if let Some([sx, sy]) = m.illuminant_c_sample_xy() {
                line(ui, width, 17.0, &format!("{}: {sx:.6}, {sy:.6}", tr("C sample xy")), 11.0, Weight::Regular);
            } else {
                line(
                    ui,
                    width,
                    17.0,
                    &format!("{}: {}", tr("C sample xy"), tr("undefined (black)")),
                    11.0,
                    Weight::Regular,
                );
                line(
                    ui,
                    width,
                    17.0,
                    &format!("{}: {x:.6}, {y:.6}", tr("C reference white xy")),
                    11.0,
                    Weight::Regular,
                );
            }
            line(
                ui,
                width,
                17.0,
                &format!("MgO Y: {raw} · {} {:.5}%", tr("normalized Y"), m.normalized_y_percent),
                11.0,
                Weight::Regular,
            );
            line(ui, width, 17.0, &format!("D65 XYZ: {dx:.4}, {dy:.4}, {dz:.4}"), 11.0, Weight::Regular);
            line(ui, width, 17.0, &format!("D65 Lab: {l:.4}, {a:.4}, {b:.4}"), 11.0, Weight::Regular);
            let r = row(ui, width, 26.0);
            #[cfg(test)]
            {
                s.source_copy_rect = Some(r);
            }
            if control(ui, r, base.with("copy source data"), tr("Copy source data"), false, true).clicked() {
                ui.ctx().copy_text(source_data_tsv(chip, m));
            }
        }
        line(ui, width, 17.0, tr("Predicted correlates only; both RGB values stay fixed."), 10.5, Weight::Regular);
        line(ui, width, 17.0, tr("Not a prediction of Context Lab spatial contrast."), 10.5, Weight::Regular);
        line(ui, width, 17.0, tr("Studies assume sRGB."), 10.5, Weight::Regular);
        line(ui, width, 17.0, tr("Other profiles may interpret RGB differently."), 10.5, Weight::Regular);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colours::{Colours, HEADER_HEIGHT, Mode, to_hex};
    use egui::{
        Context, Event, Modifiers, PointerButton, Pos2, RawInput,
        epaint::{ClippedShape, Shape},
    };
    use menrva_core::{CanvasSession, munsell::lookup_notation};

    #[test]
    fn native_context_circles_complete_equal_device_phase_and_original_aa() {
        use super::plate_grid::native_pixels;
        use egui::emath::TSTransform;
        use menrva_gpu::Gpu;
        let gpu = Gpu::headless().expect("actual native GPU for circular fields");
        let drawing = vec2(500., 760.);
        let id = lookup_notation("5R 5/2").unwrap();
        let left = lookup_notation("N 3/").unwrap();
        let right = lookup_notation("N 8/").unwrap();
        let full = Rect::from_min_size(Pos2::ZERO, drawing);
        for (width, ppp, transform, size, compact, split) in [
            (301., 1., TSTransform::IDENTITY, CenterSize::Medium, false, false),
            (301., 1.25, TSTransform::new(vec2(13.375, 7.44), 0.9), CenterSize::Large, false, false),
            (100., 1., TSTransform::IDENTITY, CenterSize::Small, false, false),
            (301., 1., TSTransform::IDENTITY, CenterSize::Large, true, false),
            (301., 1.25, TSTransform::new(vec2(2.25, 9.125), 0.9), CenterSize::Medium, false, true),
        ] {
            let ctx = Context::default();
            crate::look::install_fonts_now(&ctx);
            let mut picker = MunsellPicker::default();
            let state = &mut picker.study.context;
            state.a = Some(left);
            state.b = Some(right);
            state.size = size;
            state.fields = if split { Fields::Split } else { Fields::Common };
            let frame = |picker: &mut MunsellPicker, clip: Option<Rect>| {
                let mut raw = RawInput { screen_rect: Some(full), ..Default::default() };
                raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(ppp);
                ctx.run_ui(raw, |ui| {
                    ui.ctx().set_transform_layer(ui.layer_id(), transform);
                    if let Some(c) = clip {
                        ui.set_clip_rect(c);
                    }
                    picker.context_lab(ui, width, Id::unique("native circular device phase"), id, 0x35547B);
                })
            };
            let take_textures = |out: &mut egui::FullOutput| {
                let set = std::mem::take(&mut out.textures_delta.set);
                let free = std::mem::take(&mut out.textures_delta.free);
                assert!(out.textures_delta.is_empty());
                (set, free)
            };
            let mut out = frame(&mut picker, None);
            // Keep the real commands safe across geometry checks, then submit the complete frame.
            let (mut uploads, mut frees) = take_textures(&mut out);
            let original = picker.study.context.hits.circles.expect("initial complete actual field pair");
            let mut viewport = None;
            if compact {
                // Same actual Context owner in a 104pt vertical viewport,
                // positioned where the user scrolls to the two fields.
                let clip = Rect::from_min_size(pos2(0., original.row.top() - 1.), vec2(drawing.x, 104.));
                let mut delta = std::mem::take(&mut out.textures_delta);
                out = frame(&mut picker, Some(clip));
                delta.set = uploads;
                delta.free = frees;
                delta.append(std::mem::take(&mut out.textures_delta));
                out.textures_delta = delta;
                (uploads, frees) = take_textures(&mut out);
                viewport = Some(clip);
            }
            assert_eq!(out.pixels_per_point, ppp);
            let pair = picker.study.context.hits.circles.expect("both actual full fields reachable");
            if let Some(clip) = viewport {
                assert!(pair.row.height() <= clip.height() - 4.);
                assert!(pair.radius < original.radius);
            }
            let [a, b] = pair.centers.map(|p| (transform * p) * ppp);
            assert_eq!(a.y, b.y);
            assert_eq!(a.x.fract(), 0.5);
            assert_eq!(b.x.fract(), 0.5);
            assert_eq!(a.y.fract(), 0.5);
            assert_eq!((b.x - a.x).fract(), 0.);
            let rp = pair.radius * transform.scaling * ppp;
            assert!(b.x - a.x > 2. * (rp + 1.));
            if width == 100. {
                assert!(pair.radius < 26.);
            }
            let inner = rp * size.ratio();

            // Inspect actual emitted circular primitives, not mock shapes.
            // Source centers and grounds stay exact; no replacement with
            // square/texture approximation or different radius ratios.
            fn collect(shape: &Shape, values: &mut Vec<(Pos2, f32, egui::Color32)>) {
                match shape {
                    Shape::Circle(c) => values.push((c.center, c.radius, c.fill)),
                    Shape::Vec(children) => children.iter().for_each(|s| collect(s, values)),
                    _ => {}
                }
            }
            let mut shapes = Vec::new();
            for s in &out.shapes {
                collect(&s.shape, &mut shapes);
            }
            let fields = picker.study.context.samples(0x35547B, chips()[id].rgb).unwrap();
            for (j, field) in fields.into_iter().enumerate() {
                let at = transform * pair.centers[j];
                let ground = srgb(of_hex(chips()[field.ground].rgb));
                let sample = srgb(of_hex(field.center));
                let radius = pair.radius * transform.scaling;
                assert!(shapes.iter().any(|(p, r, c)| *p == at && (*r - radius).abs() < 0.001 && *c == ground));
                assert!(
                    shapes
                        .iter()
                        .any(|(p, r, c)| *p == at && (*r / radius - size.ratio()).abs() < 1e-5 && *c == sample)
                );
            }
            let atlas = egui::TextureId::default();
            let first = uploads.get(&atlas).and_then(|deltas| deltas.first()).unwrap();
            assert!(first.is_whole());
            out.textures_delta.set = uploads;
            out.textures_delta.free = frees;
            let (screen, pixels) = native_pixels(&gpu, &ctx, out, drawing);
            let pixel = |p: Pos2, dx: i32, dy: i32| {
                let x = p.x.floor() as i32 + dx;
                let y = p.y.floor() as i32 + dy;
                assert!(x >= 0 && x < screen[0] as i32 && y >= 0 && y < screen[1] as i32);
                let n = (y as usize * screen[0] as usize + x as usize) * 4;
                [pixels[n], pixels[n + 1], pixels[n + 2], pixels[n + 3]]
            };
            let sample = srgb(of_hex(chips()[id].rgb)).to_array();
            let grounds = fields.map(|f| srgb(of_hex(chips()[f.ground].rgb)).to_array());
            let extent = (rp + 1.).ceil() as i32;
            let mut solid_center = 0;
            let mut solid_ground = 0;
            for dy in -extent..=extent {
                for dx in -extent..=extent {
                    let observed = [pixel(a, dx, dy), pixel(b, dx, dy)];
                    let d = (dx as f32).hypot(dy as f32);
                    if !split {
                        // All AA boundary pixels translate together.
                        // Allow two RGB8 code values for production dithering
                        // and compositing, not unequal raster boundaries.
                        assert!(
                            observed[0].into_iter().zip(observed[1]).all(|(x, y)| x.abs_diff(y) <= 2),
                            "translated native coverage at {dx},{dy} width {width} density {ppp}: {observed:?}"
                        );
                    }
                    let close =
                        |got: [u8; 4], want: [u8; 4]| got.into_iter().zip(want).all(|(x, y)| x.abs_diff(y) <= 1);
                    if d <= inner - 2. {
                        assert!(observed.into_iter().all(|p| close(p, sample)));
                        solid_center += 1;
                    } else if d >= inner + 2. && d <= rp - 2. {
                        assert!(observed.into_iter().zip(grounds).all(|(p, g)| close(p, g)));
                        solid_ground += 1;
                    }
                }
            }
            assert!(solid_center > 0 && solid_ground > 0);
            // A real gap between complete outer fields stays neither
            // ground nor center, especially in the former 100pt overlap.
            let gap = (b.x - a.x).round() as i32 / 2;
            let middle = pixel(a, gap, 0);
            assert!(
                grounds
                    .into_iter()
                    .chain([sample])
                    .all(|code| middle[..3].iter().zip(&code[..3]).any(|(a, b)| a.abs_diff(*b) > 2))
            );
            // Crop only the bottom portion of both old fields. Actual
            // Context must remove those now-incomplete stimuli entirely,
            // rather than display one unfairly clipped comparison.
            let clip = Rect::from_min_size(pos2(0., pair.row.center().y), vec2(drawing.x, 104.));
            let mut cut = frame(&mut picker, Some(clip));
            let cut_textures = take_textures(&mut cut);
            assert!(picker.study.context.hits.circles.is_none());
            let mut circles = Vec::new();
            for s in &cut.shapes {
                collect(&s.shape, &mut circles);
            }
            assert!(circles.is_empty());
            let mut restored = frame(&mut picker, None);
            let restored_textures = take_textures(&mut restored);
            assert!(picker.study.context.hits.circles.is_some());
            for (set, free) in [cut_textures, restored_textures] {
                assert!(set.values().all(|changes| !changes.is_empty()));
                assert!(!free.contains(&atlas));
            }
        }
        assert_eq!(gpu.errors(), 0);
        eprintln!("NATIVE CONTEXT CIRCLES ACTUAL WGPU PHASE, AA, COMPACT FIT AND CLIPPING EXECUTED");
    }

    #[test]
    fn native_appearance_table_wraps_only_rounded_hue_and_keeps_defined_near_neutral() {
        fn row_values(shapes: &[ClippedShape], heading: &str) -> Vec<String> {
            fn collect(s: &Shape, out: &mut Vec<(Pos2, String)>) {
                match s {
                    Shape::Text(t) => out.push((t.pos + t.galley.size() / 2.0, t.galley.text().to_owned())),
                    Shape::Vec(children) => children.iter().for_each(|s| collect(s, out)),
                    _ => {}
                }
            }
            let mut words = Vec::new();
            for shape in shapes {
                collect(&shape.shape, &mut words);
            }
            let at = words.iter().find(|(_, s)| s == heading).expect("actual CAM16 table heading").0;
            // Numeric cells and heading have different font sizes, but are
            // vertically centered in one actual 19-point table row.
            let mut values: Vec<_> =
                words.into_iter().filter(|(p, s)| (p.y - at.y).abs() < 2.0 && p.x > at.x && s != heading).collect();
            values.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
            values.into_iter().map(|(_, s)| s).collect()
        }
        let p = ViewingConditions {
            adapting_luminance: 61.,
            background_luminance: 20.,
            surround: Surround::Average,
            discount_illuminant: false,
        };
        let full = ViewingConditions { discount_illuminant: true, ..p };
        let witness = appearance(0x0A0607, p).unwrap();
        assert!((witness.h.unwrap() - 359.999288).abs() < 2e-6);
        assert_eq!(format!("{:.2}", witness.h.unwrap()), "360.00"); // old UI defect
        let neutral = appearance(0x010101, full).unwrap();
        assert_eq!((neutral.c, neutral.h), (0.0, None));
        let nearly_neutral = appearance(0x010102, full).unwrap();
        assert!(nearly_neutral.c > 0.0 && nearly_neutral.h.is_some());
        let partial_gray = appearance(0x010101, p).unwrap();
        assert!(partial_gray.c > 0.0 && partial_gray.h.is_some());
        let high = ViewingConditions { adapting_luminance: 1000., ..p };
        let tiny = appearance(0x010101, high).unwrap();
        assert!(tiny.c > 0.0 && tiny.m > 0.0 && tiny.h.is_some());
        assert_eq!(format!("{:.2}", tiny.c), "0.00"); // old fixed-only display
        assert_eq!(format!("{:.2}", tiny.m), "0.00");
        assert_eq!(compact_correlate(tiny.c), "1.75e-5");
        assert_eq!(compact_correlate(tiny.m), "2.00e-5");
        assert_eq!(appearance_hue_label(None), "—");
        assert_eq!(appearance_hue_label(Some(359.9949)), "359.99");
        assert_eq!(appearance_hue_label(Some(359.999288)), "0.00");
        assert_eq!(appearance_hue_label(Some(0.0)), "0.00");
        assert_eq!(appearance_hue_label(Some(180.25)), "180.25");

        let candidate = lookup_notation("N 0/").unwrap();
        assert_eq!(chips()[candidate].rgb, 0);
        let mut picker = MunsellPicker { candidate: Some(candidate), ..Default::default() };
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        for (rgb, conditions, expected, label) in [
            (0x0A0607, p, witness, "0.00".to_owned()),
            (0x010101, full, neutral, "—".to_owned()),
            (0x010102, full, nearly_neutral, format!("{:.2}", nearly_neutral.h.unwrap())),
            (0x010101, p, partial_gray, format!("{:.2}", partial_gray.h.unwrap())),
            (0x010101, high, tiny, format!("{:.2}", tiny.h.unwrap())),
        ] {
            picker.study.appearance.conditions = conditions;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 1200.))),
                    ..Default::default()
                },
                |ui| {
                    // The new compact values must also remain legible in
                    // a narrow color dock, not only this large test stage.
                    let width = if conditions == high { 320. } else { 700. };
                    picker.appearance_lab(ui, width, Id::unique("R86 native hue display"), candidate, rgb, None)
                },
            );
            out.textures_delta.clear();
            assert_eq!(row_values(&out.shapes, tr("h · Hue angle (°)")), [label, "—".to_owned()]);
            assert_eq!(row_values(&out.shapes, tr("C · Chroma")), [compact_correlate(expected.c), "0.00".to_owned()]);
            assert_eq!(
                row_values(&out.shapes, tr("M · Colorfulness")),
                [compact_correlate(expected.m), "0.00".to_owned()]
            );
            let cache = picker.study.appearance.cache.unwrap();
            assert_eq!((cache.0, cache.1, cache.2), (rgb, 0, conditions));
            assert_eq!(cache.3, [Some(expected), appearance(0, conditions)]);
            assert_eq!(picker.candidate, Some(candidate)); // no atlas selection or model mutation
        }
        eprintln!("NATIVE CAM16 CIRCULAR HUE DISPLAY AND ACHROMATIC UNDEFINED EXECUTED");
    }

    #[test]
    fn native_appearance_sample_xy_and_copy_source_distinguish_black_from_reference_white() {
        use menrva_core::munsell::source_metrics;
        fn has_text(shape: &Shape, expected: &str) -> bool {
            match shape {
                Shape::Text(t) => t.galley.text() == expected,
                Shape::Vec(children) => children.iter().any(|s| has_text(s, expected)),
                _ => false,
            }
        }
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut picker = MunsellPicker::default();
        let mut turn = 0;
        // No painter runs here. Keep each frame's actual uploads and frees
        // alongside the shape and clipboard checks.
        let mut texture_observations = Vec::new();
        let mut frame = |picker: &mut MunsellPicker, id, events| {
            turn += 1;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 1200.))),
                    time: Some(f64::from(turn) / 60.0),
                    events,
                    ..Default::default()
                },
                |ui| picker.appearance_lab(ui, 700., Id::unique("native source coordinates"), id, 0x35547B, None),
            );
            texture_observations
                .push((std::mem::take(&mut out.textures_delta.set), std::mem::take(&mut out.textures_delta.free)));
            assert!(out.textures_delta.is_empty());
            out
        };
        for (notation, source_xy, sample_xy, basis) in [
            ("N 0/", [0.31006, 0.31616], None, "ideal neutral reference white"),
            ("N 5/", [0.31006, 0.31616], Some([0.31006, 0.31616]), "ideal neutral reference white"),
            ("10RP 1/2", [0.3629, 0.2710], Some([0.3629, 0.2710]), "renotation sample"),
        ] {
            let id = lookup_notation(notation).unwrap();
            let source = source_metrics(id).unwrap();
            assert_eq!(source.illuminant_c_xy, source_xy);
            assert_eq!(source.illuminant_c_sample_xy(), sample_xy);
            picker.candidate = Some(id);
            let _ = frame(&mut picker, id, vec![]);
            let drawn = frame(&mut picker, id, vec![]);
            let reference_row = format!("{}: {:.6}, {:.6}", tr("C reference white xy"), source_xy[0], source_xy[1]);
            let sample_row = sample_xy.map_or_else(
                || format!("{}: {}", tr("C sample xy"), tr("undefined (black)")),
                |[x, y]| format!("{}: {x:.6}, {y:.6}", tr("C sample xy")),
            );
            assert!(drawn.shapes.iter().any(|s| has_text(&s.shape, &sample_row)));
            assert_eq!(drawn.shapes.iter().any(|s| has_text(&s.shape, &reference_row)), sample_xy.is_none());
            let at = picker.study.appearance.source_copy_rect.unwrap().center();
            let _ = frame(&mut picker, id, pointer(at, true));
            let output = frame(&mut picker, id, pointer(at, false));
            let copy = output
                .platform_output
                .commands
                .iter()
                .find_map(|c| match c {
                    egui::OutputCommand::CopyText(s) => Some(s.as_str()),
                    _ => None,
                })
                .expect("actual Copy source data action");
            let mut lines = copy.lines();
            let header = lines.next().unwrap().split('\t').collect::<Vec<_>>();
            let values = lines.next().unwrap().split('\t').collect::<Vec<_>>();
            assert_eq!(header.len(), 14);
            assert_eq!(values.len(), header.len());
            assert_eq!(&header[1..3], ["C source x", "C source y"]);
            assert_eq!(&header[11..], ["C sample x", "C sample y", "C source basis"]);
            assert_eq!(values[1].parse::<f64>().unwrap(), source_xy[0]);
            assert_eq!(values[2].parse::<f64>().unwrap(), source_xy[1]);
            if let Some(raw) = source.raw_y_percent_mgo {
                assert_eq!(values[3].parse::<f64>().unwrap(), raw);
            } else {
                assert_eq!(values[3], "n/a");
            }
            assert_eq!(values[4].parse::<f64>().unwrap(), source.normalized_y_percent);
            assert_eq!([5, 6, 7].map(|i| values[i].parse::<f64>().unwrap()), source.d65_xyz);
            assert_eq!([8, 9, 10].map(|i| values[i].parse::<f64>().unwrap()), source.d65_lab);
            assert_eq!(values[13], basis);
            if let Some(xy) = sample_xy {
                assert_eq!([11, 12].map(|i| values[i].parse::<f64>().unwrap()), xy);
            } else {
                assert_eq!(&values[11..13], ["undefined (black)"; 2]);
                assert_eq!(source.d65_xyz, [0.; 3]);
            }
            assert!(lines.next().is_none());
            assert_eq!(picker.candidate, Some(id));
            assert_eq!(source_metrics(id), Some(source));
            let cache = picker.study.appearance.cache.unwrap();
            assert_eq!((cache.0, cache.1), (0x35547B, chips()[id].rgb));
        }
        assert_eq!(texture_observations.len(), turn as usize, "every frame's texture commands observed");
        assert!(texture_observations.iter().any(|(set, _)| !set.is_empty()), "actual texture updates observed");
        eprintln!("NATIVE APPEARANCE SOURCE XY AND BLACK COPY EXECUTED");
    }

    #[test]
    fn native_appearance_managed_icc_white_and_model_adopted_white_independent_copy() {
        use super::super::StudyView;
        use egui::accesskit::{Action, ActionData, ActionRequest, TreeId};
        use menrva_engine::profile::Profile;

        fn field<'a>(report: &'a str, key: &str) -> &'a str {
            let key = format!("{key}: ");
            report.lines().find_map(|line| line.strip_prefix(key.as_str())).expect("exact report field")
        }
        fn triple(report: &str, key: &str) -> [f64; 3] {
            field(report, key)
                .split_whitespace()
                .map(|v| v.parse::<f64>().unwrap())
                .collect::<Vec<_>>()
                .try_into()
                .unwrap()
        }
        fn model_rows(report: &str) -> [&str; 2] {
            ["Current\t", "Candidate\t"].map(|k| report.lines().find(|line| line.starts_with(k)).unwrap())
        }
        fn verify_model_current(report: &str, expected: [f64; 6]) {
            let current = model_rows(report)[0].split('\t').skip(1).map(|v| v.parse::<f64>().unwrap());
            let got: Vec<_> = current.collect();
            assert_eq!(got.len(), expected.len());
            for (got, expected) in got.into_iter().zip(expected) {
                assert!((got - expected).abs() < 1e-8, "actual copied correlate {got} != {expected}");
            }
        }
        fn visible(s: &Shape, expected: &str, clip: Rect) -> bool {
            match s {
                Shape::Text(t) => t.galley.text() == expected && clip.contains(t.pos + t.galley.size() / 2.),
                Shape::Vec(children) => children.iter().any(|s| visible(s, expected, clip)),
                _ => false,
            }
        }
        let has_text =
            |out: &egui::FullOutput, words: &str| out.shapes.iter().any(|s| visible(&s.shape, words, s.clip_rect));
        let source_index = lookup_notation("7.5G 9/10").unwrap();
        let chip = &chips()[source_index];
        assert!(!chip.in_gamut);
        let atlas_source = source_data_tsv(chip, menrva_core::munsell::source_metrics(source_index).unwrap());
        let model_white = display_adopted_white_xyz();
        for (got, want) in model_white.into_iter().zip([95.04559270516718, 100., 108.90577507598786]) {
            assert!((got - want).abs() < 1e-12); // independent sum of the sRGB D65 linear-primary columns
        }
        let model_key = "Model adopted white XYZ (nominal Yw=100)";
        let pcs_key = "ICC PCS white XYZ (D50, Y=1)";
        let media_key = "ICC media-white XYZ tag (raw)";
        let raw = 0xFFFFFF; // the actual existing ICC nominal display-white rule
        let session = CanvasSession::new(32, 32);
        assert!(session.set_new_profile(Profile::DisplayP3.name().to_owned()));
        let mut c = Colours { mode: Mode::Munsell, ..Default::default() };
        c.set_rgb(&session, raw);
        session.set_brush_opacity(0.37);
        let snapshot = |c: &Colours| {
            (session.color(), session.info().opacity, session.edits(), c.history.colours(), c.palettes.list())
        };
        let before = snapshot(&c);
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let rect = Rect::from_min_size(pos2(20., 20.), vec2(640., 1250.));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(920., 1400.));
        let mut time = 0.;
        let mut frame = |c: &mut Colours, events: Vec<Event>| {
            time += 1. / 60.;
            let mut out = ctx.run_ui(
                RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() },
                |ui| {
                    if let Some(rgb) = c.show_munsell_owned(ui, rect, &session) {
                        c.set_rgb(&session, rgb);
                    }
                },
            );
            out.textures_delta.clear();
            out
        };
        let click = |c: &mut Colours, at: Pos2, frame: &mut dyn FnMut(&mut Colours, Vec<Event>) -> egui::FullOutput| {
            assert!(screen.contains(at));
            frame(c, pointer(at, true));
            frame(c, pointer(at, false))
        };
        let copy = |c: &mut Colours, at: Pos2, frame: &mut dyn FnMut(&mut Colours, Vec<Event>) -> egui::FullOutput| {
            let out = click(c, at, frame);
            let received: Vec<_> = out
                .platform_output
                .commands
                .into_iter()
                .filter_map(|command| match command {
                    egui::OutputCommand::CopyText(text) => Some(text),
                    _ => None,
                })
                .collect();
            assert_eq!(received.len(), 1, "actual native copy emits exactly one receipt");
            received.into_iter().next().unwrap()
        };
        let appearance_copy = |c: &mut Colours, frame: &mut dyn FnMut(&mut Colours, Vec<Event>) -> egui::FullOutput| {
            frame(c, vec![]);
            let at =
                c.munsell.study.appearance.appearance_copy_rect.expect("actual appearance report control").center();
            copy(c, at, frame)
        };
        let source_copy = |c: &mut Colours, frame: &mut dyn FnMut(&mut Colours, Vec<Event>) -> egui::FullOutput| {
            frame(c, vec![]);
            let at = c.munsell.study.appearance.source_copy_rect.expect("actual source data control").center();
            copy(c, at, frame)
        };

        frame(&mut c, vec![]);
        c.munsell.open_study();
        c.munsell.study_jump(source_index);
        frame(&mut c, vec![]);
        let appearance_button = pos2(rect.center().x, rect.top() + 68.);
        click(&mut c, appearance_button, &mut frame);
        assert!(c.munsell.study.view == StudyView::Appearance);
        let plain = appearance_copy(&mut c, &mut frame);
        assert!(plain.contains("no canvas ICC conversion"));
        assert!(!plain.contains("Owned ICC SHA-256:"));
        assert_eq!(triple(&plain, model_key), model_white);
        assert_eq!(field(&plain, "Candidate input status"), "clipped preview RGB");
        assert_eq!(field(&plain, "Candidate atlas notation"), notation(chip));
        assert!(plain.ends_with(&atlas_source));

        let at = c.munsell.study.current_reference.buttons[1].unwrap().center();
        let out = click(&mut c, at, &mut frame);
        assert!(has_text(&out, tr("Current: D65 RGB matrix, no ICC PCS.")));
        assert!(has_text(&out, tr("CAM16 model adopted white: sRGB D65")));
        let p3 = appearance_copy(&mut c, &mut frame);
        assert_eq!(field(&p3, "Owned profile"), Profile::DisplayP3.name());
        assert_eq!(field(&p3, "Nominal sRGB reference"), "#FFFFFF");
        assert_eq!(field(&p3, "ICC PCS white"), "not used (built-in D65 RGB matrix).");
        assert!(!p3.contains(pcs_key) && !p3.contains("Owned ICC SHA-256:"));
        assert_eq!(triple(&p3, model_key), model_white);
        assert_eq!(model_rows(&plain), model_rows(&p3), "same display codes and conditions");
        // Independent ordinary CAM16 with the original +0.1 response
        // term, not the near-black optimized source implementation.
        verify_model_current(
            &p3,
            [100., 1.7137500927806828, 209.5934258526987, 217.04236454160457, 1.5585114254549992, 8.47388838136101],
        );
        assert_eq!(source_copy(&mut c, &mut frame), atlas_source);

        // Actual user preset and sub-display-precision numeric changes alter
        // the viewing hypotheses alone, not source/reference white or codes.
        let at = c.munsell.study.appearance.dark_rect.unwrap().center();
        click(&mut c, at, &mut frame);
        let ids = c.munsell.study.appearance.condition_ids;
        for (id, value) in ids.into_iter().zip([5.0001_f64, 10.0002]) {
            frame(
                &mut c,
                vec![Event::AccessKitActionRequest(ActionRequest {
                    action: Action::SetValue,
                    target_tree: TreeId::ROOT,
                    target_node: id.unwrap().accesskit_id(),
                    data: Some(ActionData::NumericValue(value)),
                })],
            );
        }
        let p3_dark = appearance_copy(&mut c, &mut frame);
        assert_eq!(field(&p3_dark, "Surround"), "Dark");
        assert_eq!(field(&p3_dark, "Adapting LA (cd/m²)").parse::<f64>().unwrap().to_bits(), 5.0001_f64.to_bits());
        assert_eq!(field(&p3_dark, "Background Yb (Yw=100)").parse::<f64>().unwrap().to_bits(), 10.0002_f64.to_bits());
        assert_eq!(triple(&p3_dark, model_key), model_white);
        assert_eq!(field(&p3_dark, "Owned profile"), field(&p3, "Owned profile"));
        assert_ne!(model_rows(&p3_dark), model_rows(&p3));
        verify_model_current(
            &p3_dark,
            [100., 4.822186647486111, 209.40949802389778, 191.2075233468498, 3.54603753235866, 13.618183312999527],
        );
        assert_eq!(snapshot(&c), before);

        // Actual new profile invalidates the old managed owner even though
        // the raw and displayed code are still white. Reopen explicitly.
        assert!(session.set_new_profile(menrva_engine::cmyk::NAME.to_owned()));
        frame(&mut c, vec![]);
        assert!(!c.munsell.study.open && !c.munsell.study.current_reference.managed);
        assert!(c.munsell.study.current_reference.cache.is_none());
        assert_eq!(c.munsell.current, Some(raw));
        let after_profile = snapshot(&c);
        c.munsell.open_study();
        c.munsell.study_jump(source_index);
        frame(&mut c, vec![]);
        assert!(c.munsell.study.view == StudyView::Appearance);
        let raw_press = appearance_copy(&mut c, &mut frame);
        assert!(raw_press.contains("no canvas ICC conversion"));
        assert!(!raw_press.contains(pcs_key) && !raw_press.contains("Owned ICC SHA-256:"));
        assert_eq!(model_rows(&raw_press), model_rows(&p3_dark));
        let at = c.munsell.study.current_reference.buttons[1].unwrap().center();
        let out = click(&mut c, at, &mut frame);
        let paper = [55366., 57422., 48868.].map(|v| v / 65536.);
        let [x, y, z] = paper;
        assert!(has_text(&out, &format!("{}: {x:.6}, {y:.6}, {z:.6}", tr("ICC media-white XYZ tag (raw)"))));
        assert!(has_text(&out, tr("ICC whites are not the model adopted white.")));
        let press = appearance_copy(&mut c, &mut frame);
        assert_eq!(field(&press, "Owned profile"), menrva_engine::cmyk::NAME);
        assert_eq!(triple(&press, pcs_key), [0.9642, 1., 0.8249]);
        assert_eq!(triple(&press, media_key), paper);
        assert_eq!(triple(&press, model_key), model_white);
        assert!(
            press.contains("Nominal display-white rule: encoded white shown as #FFFFFF, not the converted PCS value.")
        );
        assert_eq!(field(&press, "Nominal sRGB reference"), "#FFFFFF");
        assert_eq!(field(&press, "Adapting LA (cd/m²)"), field(&p3_dark, "Adapting LA (cd/m²)"));
        assert_eq!(field(&press, "Background Yb (Yw=100)"), field(&p3_dark, "Background Yb (Yw=100)"));
        assert_eq!(model_rows(&press), model_rows(&p3_dark), "new ICC route without model white or condition changes");
        let admitted = session.native_atlas_target().study_reference(raw).unwrap();
        assert_eq!(field(&press, "Owned ICC SHA-256"), admitted.icc_sha256().unwrap());
        let at = c.munsell.study.current_reference.copy.unwrap().center();
        let current_only = copy(&mut c, at, &mut frame);
        assert_eq!(current_only, current_receipt(&admitted));
        assert_eq!(triple(&current_only, pcs_key), [0.9642, 1., 0.8249]);
        assert_eq!(triple(&current_only, media_key), paper);
        assert!(!current_only.contains(model_key));
        assert_eq!(source_copy(&mut c, &mut frame), atlas_source);
        assert!(press.ends_with(&atlas_source));
        assert_eq!(c.munsell.candidate, Some(source_index));
        assert_eq!(snapshot(&c), after_profile);
        eprintln!("NATIVE APPEARANCE ACTUAL MANAGED ICC PCS, MODEL WHITE, CONDITIONS AND COPY EXECUTED");
    }

    #[test]
    fn munsell_context_exact_surround_coordinates_and_appearance_assumptions() {
        let mut s = ContextState::default();
        s.ensure();
        let id = lookup_notation("5R 5/4").unwrap();
        let other = lookup_notation("5G 5/2").unwrap();
        assert!(s.assign(id));
        let base = chips()[id];
        let steps = s.neighbors(id);
        assert!(steps.iter().all(Option::is_some));
        let neighbors = steps.map(|step| chips()[step.unwrap()]);
        assert!(neighbors.iter().all(|c| c.in_gamut));
        let [darker, lighter, duller, brighter, previous, next] = neighbors;
        for (c, up) in [(darker, false), (lighter, true)] {
            assert_eq!((c.hue, c.chroma), (base.hue, base.chroma));
            assert_eq!(c.value_tenths > base.value_tenths, up);
        }
        for (c, up) in [(duller, false), (brighter, true)] {
            assert_eq!((c.hue, c.value_tenths), (base.hue, base.value_tenths));
            assert_eq!(c.chroma > base.chroma, up);
        }
        for (c, delta) in [(previous, 39), (next, 1)] {
            assert_eq!((c.value_tenths, c.chroma), (base.value_tenths, base.chroma));
            assert_eq!(c.hue, Some((base.hue.unwrap() + delta) % 40));
        }
        s.side = Side::B;
        assert!(s.assign(other));
        let outside = lookup_notation("10RP 1/12").unwrap();
        assert!(!s.assign(outside));
        let rgb = 0x35547B;
        let cand = chips()[id].rgb;
        let [a, b] = s.samples(rgb, cand).unwrap();
        assert_eq!((a.center, b.center), (cand, cand));
        assert_eq!((a.ground, b.ground), (id, other));
        s.centers = Centers::Pair;
        let [a, b] = s.samples(rgb, cand).unwrap();
        assert_eq!((a.center, b.center), (rgb, cand));
        s.fields = Fields::Common;
        let [a, b] = s.samples(rgb, cand).unwrap();
        assert_eq!((a.ground, b.ground), (id, id));
        s.fields = Fields::Neutral;
        let [a, b] = s.samples(rgb, cand).unwrap();
        assert_eq!((a.center, b.center), (rgb, cand));
        assert_eq!((a.ground, b.ground), (neutral_index(50).unwrap(), neutral_index(50).unwrap()));
        s.swap();
        s.fields = Fields::Split;
        let [a, b] = s.samples(rgb, cand).unwrap();
        assert_eq!((a.ground, b.ground), (other, id));
        // CAM16 conditions are independent of local Context grounds.
        let mut ap = AppearanceState::default();
        let original = ap.predictions(rgb, cand);
        assert_eq!(
            original,
            [appearance(rgb, ViewingConditions::default()), appearance(cand, ViewingConditions::default())]
        );
        ap.preset(Surround::Dark);
        let dark = ap.predictions(rgb, cand);
        assert!(ap.conditions.valid());
        assert!(dark.iter().all(Option::is_some) && dark != original);
        assert_eq!(dark, [appearance(rgb, ap.conditions), appearance(cand, ap.conditions)]);
        ap.conditions.discount_illuminant = true;
        assert_ne!(ap.predictions(rgb, cand), dark);
        ap.conditions.adapting_luminance = 0.0;
        assert_eq!(ap.predictions(rgb, cand), [None, None]);
        ap.preset(Surround::Average);
        assert_eq!(ap.predictions(rgb, cand), original);
    }

    fn pointer(at: Pos2, pressed: bool) -> Vec<Event> {
        vec![
            Event::PointerMoved(at),
            Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
        ]
    }

    // Inspect the actual egui primitives, not a parallel mock of the
    // display calculation. Each inner fill must match its source bytes,
    // each outer fill the exact stored atlas reference, and both circles
    // have identical relative extent.
    fn verify_plate(shapes: &[ClippedShape], fields: [ContextField; 2], ratio: f32) {
        let mut circles = Vec::new();
        fn collect(shape: &Shape, clip: Rect, out: &mut Vec<(Pos2, f32, egui::Color32)>) {
            match shape {
                Shape::Circle(c) if clip.contains(c.center) => out.push((c.center, c.radius, c.fill)),
                Shape::Vec(children) => {
                    for child in children {
                        collect(child, clip, out);
                    }
                }
                _ => {}
            }
        }
        for shape in shapes {
            collect(&shape.shape, shape.clip_rect, &mut circles);
        }
        let mut centers: Vec<Pos2> = Vec::new();
        for f in fields {
            let fill = srgb(of_hex(chips()[f.ground].rgb));
            let inner = srgb(of_hex(f.center));
            let mut hits: Vec<_> = circles
                .iter()
                .filter_map(|&(at, r, c)| {
                    (r >= 26.0
                        && c == fill
                        && !centers.contains(&at)
                        && circles.iter().any(|&(p, t, d)| p == at && d == inner && (t / r - ratio).abs() < 1e-5))
                    .then_some(at)
                })
                .collect();
            hits.sort_by(|a, b| a.x.total_cmp(&b.x));
            centers.push(*hits.first().expect("real context field fills"));
        }
        assert_eq!(centers.len(), 2);
        assert!(centers[0].x < centers[1].x);
        assert!((centers[0].y - centers[1].y).abs() < 1e-5);
    }

    #[test]
    fn munsell_native_context_and_appearance_are_non_committing() {
        let (ctx, mut look, mut drop) =
            (Context::default(), crate::look::Look::default(), crate::colour_drop::ColourDrop::default());
        crate::look::install_fonts(&ctx);
        let session = CanvasSession::new(64, 64);
        let mut colours = Colours { mode: Mode::Munsell, ..Default::default() };
        let current = 0x35547B;
        colours.set_rgb(&session, current);
        session.set_brush_opacity(0.37);
        let opacity = session.info().opacity;
        let initial_brush = session.color();
        let initial_history = colours.history.colours();
        let initial_palettes = colours.palettes.list();
        colours.panel_shown(true);
        let button = Rect::from_min_size(pos2(1000.0, 10.0), vec2(40.0, 40.0));
        let mut history = true;
        let mut step = 0;
        let mut frame = |colours: &mut Colours, events: Vec<Event>| {
            let mut shown = Rect::NOTHING;
            step += 1;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 850.0))),
                time: Some(f64::from(step) / 60.0),
                events,
                ..RawInput::default()
            };
            let mut output = ctx.run_ui(raw, |ui| {
                shown = colours.show(ui.ctx(), &mut look, &session, &mut drop, button, &mut history, &mut Vec::new());
            });
            output.textures_delta.clear();
            (crate::panel::body(shown), output.shapes)
        };
        let (body, _) = frame(&mut colours, vec![]);
        frame(&mut colours, vec![]);
        let study_at = pos2(body.right() - 8.0 - 28.0, body.top() + HEADER_HEIGHT + 2.0 + 67.5);
        frame(&mut colours, pointer(study_at, true));
        frame(&mut colours, pointer(study_at, false));
        frame(&mut colours, vec![]);
        assert!(colours.munsell.study.open);
        colours.munsell.study.query = "5G 5/2".to_owned();
        let find = colours.munsell.study.find_rect.unwrap().center();
        frame(&mut colours, pointer(find, true));
        frame(&mut colours, pointer(find, false));
        frame(&mut colours, vec![]);
        let ground = lookup_notation("5G 5/2").unwrap();
        assert_eq!(colours.munsell.candidate, Some(ground));
        let area = Rect::from_min_size(
            pos2(body.left() + 8.0, body.top() + HEADER_HEIGHT + 2.0),
            vec2(body.width() - 16.0, 440.0),
        );
        let context = pos2(area.left() + area.width() / 6.0, area.top() + 68.0);
        let appearance_at = pos2(area.left() + area.width() / 2.0, area.top() + 68.0);
        frame(&mut colours, pointer(context, true));
        frame(&mut colours, pointer(context, false));
        frame(&mut colours, vec![]);
        assert!(colours.munsell.study.view == super::super::StudyView::Context);
        let assign = colours.munsell.study.context.hits.assign_a.unwrap().center();
        frame(&mut colours, pointer(assign, true));
        frame(&mut colours, pointer(assign, false));
        frame(&mut colours, vec![]);
        assert_eq!(colours.munsell.study.context.a, Some(ground));
        // The next genuine Find changes only the candidate, retaining
        // the separately selected actual chromatic ground.
        colours.munsell.study.query = "5R 5/2".to_owned();
        frame(&mut colours, pointer(find, true));
        frame(&mut colours, pointer(find, false));
        let (_, shapes) = frame(&mut colours, vec![]);
        let candidate = lookup_notation("5R 5/2").unwrap();
        assert_eq!(colours.munsell.candidate, Some(candidate));
        let cand_rgb = chips()[candidate].rgb;
        assert_ne!(cand_rgb, current);
        let state = &colours.munsell.study.context;
        let samples = state.samples(current, cand_rgb).unwrap();
        assert_eq!(samples[0].ground, ground);
        assert_ne!(samples[0].ground, samples[1].ground);
        assert_eq!((samples[0].center, samples[1].center), (cand_rgb, cand_rgb));
        verify_plate(&shapes, samples, state.size.ratio());
        let pair = state.hits.pair.unwrap().center();
        frame(&mut colours, pointer(pair, true));
        frame(&mut colours, pointer(pair, false));
        let common = colours.munsell.study.context.hits.common.unwrap().center();
        frame(&mut colours, pointer(common, true));
        frame(&mut colours, pointer(common, false));
        let (_, shapes) = frame(&mut colours, vec![]);
        let state = &colours.munsell.study.context;
        let samples = state.samples(current, cand_rgb).unwrap();
        assert_eq!((samples[0].center, samples[1].center), (current, cand_rgb));
        assert_eq!(samples[0].ground, samples[1].ground);
        verify_plate(&shapes, samples, state.size.ratio());
        let neutral = state.hits.neutral.unwrap().center();
        frame(&mut colours, pointer(neutral, true));
        frame(&mut colours, pointer(neutral, false));
        let (_, shapes) = frame(&mut colours, vec![]);
        let state = &colours.munsell.study.context;
        let samples = state.samples(current, cand_rgb).unwrap();
        assert_eq!(samples[0].ground, neutral_index(50).unwrap());
        verify_plate(&shapes, samples, state.size.ratio());
        frame(&mut colours, pointer(appearance_at, true));
        frame(&mut colours, pointer(appearance_at, false));
        frame(&mut colours, vec![]);
        assert!(colours.munsell.study.view == super::super::StudyView::Appearance);
        let before = colours.munsell.study.appearance.cache.unwrap();
        assert_eq!((before.0, before.1), (current, cand_rgb));
        let dark = colours.munsell.study.appearance.dark_rect.unwrap().center();
        frame(&mut colours, pointer(dark, true));
        frame(&mut colours, pointer(dark, false));
        frame(&mut colours, vec![]);
        let state = &colours.munsell.study.appearance;
        assert_eq!(state.conditions.surround, Surround::Dark);
        let after = state.cache.unwrap();
        assert_eq!((after.0, after.1), (before.0, before.1));
        assert_ne!(after.3, before.3);
        assert_eq!(after.3, [appearance(current, state.conditions), appearance(cand_rgb, state.conditions)]);
        assert_eq!(colours.munsell.candidate, Some(candidate));
        assert_eq!(to_hex(colours.rgb()), current);
        assert_eq!(session.color(), initial_brush);
        assert_eq!(session.info().opacity, opacity);
        assert_eq!(colours.history.colours(), initial_history);
        assert_eq!(colours.palettes.list(), initial_palettes);
    }
}
