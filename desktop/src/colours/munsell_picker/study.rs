//! Painter-oriented studies of exact tabulated Munsell references.
//! Neither a ramp nor the comparative neutral backing is a mixing formula.
//! All picks remain staged; the original Munsell Use action owns commitment.
use std::sync::Arc;

use egui::{Align2, Color32, Id, Key, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use menrva_core::{
    NativeAtlasStudyReference, NativeAtlasStudyRoute, NativeAtlasTarget, Palettes,
    munsell::{
        MunsellChip, Reference, chips, display_difference, hue_label, lookup_notation, lower_chroma_in_gamut,
        nearest_in_gamut_reference, nearest_index, notation, reference_indices,
    },
    tr,
};

use super::{FOOTER, MunsellPicker, control, describe, outline};
use crate::colours::{MODEL_BUTTON, of_hex, srgb};
use crate::look::{Weight, argb, text_in};
use crate::panel::PANEL_TITLE;

mod estimate;
mod hue_paths;
mod lab;
mod measurement;
pub(crate) use measurement::{
    NumericRefusal, SetupRefusal, numeric_field_with_limit_width, setup_field_with_width, setup_value_refusal,
};
mod notation_edit;
mod path;
mod shadow;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum StudyView {
    #[default]
    Compare,
    Value,
    Chroma,
    Hue,
    Context,
    Appearance,
    Path,
    Measurement,
    Shadow,
}
impl StudyView {
    fn reference(self) -> Option<Reference> {
        match self {
            Self::Compare | Self::Context | Self::Appearance | Self::Path | Self::Measurement | Self::Shadow => None,
            Self::Value => Some(Reference::Value),
            Self::Chroma => Some(Reference::Chroma),
            Self::Hue => Some(Reference::Hue),
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::Compare => tr("Compare"),
            Self::Value => tr("Value"),
            Self::Chroma => tr("Chroma"),
            Self::Hue => tr("Hue"),
            Self::Context => tr("Context Lab"),
            Self::Appearance => tr("Appearance"),
            Self::Path => tr("Path"),
            Self::Shadow => tr("Shadows"),
            Self::Measurement => tr("Measurements"),
        }
    }
    fn description(self) -> &'static str {
        match self {
            Self::Compare => tr("Compare the displayed colors on one neutral backing."),
            Self::Value => tr("Same hue and chroma · increasing value"),
            Self::Chroma => tr("Same hue and value · increasing chroma"),
            Self::Hue => tr("Same value and chroma · ordered hue circle"),
            Self::Context => tr("Controlled local color-context comparison."),
            Self::Appearance => tr("Hypothetical CAM16 viewing conditions."),
            Self::Path => tr("Discrete color paths and area studies."),
            Self::Shadow => tr("Common neutral intensity and independent artist value/chroma."),
            Self::Measurement => tr("User-declared numerical colorimetry comparisons."),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Backing {
    Dark,
    #[default]
    Mid,
    Light,
    Match,
}
impl Backing {
    fn value(self, candidate: &MunsellChip) -> u8 {
        match self {
            Self::Dark => 20,
            Self::Mid => 50,
            Self::Light => 80,
            Self::Match => candidate.value_tenths,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Dark => "N 2/",
            Self::Mid => "N 5/",
            Self::Light => "N 8/",
            Self::Match => tr("Same V"),
        }
    }
}

#[derive(Clone, Copy)]
struct GamutAlternatives {
    index: usize,
    lower: Option<usize>,
    nearest: Option<(usize, f64)>,
}

#[derive(Default)]
pub(super) struct StudyState {
    pub(super) open: bool,
    view: StudyView,
    query: String,
    notation_refusal: Option<notation_edit::Refusal>,
    invalid: bool,
    backing: Backing,
    receipt: Option<String>,
    references: Option<(usize, Reference, Vec<usize>)>,
    difference: Option<(u32, u32, f64)>,
    current_reference: CurrentReference,
    alternatives: Option<GamutAlternatives>,
    context: lab::ContextState,
    hue_paths: hue_paths::State,
    appearance: lab::AppearanceState,
    path: path::PathState,
    shadow: shadow::ShadowState,
    measurement: measurement::MeasurementState,
    estimate: estimate::EstimateState,
    #[cfg(test)]
    save_rect: Option<Rect>,
    #[cfg(test)]
    find_rect: Option<Rect>,
    #[cfg(test)]
    query_rect: Option<Rect>,
    #[cfg(test)]
    query_id: Option<Id>,
}

impl StudyState {
    pub(super) fn reset_current_reference(&mut self) {
        self.current_reference = CurrentReference::default();
    }

    pub(super) fn candidate_changed(&mut self, index: Option<usize>) {
        self.query = index.and_then(|i| chips().get(i)).map(notation).unwrap_or_default();
        self.invalid = false;
        self.notation_refusal = None;
        self.receipt = None;
        self.references = None;
        self.alternatives = None;
    }

    fn references(&mut self, index: usize, kind: Reference) -> Vec<usize> {
        if self.references.as_ref().is_none_or(|(i, k, _)| *i != index || *k != kind) {
            self.references = Some((index, kind, reference_indices(index, kind)));
        }
        self.references.as_ref().map(|(_, _, v)| v.clone()).unwrap_or_default()
    }

    fn display_delta(&mut self, current: u32, candidate: u32) -> f64 {
        if let Some((a, b, d)) = self.difference
            && (a, b) == (current, candidate)
        {
            return d;
        }
        let d = display_difference(current, candidate);
        self.difference = Some((current, candidate, d));
        d
    }

    fn gamut(&mut self, index: usize) -> GamutAlternatives {
        if let Some(a) = self.alternatives
            && a.index == index
        {
            return a;
        }
        let a = GamutAlternatives {
            index,
            lower: lower_chroma_in_gamut(index),
            nearest: nearest_in_gamut_reference(index),
        };
        self.alternatives = Some(a);
        a
    }
}

type ManagedMatch = (Arc<NativeAtlasStudyReference>, Option<usize>);

#[derive(Default)]
struct CurrentReference {
    managed: bool,
    // Target/profile change resets this state through follow_target_turn.
    // The exact snapshot and input code own one detached CMS result.
    cache: Option<(u32, Option<ManagedMatch>)>,
    #[cfg(test)]
    buttons: [Option<Rect>; 2],
    #[cfg(test)]
    copy: Option<Rect>,
}
#[derive(Clone)]
struct StudyCurrent {
    rgb: u32,
    nearest: Option<usize>,
    // Shared exact admitted sample, without cloning ICC source bytes or
    // allocating a new profile description on every rendered frame.
    managed: Option<Arc<NativeAtlasStudyReference>>,
}

fn reference_route(route: NativeAtlasStudyRoute) -> &'static str {
    match route {
        NativeAtlasStudyRoute::BuiltinRgb { outside_srgb: false } => {
            tr("Built-in D65 matrix · inside sRGB (matrix guard)")
        }
        NativeAtlasStudyRoute::BuiltinRgb { outside_srgb: true } => tr("Outside sRGB encoding · clipped preview"),
        NativeAtlasStudyRoute::OwnedRgbIcc => tr("Owned RGB ICC, direct D50 PCS · gamut unestablished"),
        NativeAtlasStudyRoute::PressIcc => tr("Press ICC round-trip, direct D50 PCS · gamut unestablished"),
    }
}
fn current_receipt(sample: &NativeAtlasStudyReference) -> String {
    // Canonical study report; translated interface labels do not become
    // a new color identity.
    let route = match sample.route {
        NativeAtlasStudyRoute::BuiltinRgb { outside_srgb: false } => {
            "Built-in D65 RGB matrix; within sRGB encoding (matrix guard)" // i18n: literal — canonical receipt.
        } // i18n: literal — canonical receipt.
        NativeAtlasStudyRoute::BuiltinRgb { outside_srgb: true } => {
            "Built-in D65 RGB matrix; outside sRGB encoding, clipped" // i18n: literal — canonical receipt.
        } // i18n: literal — canonical receipt.
        NativeAtlasStudyRoute::OwnedRgbIcc => "Owned RGB ICC, direct D50 PCS; gamut unestablished", // i18n: literal — canonical receipt.
        NativeAtlasStudyRoute::PressIcc => "Press ICC round-trip, direct D50 PCS; gamut unestablished", // i18n: literal — canonical receipt.
    };
    let mut receipt = format!(
        // i18n: literal — canonical clipboard receipt.
        "Encoded current RGB: #{:06X}\nOwned profile: {}\nRoute: {route}\nNominal sRGB reference: #{:06X}\n",
        sample.encoded_rgb, sample.profile, sample.srgb
    ); // i18n: literal — canonical receipt.
    if let Some(([x, y, z], media)) = sample.icc_whites() {
        receipt.push_str(&format!(
            "ICC PCS white XYZ (D50, Y=1): {x} {y} {z}\n", // i18n: literal — canonical receipt.
        ));
        if let Some([x, y, z]) = media {
            receipt.push_str(&format!(
                "ICC media-white XYZ tag (raw): {x} {y} {z}\n", // i18n: literal — canonical receipt.
            ));
        } else {
            receipt.push_str("ICC media-white XYZ tag (raw): unavailable (no admitted XYZ tag)\n"); // i18n: literal — canonical receipt.
        }
        if let Some(sha) = sample.icc_sha256() {
            receipt.push_str(&format!("Owned ICC SHA-256: {sha}\n")); // i18n: literal — canonical receipt.
        }
        if sample.uses_white_override() {
            receipt.push_str(
                "Nominal display-white rule: encoded white shown as #FFFFFF, not the converted PCS value.\n", // i18n: literal — canonical receipt.
            );
        }
        receipt.push_str(
            "ICC whites are profile references, not the model adopted white or a measured screen/paper white.\n", // i18n: literal — canonical receipt.
        );
    } else {
        receipt.push_str("ICC PCS white: not used (built-in D65 RGB matrix).\n"); // i18n: literal — canonical receipt.
    }
    receipt.push_str(
        "Reference code only; not a calibrated monitor/press proof, gamut measurement, or paint conversion. ICC direct sample can differ from interpolated display LUT.", // i18n: literal — canonical receipt.
    );
    receipt
}
impl CurrentReference {
    fn show(
        &mut self,
        ui: &mut Ui,
        width: f32,
        base: Id,
        raw: u32,
        raw_nearest: Option<usize>,
        target: Option<&NativeAtlasTarget>,
    ) -> Option<StudyCurrent> {
        #[cfg(test)]
        {
            self.buttons = [None; 2];
            self.copy = None;
        }
        if target.is_some() {
            let r = row(ui, width, 26.);
            let w = (r.width() - 2.) * 0.5;
            for (i, managed, title) in [(0, false, tr("Encoded as sRGB")), (1, true, tr("Managed reference"))] {
                let button = Rect::from_min_size(pos2(r.left() + i as f32 * (w + 2.), r.top()), vec2(w, r.height()));
                #[cfg(test)]
                {
                    self.buttons[i] = Some(button);
                }
                let id = base.with(("current basis", i)); // i18n: literal — stable widget identity.
                let hint = if managed {
                    tr("Study only: use actual owned artwork RGB or press profile to form a nominal sRGB reference.")
                } else {
                    tr("Study the encoded numbers as sRGB without profile conversion.")
                };
                if control(ui, button, id, title, self.managed == managed, true).on_hover_text(hint).clicked() {
                    self.managed = managed;
                }
            }
        } else {
            // No color profile is attributed to a mask's scalar code.
            self.managed = false;
            self.cache = None;
        }
        if !self.managed {
            if target.is_none() {
                line(ui, width, 17., tr("Encoded current numbers shown as nominal sRGB."), 10.5, Weight::Regular);
            }
            return Some(StudyCurrent { rgb: raw, nearest: raw_nearest, managed: None });
        }
        if self.cache.as_ref().is_none_or(|(old, _)| *old != raw) {
            let result = target.and_then(|t| t.study_reference(raw)).map(|r| {
                let nearest = nearest_index(r.srgb);
                (Arc::new(r), nearest)
            });
            self.cache = Some((raw, result));
        }
        let Some((sample, nearest)) = self.cache.as_ref().and_then(|(_, r)| r.as_ref()) else {
            line(ui, width, 17., tr("Managed current reference unavailable for this profile."), 10.5, Weight::Medium);
            line(ui, width, 17., tr("Use Encoded as sRGB to study without profile conversion."), 10.5, Weight::Regular);
            return None;
        };
        let source = format!("{}: {}", tr("Owned profile"), sample.profile);
        let r = row(ui, width, 17.);
        label(ui, r, &source, 10.5, Weight::Medium);
        ui.interact(r, base.with("owned study profile"), Sense::hover()).on_hover_text(source); // i18n: literal — stable widget identity.
        line(
            ui,
            width,
            17.,
            &format!("#{:06X} → #{:06X} sRGB", sample.encoded_rgb, sample.srgb),
            10.5,
            Weight::Regular,
        ); // i18n: literal — numerical code route.
        let status = reference_route(sample.route);
        let r = row(ui, width, 17.);
        label(ui, r, status, 10.5, Weight::Regular);
        ui.interact(r, base.with("managed route"), Sense::hover()).on_hover_text(status); // i18n: literal — stable widget identity.
        let note = tr("Nominal reference; ICC direct samples may differ from the display LUT.");
        let r = row(ui, width, 17.);
        label(ui, r, note, 10.5, Weight::Regular);
        ui.interact(r, base.with("managed note"), Sense::hover()).on_hover_text(note); // i18n: literal — stable widget identity.
        let r = row(ui, width, 26.);
        #[cfg(test)]
        {
            self.copy = Some(r);
        }
        let id = base.with("copy current reference"); // i18n: literal — stable widget identity.
        if control(ui, r, id, tr("Copy current reference"), false, true).clicked() {
            ui.ctx().copy_text(current_receipt(sample));
        }
        Some(StudyCurrent { rgb: sample.srgb, nearest: *nearest, managed: Some(sample.clone()) })
    }
}

fn neutral(value: u8) -> Option<&'static MunsellChip> {
    chips().iter().find(|c| c.hue.is_none() && c.value_tenths == value)
}

fn tsv(references: &[usize]) -> String {
    let mut out = String::from("Munsell\tDisplay sRGB HEX\tStatus\n");
    for index in references {
        if let Some(c) = chips().get(*index) {
            out.push_str(&format!(
                "{}\t#{:06X}\t{}\n",
                notation(c),
                c.rgb,
                if c.in_gamut { "sRGB approximation" } else { "outside sRGB; clipped preview" }
            ));
        }
    }
    out
}

fn row(ui: &mut Ui, width: f32, height: f32) -> Rect {
    ui.allocate_exact_size(vec2(width, height), Sense::hover()).0
}
fn label(ui: &Ui, rect: Rect, message: &str, size: f32, weight: Weight) {
    text_in(
        ui.painter(),
        rect.left_center() + vec2(2.0, 0.0),
        Align2::LEFT_CENTER,
        message,
        size,
        weight,
        argb(PANEL_TITLE),
        rect.width() - 4.0,
    );
}
fn line(ui: &mut Ui, width: f32, height: f32, message: &str, size: f32, weight: Weight) {
    let r = row(ui, width, height);
    label(ui, r, message, size, weight);
}
fn value_text(value: u8) -> String {
    if value.is_multiple_of(10) { (value / 10).to_string() } else { format!("{}.{}", value / 10, value % 10) }
}
fn rgb_label(rgb: u32) -> String {
    let [r, g, b] = [16, 8, 0].map(|shift| (rgb >> shift) & 255);
    format!("RGB {r} {g} {b}")
}
fn mark_outside(ui: &Ui, r: Rect) {
    for (a, b) in [
        (r.left_top() + vec2(3.0, 3.0), r.right_bottom() - vec2(3.0, 3.0)),
        (r.right_top() + vec2(-3.0, 3.0), r.left_bottom() + vec2(3.0, -3.0)),
    ] {
        ui.painter().line_segment([a, b], Stroke::new(3.0, Color32::BLACK));
        ui.painter().line_segment([a, b], Stroke::new(1.0, Color32::WHITE));
    }
}

impl MunsellPicker {
    pub(super) fn open_study(&mut self) {
        self.study.open = true;
        self.study.candidate_changed(self.candidate);
    }

    fn study_jump(&mut self, index: usize) {
        let Some(chip) = chips().get(index) else {
            return;
        };
        self.hue = chip.hue;
        if let Some(h) = self.hue {
            self.family = h / 4;
        }
        self.candidate = Some(index);
        self.reveal = true;
        self.study.candidate_changed(Some(index));
    }

    fn lookup(&mut self) {
        if self.study.notation_refusal.is_some() {
            return;
        }
        if let Some(index) = lookup_notation(&self.study.query) {
            self.study_jump(index);
        } else {
            self.study.invalid = true;
        }
    }

    pub(super) fn show_study(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        rgb: u32,
        palettes: &Palettes,
        target: Option<&NativeAtlasTarget>,
    ) -> Option<u32> {
        let base = ui.scope_id().with("munsell study");
        #[cfg(test)]
        {
            self.study.save_rect = None;
        }
        let query = Rect::from_min_size(rect.min, vec2(rect.width() - 104.0, 26.0));
        let find = Rect::from_min_size(pos2(query.right() + 2.0, rect.top()), vec2(46.0, 26.0));
        let back = Rect::from_min_size(pos2(find.right() + 2.0, rect.top()), vec2(54.0, 26.0));
        if control(ui, back, base.with("atlas"), tr("Atlas"), false, true).clicked() {
            self.study.open = false;
            self.reveal = true;
            return None;
        }
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        let query_id = base.with("notation");
        let edit = notation_edit::edit(
            ui,
            notation_edit::Layout::Find(query),
            query_id,
            &mut self.study.query,
            &mut self.study.notation_refusal,
        );
        let admitted = self.study.notation_refusal.is_none();
        if edit.changed() && admitted {
            self.study.invalid = false;
        }
        #[cfg(test)]
        {
            self.study.find_rect = Some(find);
            self.study.query_rect = Some(query);
            self.study.query_id = Some(query_id);
        }
        if control(ui, find, base.with("find"), tr("Find"), false, admitted).clicked()
            || admitted && enter && (edit.has_focus() || edit.lost_focus())
        {
            self.lookup();
        }
        edit.on_hover_text(if admitted {
            tr("Exact notation, for example 5R 4/6 or N 5/.")
        } else {
            tr("Complete edit refused. Replace or edit the retained text to retry.")
        });
        let w = rect.width() / 4.0;
        for (i, view) in
            [StudyView::Compare, StudyView::Value, StudyView::Chroma, StudyView::Hue].into_iter().enumerate()
        {
            let r = Rect::from_min_size(pos2(rect.left() + w * i as f32, rect.top() + 28.0), vec2(w - 1.0, 26.0));
            if control(ui, r, base.with(("view", i)), view.title(), self.study.view == view, true).clicked() {
                self.study.view = view;
                self.study.receipt = None;
            }
        }
        let w = rect.width() / 3.0;
        for (i, view) in [StudyView::Context, StudyView::Appearance, StudyView::Path].into_iter().enumerate() {
            let r = Rect::from_min_size(pos2(rect.left() + w * i as f32, rect.top() + 55.0), vec2(w - 1.0, 26.0));
            if control(ui, r, base.with(("lab view", i)), view.title(), self.study.view == view, true).clicked() {
                self.study.view = view;
                self.study.receipt = None;
            }
        }
        // Preserve the first two rows' native hit rectangles. A third row
        // leaves adequate width for actual scientific child labels in compact mode.
        let w = rect.width() / 2.0;
        for (i, view) in [StudyView::Measurement, StudyView::Shadow].into_iter().enumerate() {
            let r = Rect::from_min_size(pos2(rect.left() + w * i as f32, rect.top() + 82.0), vec2(w - 1.0, 26.0));
            if control(ui, r, base.with(("extra study view", i)), view.title(), self.study.view == view, true).clicked()
            {
                self.study.view = view;
                self.study.receipt = None;
            }
        }
        let status =
            self.study.notation_refusal.map(notation_edit::Refusal::message).or_else(|| {
                self.study.invalid.then(|| tr("No exact chip in this atlas; candidate unchanged.").to_owned())
            });
        let status_height = if status.is_some() { 20.0 } else { 0.0 };
        if let Some(message) = status {
            let r = Rect::from_min_size(pos2(rect.left(), rect.top() + 109.0), vec2(rect.width(), 20.0));
            label(ui, r, &message, 11.0, Weight::Medium);
        }
        let top = rect.top() + 110.0 + status_height;
        let body =
            Rect::from_min_max(pos2(rect.left(), top), pos2(rect.right(), (rect.bottom() - FOOTER).max(top + 20.0)));
        let Some(index) = self.candidate else {
            return self.footer(ui, rect, base);
        };
        ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(body));
            egui::ScrollArea::vertical()
                .id_salt(base.with(("reference scroll", self.study.view.title())))
                .max_height(body.height())
                .max_width(body.width())
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let width = (body.width() - 8.0).max(100.0);
                    if let Some(kind) = self.study.view.reference() {
                        self.ramp(ui, width, base, index, kind, palettes);
                    } else {
                        let current = if matches!(
                            self.study.view,
                            StudyView::Compare | StudyView::Context | StudyView::Appearance
                        ) {
                            let Some(current) = self.study.current_reference.show(
                                ui,
                                width,
                                base,
                                rgb,
                                self.closest.map(|(i, _)| i),
                                target,
                            ) else {
                                return;
                            };
                            current
                        } else {
                            StudyCurrent { rgb, nearest: self.closest.map(|(i, _)| i), managed: None }
                        };
                        match self.study.view {
                            StudyView::Context => self.context_lab(ui, width, base, index, current.rgb),
                            StudyView::Appearance => {
                                self.appearance_lab(ui, width, base, index, current.rgb, current.managed.as_deref())
                            }
                            StudyView::Path => self.study.path.show(ui, index, palettes),
                            StudyView::Shadow => self.study.shadow.show(ui, index),
                            StudyView::Measurement => {
                                // Separate tool within the existing measurements subsection:
                                // no fourth header row or loss of compact scrollable body.
                                ui.horizontal_wrapped(|ui| {
                                    ui.selectable_value(&mut self.study.estimate.open, false, "Measurements");
                                    ui.selectable_value(&mut self.study.estimate.open, true, "Local estimate");
                                });
                                if self.study.estimate.open {
                                    self.study.estimate.show(ui, index);
                                } else {
                                    self.study.measurement.show(ui, index);
                                }
                            }
                            _ => self.compare(ui, width, base, index, current),
                        }
                    }
                });
        });
        self.footer(ui, rect, base)
    }

    fn compare(&mut self, ui: &mut Ui, width: f32, base: Id, index: usize, current: StudyCurrent) {
        let rgb = current.rgb;
        let Some(chip) = chips().get(index) else {
            return;
        };
        let w = width / 4.0;
        let r = row(ui, width, 26.0);
        for (i, choice) in [Backing::Dark, Backing::Mid, Backing::Light, Backing::Match].into_iter().enumerate() {
            let at = Rect::from_min_size(pos2(r.left() + i as f32 * w, r.top()), vec2(w - 1.0, 25.0));
            if control(ui, at, base.with(("backing", i)), choice.label(), self.study.backing == choice, true).clicked()
            {
                self.study.backing = choice;
            }
        }
        // Actual neutral atlas chips, not HSV brightness or a generic
        // grayscale filter. The backing is display-only.
        let requested = self.study.backing.value(chip);
        let Some(back) = neutral(requested).or_else(|| neutral(50)) else {
            return;
        };
        let plate = row(ui, width, 68.0);
        ui.painter().rect_filled(plate, 4, srgb(of_hex(back.rgb)));
        let colors = plate.shrink2(vec2(12.0, 14.0));
        let left = Rect::from_min_max(colors.min, pos2(colors.center().x, colors.bottom()));
        let right = Rect::from_min_max(pos2(colors.center().x, colors.top()), colors.max);
        ui.painter().rect_filled(left, 0, srgb(of_hex(rgb)));
        ui.painter().rect_filled(right, 0, srgb(of_hex(chip.rgb)));
        if !chip.in_gamut {
            let corner = Rect::from_min_size(right.right_top() - vec2(22.0, 0.0), vec2(22.0, 22.0));
            mark_outside(ui, corner);
        }
        let h = row(ui, width, 16.0);
        let half = h.width() / 2.0;
        label(ui, Rect::from_min_size(h.min, vec2(half, 16.0)), tr("Current"), 11.0, Weight::Medium);
        label(
            ui,
            Rect::from_min_size(pos2(h.center().x, h.top()), vec2(half, 16.0)),
            tr("Candidate"),
            11.0,
            Weight::Medium,
        );
        let codes = row(ui, width, 16.0);
        label(ui, Rect::from_min_size(codes.min, vec2(half, 16.0)), &format!("#{rgb:06X}"), 13.0, Weight::Medium);
        let hex = format!("#{:06X}", chip.rgb);
        label(
            ui,
            Rect::from_min_size(pos2(codes.center().x, codes.top()), vec2(half, 16.0)),
            &hex,
            13.0,
            Weight::Medium,
        );
        let rgb_row = row(ui, width, 16.0);
        label(ui, Rect::from_min_size(rgb_row.min, vec2(half, 16.0)), &rgb_label(rgb), 11.0, Weight::Regular);
        label(
            ui,
            Rect::from_min_size(pos2(rgb_row.center().x, rgb_row.top()), vec2(half, 16.0)),
            &rgb_label(chip.rgb),
            11.0,
            Weight::Regular,
        );
        let delta = self.study.display_delta(rgb, chip.rgb);
        let status =
            if chip.in_gamut { tr("sRGB reference codes ΔE00") } else { tr("Current vs clipped preview ΔE00") };
        line(ui, width, 19.0, &format!("{status}: {delta:.2}"), 12.0, Weight::Medium);
        line(ui, width, 19.0, &format!("{} {}", tr("Neutral backing"), notation(back)), 11.0, Weight::Regular);

        // Value isolation describes the actual nearest atlas coordinate of
        // the arbitrary current paint, not a claim of exact Munsell value.
        let current_neutral = current.nearest.and_then(|i| chips().get(i)).and_then(|c| neutral(c.value_tenths));
        let target_neutral = neutral(chip.value_tenths);
        let vrow = row(ui, width, 24.0);
        for (i, neutral) in [current_neutral, target_neutral].into_iter().enumerate() {
            let at = pos2(vrow.left() + i as f32 * half, vrow.top() + 1.0);
            if let Some(c) = neutral {
                let sw = Rect::from_min_size(at, vec2(22.0, 22.0));
                ui.painter().rect_filled(sw, 2, srgb(of_hex(c.rgb)));
                ui.painter().rect_stroke(sw, 2, Stroke::new(1.0, argb(PANEL_TITLE)), StrokeKind::Inside);
                label(
                    ui,
                    Rect::from_min_size(at + vec2(24.0, 0.0), vec2(half - 24.0, 22.0)),
                    &notation(c),
                    11.0,
                    Weight::Medium,
                );
            }
        }
        let basis = if current.managed.is_some() {
            tr("Nearest sRGB reference vs candidate: neutral values only")
        } else {
            tr("Nearest-current vs candidate: neutral values only")
        };
        line(ui, width, 18., basis, 10.5, Weight::Regular);
        let copy = row(ui, width, 26.0);
        if control(ui, copy, base.with("copy notation"), tr("Copy candidate notation"), false, true).clicked() {
            ui.ctx().copy_text(notation(chip));
        }

        if !chip.in_gamut {
            let alternatives = self.study.gamut(index);
            let lower_label = alternatives.lower.and_then(|i| chips().get(i)).map_or_else(
                || tr("No same-hue/value lower chroma in sRGB").to_owned(),
                |c| format!("{}: {}", tr("Lower C, same H/V"), notation(c)),
            );
            let ln = row(ui, width, 29.0);
            if control(ui, ln, base.with("lower chroma"), &lower_label, false, alternatives.lower.is_some()).clicked()
                && let Some(i) = alternatives.lower
            {
                self.study_jump(i);
            }
            let nearest_label = alternatives.nearest.and_then(|(i, d)| chips().get(i).map(|c| (c, d))).map_or_else(
                || tr("No displayable reference").to_owned(),
                |(c, d)| format!("{}: {} · ΔE00 {d:.2}", tr("Nearest in-gamut source"), notation(c)),
            );
            let nn = row(ui, width, 29.0);
            if control(ui, nn, base.with("gamut nearest"), &nearest_label, false, alternatives.nearest.is_some())
                .clicked()
                && let Some((i, _)) = alternatives.nearest
            {
                self.study_jump(i);
            }
            line(ui, width, 18.0, tr("Reference comparisons, not pigment mixing."), 10.5, Weight::Regular);
        }
    }

    fn ramp(&mut self, ui: &mut Ui, width: f32, base: Id, index: usize, kind: Reference, palettes: &Palettes) {
        let refs = self.study.references(index, kind);
        let title = self.study.view.description();
        line(ui, width, 18.0, title, 11.0, Weight::Medium);
        if let Some(anchor) = chips().get(index) {
            let h = anchor.hue.map(hue_label).unwrap_or("N");
            let v = value_text(anchor.value_tenths);
            let lock = match kind {
                Reference::Value => format!("H {h} · C {}", anchor.chroma),
                Reference::Chroma => format!("H {h} · V {v}"),
                Reference::Hue => format!("V {v} · C {}", anchor.chroma),
                _ => notation(anchor),
            };
            line(ui, width, 16.0, &lock, 11.0, Weight::Medium);
        }
        let displayable = refs.iter().filter(|i| chips().get(**i).is_some_and(|c| c.in_gamut)).count();
        let export = row(ui, width, 26.0);
        let w = (width - 4.0) / 2.0;
        let copy = Rect::from_min_size(export.min, vec2(w, 26.0));
        let save = Rect::from_min_size(pos2(export.left() + w + 4.0, export.top()), vec2(w, 26.0));
        if control(ui, copy, base.with("copy study"), tr("Copy study"), false, !refs.is_empty()).clicked() {
            ui.ctx().copy_text(tsv(&refs));
        }
        #[cfg(test)]
        {
            self.study.save_rect = Some(save);
        }
        if control(ui, save, base.with("save study"), tr("Save study"), false, displayable > 0).clicked() {
            self.study.receipt = Some(palettes.add_munsell_study(index, kind).map_or_else(
                || tr("Study could not be saved").to_owned(),
                |r| {
                    if let Some(message) = r.persistence_notice() {
                        message.to_owned()
                    } else if r.added {
                        format!(
                            "{} {} · {} {}\n{} {}",
                            tr("Palettes added:"),
                            r.palettes_added,
                            r.swatches_added,
                            tr("swatches"),
                            r.excluded_out_of_gamut,
                            tr("outside sRGB omitted")
                        )
                    } else {
                        format!(
                            "{} · {} {}\n{} {}",
                            tr("Already in palettes"),
                            r.swatches,
                            tr("swatches"),
                            r.excluded_out_of_gamut,
                            tr("outside sRGB omitted")
                        )
                    }
                },
            ));
        }
        let count = format!(
            "{} {} · {} {}",
            refs.len(),
            tr("actual references"),
            refs.len().saturating_sub(displayable),
            tr("outside sRGB")
        );
        line(ui, width, 16.0, &count, 11.0, Weight::Regular);
        if let Some(note) = self.study.receipt.as_deref() {
            for message in note.lines() {
                line(ui, width, 16.0, message, 10.5, Weight::Medium);
            }
        }
        if kind == Reference::Chroma {
            self.study.hue_paths.show(ui, width, base.with("equal-Y chroma paths"), index); // i18n: literal — stable widget identity.
        }
        if refs.is_empty() {
            line(ui, width, 24.0, tr("No tabulated references for this selection."), 11.0, Weight::Regular);
            return;
        }
        // Hue has forty real coordinate positions. Missing V/C at an
        // individual hue gets an unselectable labelled hole. Value and
        // chroma ladders use the core's exact ordered list, without filling
        // any absent coordinates.
        let slots: Vec<Option<usize>> = if kind == Reference::Hue {
            let mut slots = [None; 40];
            for &i in &refs {
                if let Some(h) = chips().get(i).and_then(|c| c.hue)
                    && let Some(slot) = slots.get_mut(usize::from(h))
                {
                    *slot = Some(i);
                }
            }
            slots.into_iter().collect()
        } else {
            refs.into_iter().map(Some).collect()
        };
        for (n, cells) in slots.chunks(4).enumerate() {
            let r = row(ui, width, 48.0);
            let w = r.width() / 4.0;
            for (col, item) in cells.iter().enumerate() {
                let pos = n * 4 + col;
                let tile =
                    Rect::from_min_size(pos2(r.left() + col as f32 * w, r.top()), vec2(w - 2.0, r.height() - 1.0));
                if self.study_tile(ui, tile, base.with(("reference", pos)), *item, kind, pos)
                    && let Some(i) = *item
                {
                    self.study_jump(i);
                }
            }
        }
    }

    fn study_tile(&self, ui: &Ui, rect: Rect, id: Id, index: Option<usize>, kind: Reference, pos: usize) -> bool {
        let chip = index.and_then(|i| chips().get(i));
        let selected = index.is_some() && self.candidate == index;
        let response = ui.interact(rect, id, if chip.is_some() { Sense::click() } else { Sense::hover() });
        let swatch = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - 17.0));
        let clicked = response.clicked() && chip.is_some();
        if let Some(c) = chip {
            ui.painter().rect_filled(swatch, 3, srgb(of_hex(c.rgb)));
            if !c.in_gamut {
                mark_outside(ui, swatch);
            }
            if selected || response.has_focus() {
                outline(ui, swatch);
            }
            let name = match kind {
                Reference::Hue => c.hue.map(hue_label).unwrap_or("N").to_owned(),
                Reference::Value => format!("V {}", value_text(c.value_tenths)),
                Reference::Chroma => format!("C {}", c.chroma),
                _ => notation(c),
            };
            text_in(
                ui.painter(),
                pos2(rect.center().x, rect.bottom() - 7.5),
                Align2::CENTER_CENTER,
                &name,
                11.0,
                Weight::Regular,
                argb(PANEL_TITLE),
                rect.width() - 3.0,
            );
            let full = describe(c, &notation(c));
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &full));
            response.on_hover_text(full);
        } else {
            ui.painter().rect_stroke(swatch, 3, Stroke::new(1.0, argb(MODEL_BUTTON)), StrokeKind::Inside);
            let hue = u8::try_from(pos).ok().map(hue_label).unwrap_or("?");
            text_in(
                ui.painter(),
                pos2(rect.center().x, rect.bottom() - 7.5),
                Align2::CENTER_CENTER,
                hue,
                11.0,
                Weight::Regular,
                argb(PANEL_TITLE),
                rect.width() - 3.0,
            );
            response.on_hover_text(format!("{hue}: {}", tr("No exact atlas chip here")));
        }
        clicked
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colours::{Colours, HEADER_HEIGHT, Mode, to_hex};
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};
    use menrva_core::CanvasSession;

    #[test]
    fn munsell_native_studio_measurement_extra_row_actual_click_in_compact_picker() {
        let file = std::env::temp_dir().join(format!("procraft-measurement-route-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let palettes = Palettes::open(file.to_string_lossy().into_owned());
        let prior = palettes.list();
        let default = palettes.default_palette();
        let current = 0x617999;
        let mut p = MunsellPicker::default();
        p.sync(current);
        p.open_study();
        let candidate = p.candidate;
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let area = Rect::from_min_size(pos2(16.0, 16.0), vec2(320.0, 430.0));
        let frame = |p: &mut MunsellPicker, events: Vec<Event>| {
            let mut applied = None;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(410.0, 500.0))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    applied = p.show(ui, area, current, palettes.as_ref());
                },
            );
            assert_eq!(applied, None);
            out.textures_delta.clear();
            out.shapes
        };
        frame(&mut p, vec![]);
        frame(&mut p, vec![]);
        let at = pos2(area.left() + area.width() * 0.25, area.top() + 95.0);
        frame(&mut p, pointer(at, true));
        frame(&mut p, pointer(at, false));
        let drawn = frame(&mut p, vec![]);
        fn heading(s: &egui::Shape) -> bool {
            match s {
                egui::Shape::Text(t) => t.galley.text() == "Measurement Lab",
                egui::Shape::Vec(children) => children.iter().any(heading),
                _ => false,
            }
        }
        assert!(p.study.view == StudyView::Measurement);
        assert!(drawn.iter().any(|s| heading(&s.shape)));
        fn find(s: &egui::Shape, words: &str) -> Option<Pos2> {
            match s {
                egui::Shape::Text(t) if t.galley.text() == words => Some(t.pos + t.galley.size() / 2.0),
                egui::Shape::Vec(children) => children.iter().find_map(|s| find(s, words)),
                _ => None,
            }
        }
        let at = drawn.iter().find_map(|s| find(&s.shape, "Local estimate")).expect("visible separate tool");
        frame(&mut p, pointer(at, true));
        frame(&mut p, pointer(at, false));
        let drawn = frame(&mut p, vec![]);
        assert!(p.study.estimate.open);
        assert!(drawn.iter().any(|s| find(&s.shape, "Local HVC ↔ xyY estimate").is_some()));
        assert_eq!(p.candidate, candidate);
        assert_eq!(p.current, Some(current));
        assert_eq!(palettes.list(), prior);
        assert_eq!(palettes.default_palette(), default);

        assert_eq!(p.candidate, candidate);
        assert_eq!(p.current, Some(current));
        assert_eq!(palettes.list(), prior);
        assert_eq!(palettes.default_palette(), default);
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn munsell_studio_exact_lookup_reference_axes_and_distinct_gamut_evidence() {
        let mut p = MunsellPicker::default();
        let current = 0x507392;
        p.sync(current);
        p.open_study();
        p.study.query = " 5r 5 / 2 ".into();
        p.lookup();
        let anchor = lookup_notation("5R 5/2").unwrap();
        assert_eq!(p.candidate, Some(anchor));
        assert_eq!(p.current, Some(current));
        assert_eq!(p.study.query, "5R 5/2");
        let c = &chips()[anchor];
        let chroma = p.study.references(anchor, Reference::Chroma);
        assert!(chroma.iter().all(|&i| chips()[i].hue == c.hue && chips()[i].value_tenths == c.value_tenths));
        let value = p.study.references(anchor, Reference::Value);
        assert!(value.iter().all(|&i| chips()[i].hue == c.hue && chips()[i].chroma == c.chroma));
        let hue = p.study.references(anchor, Reference::Hue);
        assert_eq!(hue.len(), 40);
        assert!(hue.iter().all(|&i| chips()[i].value_tenths == c.value_tenths && chips()[i].chroma == c.chroma));
        assert_eq!(hue.iter().map(|&i| chips()[i].hue.unwrap()).collect::<Vec<_>>(), (0u8..40).collect::<Vec<_>>());
        assert_eq!(tsv(&hue).lines().count(), 41);
        assert_eq!(neutral(Backing::Match.value(c)).unwrap().value_tenths, c.value_tenths);
        let delta = p.study.display_delta(current, c.rgb);
        assert_eq!(delta, display_difference(current, c.rgb));
        p.study.query = "5R 5.5/2".into();
        p.lookup();
        assert!(p.study.invalid);
        assert_eq!(p.candidate, Some(anchor));
        assert_eq!(p.current, Some(current));
        let bad = lookup_notation("10RP 1/12").unwrap();
        p.study_jump(bad);
        assert_eq!(p.chosen(false), None);
        let a = p.study.gamut(bad);
        let lower = a.lower.unwrap();
        let nearest = a.nearest.unwrap();
        assert!(chips()[lower].in_gamut && chips()[nearest.0].in_gamut);
        assert_eq!((chips()[lower].hue, chips()[lower].value_tenths), (chips()[bad].hue, chips()[bad].value_tenths));
        assert!(chips()[lower].chroma < chips()[bad].chroma);
        assert_eq!(
            tsv(&[bad]).lines().next_back().unwrap().split('\t').next_back(),
            Some("outside sRGB; clipped preview")
        );
        p.study_jump(lower);
        assert_eq!(p.candidate, Some(lower));
        assert_eq!(p.current, Some(current));
        assert_eq!(p.chosen(false), Some(chips()[lower].rgb));
    }

    fn pointer(at: Pos2, pressed: bool) -> Vec<Event> {
        vec![
            Event::PointerMoved(at),
            Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
        ]
    }

    #[test]
    fn munsell_native_managed_current_reference_study_is_opt_in_and_never_commits() {
        use menrva_engine::profile::Profile;
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let session = CanvasSession::new(32, 32);
        assert!(session.set_new_profile(Profile::DisplayP3.name().to_owned()));
        let raw = 0xA06040;
        let mut c = Colours { mode: Mode::Munsell, ..Colours::default() };
        c.set_rgb(&session, raw);
        session.set_brush_opacity(0.37);
        let before = (session.color(), session.info().opacity, session.edits(), c.history.colours(), c.palettes.list());
        let target = lookup_notation("5R 5/2").unwrap();
        let rect = Rect::from_min_size(pos2(20., 20.), vec2(340., 820.));
        let mut turn = 0;
        // No painter runs here. Keep each frame's actual uploads and frees
        // alongside the shape and clipboard checks.
        let mut texture_observations = Vec::new();
        let mut frame = |c: &mut Colours, events| {
            turn += 1;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(750., 1000.))),
                    time: Some(turn as f64 / 60.),
                    events,
                    ..Default::default()
                },
                |ui| {
                    // Exact docked/floating shared owner, including target
                    // generation, actual current code and final apply path.
                    if let Some(rgb) = c.show_munsell_owned(ui, rect, &session) {
                        c.set_rgb(&session, rgb);
                    }
                },
            );
            texture_observations
                .push((std::mem::take(&mut out.textures_delta.set), std::mem::take(&mut out.textures_delta.free)));
            assert!(out.textures_delta.is_empty());
            out
        };
        let _ = frame(&mut c, vec![]);
        let _ = frame(&mut c, vec![]);
        let nearest = c.munsell.closest;
        c.munsell.open_study();
        c.munsell.study_jump(target);
        let _ = frame(&mut c, vec![]);
        let _ = frame(&mut c, vec![]);
        assert!(!c.munsell.study.current_reference.managed);
        assert!(c.munsell.study.current_reference.cache.is_none());
        assert_eq!(c.munsell.study.difference.unwrap().0, raw);
        let managed = c.munsell.study.current_reference.buttons[1].unwrap().center();
        let _ = frame(&mut c, pointer(managed, true));
        let out = frame(&mut c, pointer(managed, false));
        let sample = match &c.munsell.study.current_reference.cache {
            Some((input, Some((sample, near)))) => {
                assert_eq!(*input, raw);
                assert_eq!(*near, nearest_index(0xAA5C38));
                sample.clone()
            }
            _ => panic!("actual owned current reference cache missing"),
        };
        assert_eq!(sample.srgb, 0xAA5C38);
        assert_eq!(sample.route, NativeAtlasStudyRoute::BuiltinRgb { outside_srgb: false });
        assert_eq!(
            c.munsell.study.difference,
            Some((sample.srgb, chips()[target].rgb, display_difference(sample.srgb, chips()[target].rgb)))
        );
        fn has_fill(shape: &egui::Shape, code: u32) -> bool {
            match shape {
                egui::Shape::Rect(r) => r.fill == srgb(of_hex(code)),
                egui::Shape::Circle(r) => r.fill == srgb(of_hex(code)),
                egui::Shape::Vec(children) => children.iter().any(|s| has_fill(s, code)),
                _ => false,
            }
        }
        assert!(out.shapes.iter().any(|s| has_fill(&s.shape, sample.srgb)));
        assert_eq!(c.munsell.closest, nearest);
        assert_eq!(c.munsell.current, Some(raw));
        assert_eq!(c.munsell.candidate, Some(target));
        let at = c.munsell.study.current_reference.copy.unwrap().center();
        let _ = frame(&mut c, pointer(at, true));
        let out = frame(&mut c, pointer(at, false));
        assert!(
            out.platform_output
                .commands
                .iter()
                .any(|v| matches!(v,egui::OutputCommand::CopyText(t) if t==&current_receipt(&sample)))
        );
        // Real Appearance and Context view buttons use the same selected
        // study basis; neither changes the original Atlas identity.
        let appearance = pos2(rect.center().x, rect.top() + 68.);
        let _ = frame(&mut c, pointer(appearance, true));
        let out = frame(&mut c, pointer(appearance, false));
        assert!(c.munsell.study.view == StudyView::Appearance);
        assert!(out.shapes.iter().any(|s| has_fill(&s.shape, sample.srgb)));
        let context = pos2(rect.left() + rect.width() / 6., rect.top() + 68.);
        let _ = frame(&mut c, pointer(context, true));
        let _ = frame(&mut c, pointer(context, false));
        assert!(c.munsell.study.view == StudyView::Context);
        // The actual Context first row follows the managed controls and
        // receipt button. Use the visible current/candidate button.
        let copy = c.munsell.study.current_reference.copy.unwrap();
        let pair = pos2(copy.left() + copy.width() * 0.75, copy.bottom() + 15.);
        let _ = frame(&mut c, pointer(pair, true));
        let out = frame(&mut c, pointer(pair, false));
        assert!(out.shapes.iter().any(|s| has_fill(&s.shape, sample.srgb)));
        assert_eq!(
            (session.color(), session.info().opacity, session.edits(), c.history.colours(), c.palettes.list()),
            before
        );
        assert_eq!(c.munsell.candidate, Some(target));
        let compare = pos2(rect.left() + rect.width() / 8., rect.top() + 41.);
        let _ = frame(&mut c, pointer(compare, true));
        let _ = frame(&mut c, pointer(compare, false));
        let nominal = c.munsell.study.current_reference.buttons[0].unwrap().center();
        let _ = frame(&mut c, pointer(nominal, true));
        let _ = frame(&mut c, pointer(nominal, false));
        assert_eq!(c.munsell.study.difference.unwrap().0, raw);
        assert!(!c.munsell.study.current_reference.managed);
        let managed = c.munsell.study.current_reference.buttons[1].unwrap().center();
        let _ = frame(&mut c, pointer(managed, true));
        let _ = frame(&mut c, pointer(managed, false));
        assert!(c.munsell.study.current_reference.managed);
        // Known profile change invalidates the scratch reference even
        // with same raw code; the new target can choose again.
        assert!(session.set_new_profile(Profile::Srgb.name().to_owned()));
        let _ = frame(&mut c, vec![]);
        assert!(!c.munsell.study.open && !c.munsell.study.current_reference.managed);
        assert!(c.munsell.study.current_reference.cache.is_none());
        assert_eq!(c.munsell.current, Some(raw));
        c.munsell.open_study();
        c.munsell.study_jump(target);
        let _ = frame(&mut c, vec![]);
        let use_at = c.munsell.use_rect.unwrap().center();
        let _ = frame(&mut c, pointer(use_at, true));
        let _ = frame(&mut c, pointer(use_at, false));
        assert_eq!(crate::colours::to_hex(c.rgb()), chips()[target].rgb);
        assert_eq!(session.color(), c.rgb().to_vec());

        // A real mask role must not be interpreted through the artwork
        // profile; the ordinary encoded code study remains available.
        let paint = session.layers().iter().find(|l| l.current && l.kind == menrva_core::LayerType::Paint).unwrap().id;
        let _mask = session.add_mask(paint).unwrap();
        c.follow_mask(&session, true);
        let _ = frame(&mut c, vec![]);
        c.munsell.open_study();
        c.munsell.study_jump(target);
        let _ = frame(&mut c, vec![]);
        assert_eq!(c.munsell.study.current_reference.buttons, [None; 2]);
        assert!(!c.munsell.study.current_reference.managed);
        assert_eq!(texture_observations.len(), turn as usize, "every frame's texture commands observed");
        assert!(texture_observations.iter().any(|(set, _)| !set.is_empty()), "actual texture updates observed");
        eprintln!("NATIVE MUNSELL MANAGED CURRENT REFERENCE ACTUAL STUDY, COPY, TARGET AND MASK CUSTODY EXECUTED");
    }

    #[test]
    fn munsell_native_exact_find_complete_paste_and_sticky_refusal() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let session = CanvasSession::new(32, 32);
        let mut colours = Colours { mode: Mode::Munsell, ..Colours::default() };
        let current = 0x35547B;
        colours.set_rgb(&session, current);
        session.set_brush_opacity(0.37);
        let palettes = colours.palettes.clone();
        let before = (session.color(), session.info().opacity, colours.history.colours(), palettes.list());
        colours.munsell.sync(current);
        colours.munsell.open_study();
        let initial = lookup_notation("5R 5/4").unwrap();
        colours.munsell.study_jump(initial);
        let mut turn = 0;
        // This real egui input fixture has no painter. Own every emitted
        // upload/free separately from TexturesDelta before observing state.
        let mut texture_observations = Vec::new();
        let mut frame = |colours: &mut Colours, events| {
            turn += 1;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(700., 1000.))),
                    time: Some(f64::from(turn) / 60.),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let _ = colours.munsell.show_study(
                        ui,
                        Rect::from_min_size(pos2(20., 20.), vec2(320., 800.)),
                        current,
                        &palettes,
                        None,
                    );
                },
            );
            texture_observations
                .push((std::mem::take(&mut out.textures_delta.set), std::mem::take(&mut out.textures_delta.free)));
            assert!(out.textures_delta.is_empty());
            out
        };
        let key =
            |k, pressed, modifiers| Event::Key { key: k, physical_key: Some(k), pressed, repeat: false, modifiers };
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        let select_all = || vec![key(Key::A, true, ctrl), key(Key::A, false, ctrl)];
        macro_rules! click {
            ($field:ident) => {{
                let at = colours.munsell.study.$field.unwrap().center();
                let _ = frame(&mut colours, pointer(at, true));
                frame(&mut colours, pointer(at, false))
            }};
        }
        let _ = frame(&mut colours, vec![]);
        let _ = frame(&mut colours, vec![]);
        let _ = click!(query_rect);
        let _ = frame(&mut colours, select_all());
        let _ = frame(&mut colours, vec![Event::Paste("N 5/".into())]);
        assert_eq!(colours.munsell.study.query, "N 5/");
        assert_eq!(colours.munsell.candidate, Some(initial));
        let _ = frame(&mut colours, select_all());
        let id = colours.munsell.study.query_id.unwrap();
        let selection = egui::TextEdit::load_state(&ctx, id).unwrap().cursor.char_range().unwrap();
        assert!(!selection.is_empty());
        let valid = format!("5R 5/2{}", " ".repeat(58));
        let malformed = format!("{valid}!");
        assert_eq!(valid.len(), menrva_core::munsell::NOTATION_MAX_BYTES);
        assert_eq!(malformed.len(), 65);
        let wanted = lookup_notation("5R 5/2").unwrap();
        assert_eq!(lookup_notation(&valid), Some(wanted));
        assert!(lookup_notation(&malformed).is_none());
        // Old char_limit(64) yielded the accepted prefix rather than the
        // complete invalid offer. The actual native edit must refuse it.
        let _ = frame(&mut colours, vec![Event::Paste(malformed)]);
        assert_eq!(colours.munsell.study.notation_refusal, Some(notation_edit::Refusal::Length(65)));
        assert_eq!(colours.munsell.study.query, "N 5/");
        assert_eq!(egui::TextEdit::load_state(&ctx, id).unwrap().cursor.char_range(), Some(selection));
        let _ =
            frame(&mut colours, vec![key(Key::Enter, true, Modifiers::NONE), key(Key::Enter, false, Modifiers::NONE)]);
        assert_eq!(colours.munsell.candidate, Some(initial), "Enter must not stage previous draft after a refusal");
        let _ = click!(find_rect);
        assert_eq!(colours.munsell.candidate, Some(initial), "Find must not stage a stale or truncated draft");
        let _ = click!(query_rect);
        let _ = frame(&mut colours, select_all());
        let _ = frame(&mut colours, vec![Event::Paste("é".repeat(33))]);
        assert_eq!(colours.munsell.study.notation_refusal, Some(notation_edit::Refusal::Length(66)));
        let _ = frame(&mut colours, vec![Event::Paste("N5/é".into())]);
        assert_eq!(colours.munsell.study.notation_refusal, Some(notation_edit::Refusal::NonAscii));
        let _ = frame(&mut colours, vec![Event::Paste("N\n5/".into())]);
        assert_eq!(colours.munsell.study.notation_refusal, Some(notation_edit::Refusal::Control));
        assert_eq!(colours.munsell.study.query, "N 5/");
        let _ = frame(&mut colours, vec![Event::Paste(valid.clone())]);
        assert_eq!(colours.munsell.study.query, valid);
        assert!(colours.munsell.study.notation_refusal.is_none());

        // A one-byte insertion in the middle of an already exact-limit
        // draft must refuse without deleting any previous characters.
        for k in [Key::Home, Key::ArrowRight, Key::ArrowRight] {
            let _ = frame(&mut colours, vec![key(k, true, Modifiers::NONE), key(k, false, Modifiers::NONE)]);
        }
        let caret = egui::TextEdit::load_state(&ctx, id).unwrap().cursor.char_range().unwrap();
        assert!(caret.is_empty() && caret.primary.index.0 > 0 && caret.primary.index.0 < valid.len());
        let _ = frame(&mut colours, vec![Event::Paste("1".into())]);
        assert_eq!(colours.munsell.study.notation_refusal, Some(notation_edit::Refusal::Length(65)));
        assert_eq!(colours.munsell.study.query, valid);
        assert_eq!(egui::TextEdit::load_state(&ctx, id).unwrap().cursor.char_range(), Some(caret));
        let _ = frame(&mut colours, select_all());
        // A complete identical replacement is an explicit corrective edit.
        let _ = frame(&mut colours, vec![Event::Paste(valid.clone())]);
        assert!(colours.munsell.study.notation_refusal.is_none());
        let _ = click!(find_rect);
        assert_eq!(colours.munsell.candidate, Some(wanted));
        assert_eq!(colours.munsell.study.query, "5R 5/2");
        let _ = click!(query_rect);
        let _ = frame(&mut colours, select_all());
        let _ = frame(&mut colours, vec![Event::Paste(" 0bg 5 / 2 ".into())]);
        assert!(colours.munsell.study.notation_refusal.is_none());
        let _ = click!(find_rect);
        assert_eq!(colours.munsell.candidate, lookup_notation("10G 5/2"));
        let _ = click!(query_rect);
        let _ = frame(&mut colours, select_all());
        let _ = frame(&mut colours, vec![Event::Paste("5R 5.5/2".into())]);
        let _ = click!(find_rect);
        assert!(colours.munsell.study.invalid);
        assert_eq!(colours.munsell.candidate, lookup_notation("10G 5/2"));
        assert_eq!(colours.munsell.current, Some(current));
        assert_eq!((session.color(), session.info().opacity, colours.history.colours(), palettes.list()), before);
        assert_eq!(texture_observations.len(), turn as usize, "every frame's texture commands observed");
        assert!(texture_observations.iter().any(|(set, _)| !set.is_empty()), "actual texture updates observed");
        eprintln!("NATIVE MUNSELL EXACT FIND COMPLETE PASTE, STICKY REFUSAL AND NONCOMMIT EXECUTED");
    }

    #[test]
    fn munsell_native_shadow_tab_real_calculate_nonmutation() {
        let file = std::env::temp_dir().join(format!("procraft-shadow-palette-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let palettes = Palettes::open(file.to_string_lossy().into_owned());
        let before_palettes = palettes.list();
        let default_palette = palettes.default_palette();
        let session = CanvasSession::new(64, 64);
        let (ctx, mut look, mut drop) =
            (Context::default(), crate::look::Look::default(), crate::colour_drop::ColourDrop::default());
        crate::look::install_fonts(&ctx);
        let mut colours = Colours { mode: Mode::Munsell, palettes: palettes.clone(), ..Colours::default() };
        let rgb = 0x35547B;
        colours.set_rgb(&session, rgb);
        colours.panel_shown(true);
        let button = Rect::from_min_size(pos2(1000., 10.), vec2(40., 40.));
        let mut history = true;
        let mut step = 0;
        let original_brush = session.current_brush();
        let color = session.color();
        let original_profile = session.profile();
        let original_edits = session.edits();
        let info = session.info();
        let original_layers = session.layers();
        let mut frame = |c: &mut Colours, events: Vec<Event>| {
            step += 1;
            let mut shown = Rect::NOTHING;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 850.))),
                time: Some(f64::from(step) / 60.),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |ui| {
                shown = c.show(ui.ctx(), &mut look, &session, &mut drop, button, &mut history, &mut Vec::new());
            });
            output.textures_delta.clear();
            crate::panel::body(shown)
        };
        let body = frame(&mut colours, vec![]);
        frame(&mut colours, vec![]);
        let study_at = pos2(body.right() - 8. - 28., body.top() + HEADER_HEIGHT + 2. + 67.5);
        frame(&mut colours, pointer(study_at, true));
        frame(&mut colours, pointer(study_at, false));
        frame(&mut colours, vec![]);
        assert!(colours.munsell.study.open);
        // Actual exact source lookup in the existing candidate owner. The
        // button presses below use real native study navigation/calculation.
        colours.munsell.study.query = "10B 7/12".into();
        colours.munsell.lookup();
        let anchor = lookup_notation("10B 7/12").unwrap();
        let area = Rect::from_min_size(
            pos2(body.left() + 8., body.top() + HEADER_HEIGHT + 2.),
            vec2(body.width() - 16., 440.),
        );
        let shadow_at = pos2(area.left() + area.width() * 0.75, area.top() + 95.);
        frame(&mut colours, pointer(shadow_at, true));
        frame(&mut colours, pointer(shadow_at, false));
        frame(&mut colours, vec![]);
        assert!(colours.munsell.study.view == StudyView::Shadow);
        let calculate = colours.munsell.study.shadow.calculate.unwrap().center();
        frame(&mut colours, pointer(calculate, true));
        frame(&mut colours, pointer(calculate, false));
        frame(&mut colours, vec![]);
        assert!(colours.munsell.study.shadow.calculated());
        assert_eq!(colours.munsell.candidate, Some(anchor));
        assert_eq!(to_hex(colours.rgb()), rgb);
        assert_eq!(session.current_brush(), original_brush);
        assert_eq!(session.color(), color);
        assert_eq!(session.profile(), original_profile);
        assert_eq!(session.layers(), original_layers);
        assert_eq!(session.edits(), original_edits);
        let after = session.info();
        assert_eq!(
            (after.revision, after.opacity, after.can_undo, after.can_redo),
            (info.revision, info.opacity, info.can_undo, info.can_redo)
        );
        assert_eq!(palettes.list(), before_palettes);
        assert_eq!(palettes.default_palette(), default_palette);
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn munsell_native_studio_find_copy_palette_export_is_explicit() {
        let file = std::env::temp_dir().join(format!("procraft-studio-palette-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let palettes = Palettes::open(file.to_string_lossy().into_owned());
        let original_palettes = palettes.list();
        let default = palettes.default_palette();
        let (ctx, mut look, mut drop) =
            (Context::default(), crate::look::Look::default(), crate::colour_drop::ColourDrop::default());
        crate::look::install_fonts(&ctx);
        let session = CanvasSession::new(64, 64);
        let mut colours = Colours { mode: Mode::Munsell, palettes: palettes.clone(), ..Colours::default() };
        let original = 0x35547B;
        colours.set_rgb(&session, original);
        session.set_brush_opacity(0.37);
        let opacity = session.info().opacity;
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
            (crate::panel::body(shown), output.platform_output.commands)
        };
        let (body, _) = frame(&mut colours, vec![]);
        frame(&mut colours, vec![]);
        let study_at = pos2(body.right() - 8.0 - 28.0, body.top() + HEADER_HEIGHT + 2.0 + 67.5);
        frame(&mut colours, pointer(study_at, true));
        frame(&mut colours, pointer(study_at, false));
        frame(&mut colours, vec![]);
        assert!(colours.munsell.study.open);
        // A real TextEdit receives the exact requested notation; the
        // actual Find button, not the owner or a test-only action, jumps.
        let find = colours.munsell.study.find_rect.unwrap();
        let query = pos2(find.left() - 30.0, find.center().y);
        frame(&mut colours, pointer(query, true));
        frame(&mut colours, pointer(query, false));
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        frame(
            &mut colours,
            vec![
                Event::Key { key: Key::A, physical_key: Some(Key::A), pressed: true, repeat: false, modifiers: ctrl },
                Event::Key { key: Key::A, physical_key: Some(Key::A), pressed: false, repeat: false, modifiers: ctrl },
                Event::Text("5R 5/2".into()),
            ],
        );
        assert_eq!(colours.munsell.study.query, "5R 5/2");
        frame(&mut colours, pointer(find.center(), true));
        frame(&mut colours, pointer(find.center(), false));
        frame(&mut colours, vec![]);
        let anchor = lookup_notation("5R 5/2").unwrap();
        assert_eq!(colours.munsell.candidate, Some(anchor));
        let area = Rect::from_min_size(
            pos2(body.left() + 8.0, body.top() + HEADER_HEIGHT + 2.0),
            vec2(body.width() - 16.0, 440.0),
        );
        let hue_at = pos2(area.left() + area.width() * 3.5 / 4.0, area.top() + 41.0);
        frame(&mut colours, pointer(hue_at, true));
        frame(&mut colours, pointer(hue_at, false));
        frame(&mut colours, vec![]);
        assert!(colours.munsell.study.view == StudyView::Hue);
        let expected: Vec<u32> = reference_indices(anchor, Reference::Hue).iter().map(|i| chips()[*i].rgb).collect();
        assert_eq!(expected.len(), 40);
        let save = colours.munsell.study.save_rect.unwrap();
        let copy = pos2(save.left() - 4.0 - save.width() / 2.0, save.center().y);
        frame(&mut colours, pointer(copy, true));
        let (_, commands) = frame(&mut colours, pointer(copy, false));
        assert!(commands.iter().any(
            |c| matches!(c,egui::OutputCommand::CopyText(s) if s==&tsv(&reference_indices(anchor,Reference::Hue)))
        ));
        assert_eq!(palettes.list(), original_palettes);
        // Independently opened OS writer reservation: actual Save click
        // stages pages but may not claim they were kept. The second click
        // while busy must still say Pending, not Already in palettes.
        let mut lock_path = file.as_os_str().to_os_string();
        lock_path.push(".lock");
        let lock =
            std::fs::File::options().read(true).write(true).create(true).truncate(false).open(&lock_path).unwrap();
        lock.try_lock().unwrap();
        for _ in 0..2 {
            frame(&mut colours, pointer(save.center(), true));
            frame(&mut colours, pointer(save.center(), false));
            frame(&mut colours, vec![]);
            assert!(
                colours
                    .munsell
                    .study
                    .receipt
                    .as_deref()
                    .is_some_and(|s| s.contains(tr("Palette changes are in memory, not saved. Try Save again.")))
            );
            assert_eq!(palettes.list().len(), original_palettes.len() + 2);
            assert!(!file.exists());
        }
        std::mem::drop(lock);
        frame(&mut colours, pointer(save.center(), true));
        frame(&mut colours, pointer(save.center(), false));
        frame(&mut colours, vec![]);
        assert!(
            colours.munsell.study.receipt.as_deref().is_some_and(|s| s.contains(tr("Pending palette changes saved.")))
        );
        let list = palettes.list();
        assert_eq!(list.len(), original_palettes.len() + 2);
        assert_eq!(&list[..original_palettes.len()], original_palettes.as_slice());
        let added = &list[original_palettes.len()..];
        assert_eq!(added[0].colors.iter().flatten().count(), 30);
        assert_eq!(added[1].colors.iter().flatten().count(), 10);
        assert_eq!(added.iter().flat_map(|p| p.colors.iter().flatten().copied()).collect::<Vec<_>>(), expected);
        assert_eq!(palettes.default_palette(), default);
        assert_eq!(Palettes::open(file.to_string_lossy().into_owned()).list(), list);
        frame(&mut colours, pointer(save.center(), true));
        frame(&mut colours, pointer(save.center(), false));
        frame(&mut colours, vec![]);
        assert_eq!(palettes.list(), list);
        assert!(colours.munsell.study.receipt.as_deref().is_some_and(|s| s.contains(tr("Already in palettes"))));
        // Remove only the ten occupied slots on the second page. The
        // actual Save action reports those ten restored slots, not the
        // forty displayable swatches in the complete study.
        palettes.delete((original_palettes.len() + 1) as u32);
        assert_eq!(palettes.list().as_slice(), &list[..list.len() - 1]);
        frame(&mut colours, pointer(save.center(), true));
        frame(&mut colours, pointer(save.center(), false));
        frame(&mut colours, vec![]);
        let partial = format!("{} 1 · 10 {}", tr("Palettes added:"), tr("swatches"));
        let receipt = colours.munsell.study.receipt.as_deref().unwrap();
        assert_eq!(receipt.lines().next(), Some(partial.as_str()));
        assert_eq!(palettes.list(), list);
        assert_eq!(palettes.default_palette(), default);
        assert_eq!(Palettes::open(file.to_string_lossy().into_owned()).list(), list);
        frame(&mut colours, pointer(save.center(), true));
        frame(&mut colours, pointer(save.center(), false));
        frame(&mut colours, vec![]);
        let duplicate = format!("{} · 40 {}", tr("Already in palettes"), tr("swatches"));
        assert_eq!(colours.munsell.study.receipt.as_deref().unwrap().lines().next(), Some(duplicate.as_str()));
        assert_eq!(palettes.list(), list);
        // Save a second, genuinely mixed displayable/outside-gamut
        // chroma ladder. Selection and export are still not color commits.
        colours.munsell.study.query = "10RP 1/12".into();
        frame(&mut colours, pointer(find.center(), true));
        frame(&mut colours, pointer(find.center(), false));
        frame(&mut colours, vec![]);
        let outside = lookup_notation("10RP 1/12").unwrap();
        assert_eq!(colours.munsell.candidate, Some(outside));
        let chroma_at = pos2(area.left() + area.width() * 2.5 / 4.0, area.top() + 41.0);
        frame(&mut colours, pointer(chroma_at, true));
        frame(&mut colours, pointer(chroma_at, false));
        frame(&mut colours, vec![]);
        let refs = reference_indices(outside, Reference::Chroma);
        let expected: Vec<u32> = refs.iter().filter(|i| chips()[**i].in_gamut).map(|i| chips()[*i].rgb).collect();
        assert!(!expected.is_empty() && expected.len() < refs.len());
        let save = colours.munsell.study.save_rect.unwrap();
        frame(&mut colours, pointer(save.center(), true));
        frame(&mut colours, pointer(save.center(), false));
        frame(&mut colours, vec![]);
        let latest = palettes.list();
        assert_eq!(latest.len(), list.len() + 1);
        assert_eq!(latest.last().unwrap().colors.iter().flatten().copied().collect::<Vec<_>>(), expected);
        assert_eq!(palettes.default_palette(), default);
        assert_eq!(to_hex(colours.rgb()), original);
        assert_eq!(session.color(), colours.rgb().to_vec());
        assert_eq!(session.info().opacity, opacity);
        let _ = std::fs::remove_file(file);
        let _ = std::fs::remove_file(lock_path);
    }
}
